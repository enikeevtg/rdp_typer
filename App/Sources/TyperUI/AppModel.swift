// Модель приложения: чаты, отправка, сочетания, настройки. Со службами
// работает только через контракты TyperKit. Устройство — docs/design.md.

import AppKit
import Foundation
import Observation
import TyperKit

/// Прогресс набора: (набрано, всего) символов.
public struct TypingProgress: Hashable, Sendable {
    public var typed: Int
    public var total: Int
}

/// Ожидающее подтверждение длинного текста.
public struct LongTextConfirmation: Identifiable {
    public let id = UUID()
    public let characters: Int
    public let seconds: Double
    let delivery: Delivery

    /// «Набрать 15 230 символов (~40 с)?»
    public var title: String {
        "Набрать \(Texts.characters(characters)) (\(Texts.duration(seconds)))?"
    }
}

/// Приложение впереди (для набора по сочетанию вне сессии).
struct FrontApplication {
    var pid: Int32
    var bundleID: String
    var name: String
}

/// Что и куда набрать.
struct Delivery {
    enum Target {
        /// Поднять окно и набрать в него.
        case raise(TyperKit.WindowRef)
        /// Набрать в то, что сейчас впереди.
        case front(pid: Int32)
        /// Набирать некуда.
        case none
    }

    struct History {
        var chatID: UUID
        var secret: Bool
        var source: MessageSource
    }

    var text: String
    var settings: ChatSettings
    var client: RDPClient
    var target: Target
    /// Куда набирать после подтверждения: окно приложения к этому моменту
    /// впереди, «то, что впереди» уже не цель.
    var confirmedTarget: Target
    var switchKeyboardMode: Bool
    var waitForModifierRelease: Bool
    var history: History?
    /// Чат, чьё поле очистить, когда окно вышло вперёд.
    var draftChatID: UUID?
}

@MainActor
@Observable
public final class AppModel {
    // MARK: Состояние

    /// Строки списка чатов в порядке хранилища.
    public private(set) var rows: [ChatRow] = []
    public var selectedChatID: UUID?
    /// Черновики полей и замки «без сохранения» по чатам — только в памяти.
    private var drafts: [UUID: String] = [:]
    private var secretLocks: Set<UUID> = []
    /// Идёт отправка: подъём окна или набор.
    public private(set) var isTyping = false
    public private(set) var progress: TypingProgress?
    public private(set) var errorMessage: String?
    public private(set) var pendingConfirmation: LongTextConfirmation?
    public private(set) var settings: GlobalSettings
    public private(set) var permissions: PermissionState
    /// Ошибки регистрации сочетаний.
    public private(set) var hotKeyErrors: [HotKeyAction: String] = [:]
    public private(set) var loginItemError: String?
    /// Идёт запись нового сочетания — глобальные сочетания не срабатывают.
    public var isRecordingHotKey = false

    /// Показать главное окно (задаёт точка входа).
    @ObservationIgnored public var onOpenMainWindow: (() -> Void)?
    /// Показать окно настроек (задаёт точка входа).
    @ObservationIgnored public var onOpenSettings: (() -> Void)?
    /// Приложение впереди; подменяется в тестах.
    @ObservationIgnored var frontmostApplication: () -> FrontApplication? = {
        guard let app = NSWorkspace.shared.frontmostApplication else { return nil }
        return FrontApplication(
            pid: app.processIdentifier,
            bundleID: app.bundleIdentifier ?? "",
            name: app.localizedName ?? app.bundleIdentifier ?? "?"
        )
    }

    @ObservationIgnored private let chats: ChatStoring
    @ObservationIgnored private let settingsStore: SettingsStoring
    @ObservationIgnored private let windows: WindowService
    @ObservationIgnored private let typing: TypingService
    @ObservationIgnored private let hotKeys: HotKeyService
    @ObservationIgnored private let permissionsService: PermissionsService
    @ObservationIgnored private let statusBar: StatusBarService
    @ObservationIgnored private let loginItem: LoginItemService
    @ObservationIgnored private let clipboard: ClipboardService
    @ObservationIgnored private let now: () -> Date

    public init(
        chats: ChatStoring, settings: SettingsStoring, windows: WindowService, typing: TypingService,
        hotKeys: HotKeyService, permissions: PermissionsService, statusBar: StatusBarService,
        loginItem: LoginItemService, clipboard: ClipboardService, now: @escaping () -> Date = Date.init
    ) {
        self.chats = chats
        self.settingsStore = settings
        self.windows = windows
        self.typing = typing
        self.hotKeys = hotKeys
        self.permissionsService = permissions
        self.statusBar = statusBar
        self.loginItem = loginItem
        self.clipboard = clipboard
        self.now = now
        self.settings = settings.settings
        self.permissions = permissions.state
        self.rows = chats.rows
    }

    /// Подключает службы. Вызывать один раз после задания колбэков.
    public func start() {
        windows.onChange = { [weak self] in self?.syncSessions() }
        windows.configure(clients: settings.clients)
        typing.onProgress = { [weak self] typed, total in
            guard let self, isTyping else { return }
            progress = TypingProgress(typed: typed, total: total)
            statusBar.showProgress(typed: typed, total: total)
        }
        statusBar.onOpenWindow = { [weak self] in self?.onOpenMainWindow?() }
        statusBar.onOpenSettings = { [weak self] in self?.onOpenSettings?() }
        statusBar.onStop = { [weak self] in self?.stop() }
        statusBar.showIdle()
        permissionsService.onChange = { [weak self] in
            guard let self else { return }
            permissions = permissionsService.state
        }
        permissions = permissionsService.state
        registerHotKeys()
        applyLoginItem()
        syncSessions()
    }

    // MARK: Чаты

    public var selectedRow: ChatRow? { selectedChatID.flatMap(row) }

    public func row(_ chatID: UUID) -> ChatRow? { rows.first { $0.id == chatID } }

    public func clientName(for bundleID: String) -> String {
        settings.clients.first { $0.bundleID == bundleID }?.name ?? bundleID
    }

    public func setPinned(_ pinned: Bool, chatID: UUID) {
        chats.setPinned(pinned, chatID: chatID)
        refreshRows()
    }

    /// Удаляет чат с историей. Окно открыто — чат тут же появится пустым.
    public func deleteChat(_ chatID: UUID) {
        chats.deleteChat(chatID)
        drafts[chatID] = nil
        secretLocks.remove(chatID)
        syncSessions()
    }

    public func updateChatSettings(_ chatSettings: ChatSettings, chatID: UUID) {
        chats.updateSettings(chatSettings, chatID: chatID)
        refreshRows()
    }

    private func syncSessions() {
        chats.sync(sessions: windows.sessions, settings: settings, now: now())
        refreshRows()
    }

    private func refreshRows() {
        rows = chats.rows
        let ids = Set(rows.map(\.id))
        drafts = drafts.filter { ids.contains($0.key) }
        secretLocks = secretLocks.intersection(ids)
        if let selected = selectedChatID, ids.contains(selected) { return }
        selectedChatID = rows.first?.id
    }

    // MARK: Поле ввода

    public func draft(for chatID: UUID) -> String { drafts[chatID] ?? "" }

    public func setDraft(_ text: String, for chatID: UUID) {
        drafts[chatID] = text.isEmpty ? nil : text
    }

    public func isSecretLocked(_ chatID: UUID) -> Bool { secretLocks.contains(chatID) }

    public func setSecretLock(_ locked: Bool, for chatID: UUID) {
        if locked { secretLocks.insert(chatID) } else { secretLocks.remove(chatID) }
    }

    /// Почему в чат сейчас нельзя отправить; nil — можно.
    public func sendBlockReason(chatID: UUID) -> String? {
        guard let row = row(chatID) else { return "Чат удалён" }
        if isTyping { return "Идёт набор" }
        if !permissions.accessibility { return "Нет разрешения «Универсальный доступ»" }
        if !row.isActive { return "Окно сессии закрыто" }
        if row.needsVisit { return "Зайдите в окно сессии один раз — тогда приложение его запомнит" }
        return nil
    }

    public func canSend(chatID: UUID) -> Bool { sendBlockReason(chatID: chatID) == nil }

    /// Кнопка отправки неактивна только у сессии, в окно которой ещё не
    /// заходили; в остальных случаях отказ объясняется при нажатии.
    public func isSendDisabled(chatID: UUID) -> Bool {
        row(chatID)?.needsVisit ?? true
    }

    /// Отправка из поля. `secret` — ⌥⌘Enter; глазик у поля действует так же.
    /// Отправить нельзя — причина в строке ошибки.
    public func send(chatID: UUID, secret: Bool) {
        let text = draft(for: chatID)
        guard !text.isEmpty else { return }
        if let reason = sendBlockReason(chatID: chatID) {
            errorMessage = "Не отправлено: \(reason.prefix(1).lowercased())\(reason.dropFirst())"
            return
        }
        deliver(text, to: chatID, secret: secret || isSecretLocked(chatID), clearsDraft: true)
    }

    /// Поднять окно чата без набора.
    public func canShowSessionWindow(chatID: UUID) -> Bool {
        !isTyping && row(chatID)?.session?.window != nil
    }

    public func showSessionWindow(chatID: UUID) {
        guard canShowSessionWindow(chatID: chatID), let window = row(chatID)?.session?.window else { return }
        errorMessage = nil
        windows.raise(window) { [weak self] focused in
            if !focused { self?.errorMessage = "Окно не вышло вперёд" }
        }
    }

    // MARK: История

    private func message(_ messageID: UUID, in chatID: UUID) -> Message? {
        row(chatID)?.chat.messages.first { $0.id == messageID }
    }

    /// Отправить текст сообщения ещё раз в окно чата.
    public func resend(messageID: UUID, chatID: UUID) {
        guard let text = message(messageID, in: chatID)?.text, !text.isEmpty else { return }
        deliver(text, to: chatID, secret: false, clearsDraft: false)
    }

    /// Текст сообщения — в поле ввода (вместо черновика), чтобы поправить.
    public func insertIntoField(messageID: UUID, chatID: UUID) {
        guard let text = message(messageID, in: chatID)?.text else { return }
        setDraft(text, for: chatID)
    }

    public func copy(messageID: UUID, chatID: UUID) {
        guard let text = message(messageID, in: chatID)?.text else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    public func deleteMessage(messageID: UUID, chatID: UUID) {
        chats.deleteMessage(messageID, in: chatID)
        refreshRows()
    }

    // MARK: Отправка

    private func deliver(_ text: String, to chatID: UUID, secret: Bool, clearsDraft: Bool) {
        guard canSend(chatID: chatID), let row = row(chatID), let window = row.session?.window else { return }
        let target = Delivery.Target.raise(window)
        request(
            Delivery(
                text: text,
                settings: row.chat.settings,
                client: client(for: row.chat.clientBundleID),
                target: target,
                confirmedTarget: target,
                switchKeyboardMode: settings.switchKeyboardMode,
                waitForModifierRelease: false,
                history: .init(chatID: chatID, secret: secret, source: .field),
                draftChatID: clearsDraft ? chatID : nil
            ),
            fromHotKey: false
        )
    }

    /// Длинный текст — сначала подтверждение, короткий — сразу.
    private func request(_ delivery: Delivery, fromHotKey: Bool) {
        let count = delivery.text.count
        guard count > settings.confirmThreshold else {
            perform(delivery, target: delivery.target)
            return
        }
        // После подтверждения вернуть окно нечем — отказ сразу, без вопроса.
        if case .none = delivery.confirmedTarget {
            perform(delivery, target: .none)
            return
        }
        pendingConfirmation = LongTextConfirmation(
            characters: count,
            seconds: TypingSteps.estimatedSeconds(characters: count, settings: delivery.settings),
            delivery: delivery
        )
        if fromHotKey { onOpenMainWindow?() }
    }

    /// Согласие на длинный текст.
    public func confirm(_ confirmation: LongTextConfirmation) {
        if pendingConfirmation?.id == confirmation.id { pendingConfirmation = nil }
        perform(confirmation.delivery, target: confirmation.delivery.confirmedTarget)
    }

    /// Отказ от длинного текста: ничего не набирается, черновик остаётся.
    public func cancelPendingConfirmation() {
        pendingConfirmation = nil
    }

    private func perform(_ delivery: Delivery, target: Delivery.Target) {
        guard !isTyping else { return }
        switch target {
        case .none:
            errorMessage = "Набор отменён: сочетание нажато не в окне сессии, вернуть это окно нельзя"
        case .front(let pid):
            type(delivery, pid: pid)
        case .raise(let window):
            isTyping = true
            errorMessage = nil
            windows.raise(window) { [weak self] focused in
                guard let self else { return }
                guard focused else {
                    isTyping = false
                    errorMessage = "Окно не вышло вперёд"
                    return
                }
                if let chatID = delivery.draftChatID {
                    drafts[chatID] = nil
                    secretLocks.remove(chatID)
                }
                type(delivery, pid: window.pid)
            }
        }
    }

    private func type(_ delivery: Delivery, pid: Int32) {
        isTyping = true
        errorMessage = nil
        let total = delivery.text.count
        progress = TypingProgress(typed: 0, total: total)
        statusBar.showProgress(typed: 0, total: total)
        let request = TypingRequest(
            text: delivery.text,
            settings: delivery.settings,
            client: delivery.client,
            clientPID: pid,
            switchKeyboardMode: delivery.switchKeyboardMode,
            waitForModifierRelease: delivery.waitForModifierRelease
        )
        typing.type(request) { [weak self] result in
            self?.finish(delivery, result: result)
        }
    }

    private func finish(_ delivery: Delivery, result: DeliveryResult) {
        isTyping = false
        progress = nil
        statusBar.showIdle()
        if let history = delivery.history {
            let message = Message(
                date: now(),
                text: history.secret ? nil : delivery.text,
                length: delivery.text.count,
                source: history.source,
                result: result
            )
            chats.append(message, to: history.chatID, limit: settings.historyLimit, now: now())
            refreshRows()
        }
        if case .failed(let reason) = result {
            errorMessage = "Набор не удался: \(reason)"
        }
    }

    public func stop() {
        typing.stop()
    }

    public func openSettings() {
        onOpenSettings?()
    }

    public func dismissError() {
        errorMessage = nil
    }

    private func client(for bundleID: String) -> RDPClient {
        settings.clients.first { $0.bundleID == bundleID }
            ?? RDPClient(bundleID: bundleID, name: bundleID, serviceWindowTitles: [], hasKeyboardModes: false)
    }

    // MARK: Сочетания

    private func registerHotKeys() {
        hotKeyErrors = hotKeys.register(settings.hotKeys) { [weak self] action in
            self?.handleHotKey(action)
        }
    }

    /// Набор буфера обмена в окно впереди.
    func handleHotKey(_ action: HotKeyAction) {
        guard !isRecordingHotKey, !isTyping else { return }
        guard let text = clipboard.readString(), !text.isEmpty else { return }
        let secret = action == .typeClipboardSecret

        if let session = windows.frontmostSession() {
            syncSessions()
            if let row = chats.row(for: session),
               let pid = session.window?.pid ?? frontmostApplication()?.pid {
                request(
                    Delivery(
                        text: text,
                        settings: row.chat.settings,
                        client: client(for: session.clientBundleID),
                        target: .front(pid: pid),
                        confirmedTarget: session.window.map { .raise($0) } ?? .none,
                        switchKeyboardMode: settings.switchKeyboardMode,
                        waitForModifierRelease: true,
                        history: .init(chatID: row.id, secret: secret, source: .clipboard),
                        draftChatID: nil
                    ),
                    fromHotKey: true
                )
                return
            }
        }

        // Впереди не сессия: настройки по умолчанию, без режима и истории.
        guard let app = frontmostApplication() else {
            errorMessage = "Не удалось определить окно, куда набирать"
            return
        }
        request(
            Delivery(
                text: text,
                settings: settings.defaultChatSettings,
                client: RDPClient(
                    bundleID: app.bundleID, name: app.name, serviceWindowTitles: [], hasKeyboardModes: false
                ),
                target: .front(pid: app.pid),
                confirmedTarget: .none,
                switchKeyboardMode: false,
                waitForModifierRelease: true,
                history: nil,
                draftChatID: nil
            ),
            fromHotKey: true
        )
    }

    // MARK: Настройки

    public func saveSettings(_ newSettings: GlobalSettings) {
        settingsStore.update(newSettings)
        settings = settingsStore.settings
        registerHotKeys()
        windows.configure(clients: settings.clients)
        applyLoginItem()
        syncSessions()
    }

    private func applyLoginItem() {
        loginItemError = nil
        guard loginItem.isEnabled != settings.launchAtLogin else { return }
        do {
            try loginItem.setEnabled(settings.launchAtLogin)
        } catch {
            loginItemError = "Автозапуск не настроен: \(error.localizedDescription)"
        }
    }

    // MARK: Разрешения

    public func requestPermissions() {
        permissionsService.request()
        permissions = permissionsService.state
    }

    public func openPermissionSettings() {
        permissionsService.openSystemSettings()
    }
}
