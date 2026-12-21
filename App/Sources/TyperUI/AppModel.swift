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

struct ResumeReview: Identifiable {
    let id = UUID()
    let chatID: UUID
    let session: CredentialSession
    let window: TyperKit.WindowRef?
    let message: Message
    let text: String
    let settings: ChatSettings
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
        case raise(SessionWindow)
        /// Набрать в то, что сейчас впереди.
        case front(pid: Int32)
        /// Набрать в конкретное окно сессии, пока оно впереди.
        case frontSession(SessionWindow, TyperKit.WindowRef)
        /// Набирать некуда.
        case none
    }

    struct History {
        enum Entry {
            case new(secret: Bool, source: MessageSource)
            case resend(messageID: UUID)
        }

        var chatID: UUID
        var entry: Entry
    }

    struct CredentialInput {
        var chatID: UUID
        var session: CredentialSession
        var steps: [TypingStep]
        var historyName: String?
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
    var credential: CredentialInput? = nil
}

@MainActor
@Observable
public final class AppModel {
    // MARK: Состояние

    /// Строки списка чатов в порядке хранилища.
    public private(set) var rows: [ChatRow] = []
    public var selectedChatID: UUID? {
        didSet { if selectedChatID != nil { hasClearedChatSelection = false } }
    }
    private var hasClearedChatSelection = false
    public let credentials: CredentialAccess?
    /// Черновики полей и замки «без сохранения» по чатам — только в памяти.
    private var drafts: [UUID: String] = [:]
    private var secretLocks: Set<UUID> = []
    /// Идёт отправка: подъём окна или набор.
    public private(set) var isTyping = false
    private var isShowingSessionWindow = false
    /// Запуски, для которых окно клиента ещё не обнаружено.
    private var connecting: [UUID: UUID] = [:]
    private var cancelledWhileFocusing = false
    private var isTypingCredentials = false {
        didSet {
            if isTypingCredentials {
                cancelCredentialIdleTimer()
            } else if oldValue && credentials?.isUnlocked == true {
                renewCredentialIdleTimer()
            }
        }
    }
    public private(set) var progress: TypingProgress?
    public private(set) var errorMessage: String?
    public private(set) var chatStorageIssue: String?
    public private(set) var settingsStorageIssue: String?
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
    @ObservationIgnored public var onOpenCredentialSettings: ((CredentialEditor) -> Void)?
    @ObservationIgnored public var onCloseCredentialSettings: (() -> Void)?
    @ObservationIgnored public var onLockCredentialAccess: (() -> Void)?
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
    @ObservationIgnored var credentialNow: () -> ContinuousClock.Instant = { .now }
    @ObservationIgnored private var lastCredentialActivity: ContinuousClock.Instant?
    @ObservationIgnored private var credentialIdleTask: Task<Void, Never>?

    public init(
        chats: ChatStoring, settings: SettingsStoring, windows: WindowService, typing: TypingService,
        hotKeys: HotKeyService, permissions: PermissionsService, statusBar: StatusBarService,
        loginItem: LoginItemService, clipboard: ClipboardService, credentials: CredentialAccess? = nil,
        now: @escaping () -> Date = Date.init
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
        self.credentials = credentials
        self.now = now
        self.settings = settings.settings
        self.settingsStorageIssue = settings.storageIssue
        self.chatStorageIssue = chats.storageIssue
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

    public func clearChatSelection() {
        hasClearedChatSelection = true
        selectedChatID = nil
    }

    public func row(_ chatID: UUID) -> ChatRow? { rows.first { $0.id == chatID } }

    public func clientName(for bundleID: String) -> String {
        settings.clients.first { $0.bundleID == bundleID }?.name ?? bundleID
    }

    public func setPinned(_ pinned: Bool, chatID: UUID) {
        chats.setPinned(pinned, chatID: chatID)
        refreshRows()
    }

    var canManageChatData: Bool { !isTyping && pendingConfirmation == nil }

    func clearHistory(_ chatID: UUID, expectedSession: CredentialSession) {
        guard canManageChatData, let row = row(chatID), CredentialSession(row.chat) == expectedSession else {
            errorMessage = "Сессия изменилась. Откройте диалог очистки истории заново."
            return
        }
        chats.clearHistory(chatID)
        refreshRows()
    }

    func deleteCredentials(_ chatID: UUID, expectedSession: CredentialSession, expectedCount: Int) {
        guard canManageChatData, let row = row(chatID), CredentialSession(row.chat) == expectedSession,
              credentialCount(for: expectedSession) == expectedCount else {
            errorMessage = "Сессия или её учётные данные изменились. Откройте диалог удаления заново."
            return
        }
        do {
            try credentials?.store.remove(expectedSession)
        } catch {
            errorMessage = Texts.credentialError(error)
            return
        }
        if credentials?.editor?.session == expectedSession {
            closeCredentialSettings()
            onCloseCredentialSettings?()
        }
        syncSessions()
    }

    /// Удаляет чат с историей. Окно открыто — чат тут же появится пустым.
    public func deleteChat(
        _ chatID: UUID, expectedSession: CredentialSession? = nil, expectedCredentialCount: Int? = nil
    ) {
        guard canManageChatData, let row = row(chatID) else { return }
        let session = CredentialSession(row.chat)
        let count = credentialCount(for: session)
        guard expectedSession.map({ $0 == session }) != false, expectedCredentialCount.map({ $0 == count }) != false else {
            errorMessage = "Сессия или её учётные данные изменились. Откройте диалог удаления заново."
            return
        }
        guard chats.deleteChat(chatID) else {
            refreshRows()
            return
        }
        if count > 0 {
            do {
                try credentials?.store.remove(session)
            } catch {
                errorMessage = "История удалена. \(Texts.credentialError(error))"
                syncSessions()
                return
            }
        }
        if credentials?.editor?.session == session {
            closeCredentialSettings()
            onCloseCredentialSettings?()
        }
        drafts[chatID] = nil
        secretLocks.remove(chatID)
        syncSessions()
    }

    public func updateChatSettings(_ chatSettings: ChatSettings, chatID: UUID) {
        chats.updateSettings(chatSettings, chatID: chatID)
        refreshRows()
    }

    func updateConnectionFile(_ url: URL?, chatID: UUID) {
        if let url, !url.isFileURL || url.pathExtension.lowercased() != "rdp" {
            errorMessage = "Выберите файл подключения с расширением .rdp."
            return
        }
        if chats.updateConnectionFile(url?.standardizedFileURL.path, chatID: chatID) {
            connecting[chatID] = nil
        }
        refreshRows()
    }

    func updateConnectionMethod(_ method: ConnectionMethod, deviceName: String? = nil, chatID: UUID) {
        guard let row = row(chatID) else { return }
        if method == .savedDevice {
            guard row.chat.clientBundleID == RDPClient.windowsApp.bundleID else { return }
        }
        let name = deviceName.flatMap { $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : $0 }
        if chats.updateConnectionMethod(method, deviceName: name, chatID: chatID) {
            connecting[chatID] = nil
        }
        refreshRows()
    }

    private func syncSessions() {
        chats.sync(
            sessions: windows.sessions, settings: settings, now: now(),
            retaining: credentials?.store.sessions ?? [], preferring: Set(connecting.keys)
        )
        refreshRows()
    }

    private func refreshRows() {
        rows = chats.rows
        chatStorageIssue = chats.storageIssue
        let ids = Set(rows.map(\.id))
        connecting = connecting.filter { id, _ in rows.contains { $0.id == id && !$0.isActive } }
        drafts = drafts.filter { ids.contains($0.key) }
        secretLocks = secretLocks.intersection(ids)
        if let selected = selectedChatID, ids.contains(selected) { return }
        if hasClearedChatSelection { return }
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
        guard let row = row(chatID) else { return "Запись RDP-сессии удалена" }
        if isTyping { return "Идёт набор" }
        if isShowingSessionWindow { return "Идёт переход к окну сессии" }
        if pendingConfirmation != nil { return "Ожидается подтверждение набора длинного текста" }
        if !permissions.accessibility { return "Нет разрешения «Универсальный доступ»" }
        if !row.isActive { return "Окно сессии закрыто" }
        return nil
    }

    public func canSend(chatID: UUID) -> Bool { sendBlockReason(chatID: chatID) == nil }

    // MARK: Учётные данные

    func credentialCount(for session: CredentialSession) -> Int {
        credentials?.store.count(for: session) ?? 0
    }

    func unlockCredentials() async -> Bool {
        guard credentials?.isAuthenticating != true else { return false }
        lockCredentialsIfIdle()
        do {
            guard try await credentials?.unlock(using: settings.credentialAuthentication) == true else { return false }
            renewCredentialIdleTimer()
            return true
        } catch CredentialAccess.Failure.storageUnavailable {
            errorMessage = Texts.credentialError(CredentialAccess.Failure.storageUnavailable)
            return false
        } catch {
            errorMessage = "Не удалось подтвердить доступ к учётным данным: \(error.localizedDescription)"
            return false
        }
    }

    public func lockCredentials(after event: CredentialAuthenticationEvent = .systemUnlock) {
        cancelCredentialIdleTimer()
        credentials?.lock(after: event)
        if isTypingCredentials { stop() }
        onLockCredentialAccess?()
    }

    @discardableResult
    func noteCredentialActivity() -> Bool {
        lockCredentialsIfIdle()
        guard credentials?.isUnlocked == true else { return false }
        renewCredentialIdleTimer()
        return true
    }

    private var credentialIdleDeadline: ContinuousClock.Instant? {
        let policy = settings.credentialAuthentication
        guard policy.mode == .events, policy.afterInactivity, let lastCredentialActivity else { return nil }
        return lastCredentialActivity.advanced(by: .seconds(CredentialAuthenticationSettings.inactivityMinutes * 60))
    }

    private func lockCredentialsIfIdle() {
        guard !isTypingCredentials, let deadline = credentialIdleDeadline, credentialNow() >= deadline
        else { return }
        lastCredentialActivity = nil
        lockCredentials(after: .inactivity)
    }

    private func renewCredentialIdleTimer() {
        lastCredentialActivity = credentialNow()
        scheduleCredentialIdleTimer()
    }

    private func cancelCredentialIdleTimer() {
        credentialIdleTask?.cancel()
        credentialIdleTask = nil
    }

    private func scheduleCredentialIdleTimer() {
        cancelCredentialIdleTimer()
        guard !isTypingCredentials, credentials?.isUnlocked == true, let deadline = credentialIdleDeadline else { return }
        if credentialNow() >= deadline {
            lockCredentialsIfIdle()
            return
        }
        credentialIdleTask = Task { [weak self] in
            do {
                try await ContinuousClock().sleep(until: deadline)
                guard !Task.isCancelled else { return }
                self?.lockCredentialsIfIdle()
            } catch {
                return
            }
        }
    }

    func credentialChoices(for session: CredentialSession) -> [CredentialChoice]? {
        do {
            return try credentials?.choices(for: session)
        } catch {
            errorMessage = Texts.credentialError(error)
            return nil
        }
    }

    func openCredentialSettings(for session: CredentialSession) {
        guard noteCredentialActivity() else { return }
        do {
            if let editor = try credentials?.openEditor(for: session) {
                onOpenCredentialSettings?(editor)
            }
        } catch {
            errorMessage = Texts.credentialError(error)
        }
    }

    public func closeCredentialSettings() {
        credentials?.closeEditor()
    }

    func saveCredentialSelection(in editor: CredentialEditor) throws {
        guard let credentials, noteCredentialActivity() else { throw CredentialAccess.Failure.locked }
        try credentials.saveSelection(in: editor)
        syncSessions()
    }

    func removeCredential(_ id: UUID, in editor: CredentialEditor) throws {
        guard let credentials, noteCredentialActivity() else { throw CredentialAccess.Failure.locked }
        try credentials.remove(id, in: editor)
        syncSessions()
    }

    func sendCredential(_ id: UUID, chatID: UUID, session: CredentialSession) {
        guard pendingConfirmation == nil, !isTyping, let row = row(chatID),
              CredentialSession(row.chat) == session, let window = row.session
        else { return }
        if let reason = sendBlockReason(chatID: chatID) {
            errorMessage = reason
            return
        }
        guard noteCredentialActivity() else { return }
        do {
            guard let record = try credentials?.records(for: session).first(where: { $0.id == id }) else { return }
            let target = Delivery.Target.raise(window)
            perform(Delivery(
                text: "",
                settings: row.chat.settings,
                client: client(for: session.clientBundleID),
                target: target,
                confirmedTarget: target,
                switchKeyboardMode: settings.switchKeyboardMode,
                waitForModifierRelease: false,
                history: nil,
                draftChatID: nil,
                credential: Delivery.CredentialInput(
                    chatID: chatID, session: session, steps: record.typingSteps,
                    historyName: record.recordsHistory ? record.name : nil
                )
            ), target: target)
        } catch {
            errorMessage = Texts.credentialError(error)
        }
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
        deliver(
            text,
            history: .init(chatID: chatID, entry: .new(secret: secret || isSecretLocked(chatID), source: .field)),
            clearsDraft: true
        )
    }

    /// Поднять окно чата без набора.
    public func canShowSessionWindow(chatID: UUID) -> Bool {
        !isTyping && !isShowingSessionWindow && pendingConfirmation == nil
            && permissions.accessibility && row(chatID)?.isActive == true
    }

    public func showSessionWindow(chatID: UUID) {
        guard canShowSessionWindow(chatID: chatID), let session = row(chatID)?.session else { return }
        errorMessage = nil
        isShowingSessionWindow = true
        windows.raise(session) { [weak self] result in
            guard let self else { return }
            isShowingSessionWindow = false
            if case .failure(let error) = result { report(error, for: session) }
        }
    }

    func isConnecting(_ chatID: UUID) -> Bool { connecting[chatID] != nil }

    func canOpenSession(chatID: UUID) -> Bool {
        guard let row = row(chatID) else { return false }
        if row.isActive { return canShowSessionWindow(chatID: chatID) }
        guard !isTyping, !isShowingSessionWindow, pendingConfirmation == nil,
              !isConnecting(chatID), settings.clients.contains(where: { $0.bundleID == row.chat.clientBundleID }) else { return false }
        switch row.chat.effectiveConnectionMethod {
        case .file: return row.chat.connectionFilePath != nil
        case .savedDevice:
            return permissions.accessibility && !row.chat.effectiveConnectionDeviceName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
    }

    /// Двойной клик открывает активное окно или запускает сохранённое подключение.
    func openSession(chatID: UUID) {
        guard let row = row(chatID) else { return }
        if row.isActive {
            showSessionWindow(chatID: chatID)
            return
        }
        guard !isTyping, !isShowingSessionWindow, pendingConfirmation == nil, !isConnecting(chatID) else { return }
        guard settings.clients.contains(where: { $0.bundleID == row.chat.clientBundleID }) else {
            errorMessage = "Добавьте RDP-клиент этой сессии в настройки приложения."
            return
        }
        let method = row.chat.effectiveConnectionMethod
        let deviceName = row.chat.effectiveConnectionDeviceName
        if method == .savedDevice {
            guard permissions.accessibility else {
                errorMessage = "Для запуска сохранённого устройства нужен «Универсальный доступ»."
                return
            }
            guard !deviceName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                errorMessage = "Укажите имя устройства в настройках сессии."
                return
            }
        } else if row.chat.connectionFilePath == nil {
            errorMessage = "Выберите файл .rdp в настройках сессии «\(row.chat.title)»."
            return
        }
        errorMessage = nil
        let title = row.chat.title
        let attempt = UUID()
        connecting[chatID] = attempt
        isShowingSessionWindow = true
        let completion: (Result<Void, Error>) -> Void = { [weak self] result in
            guard let self else { return }
            isShowingSessionWindow = false
            guard connecting[chatID] == attempt else { return }
            switch result {
            case .failure(let error):
                connecting[chatID] = nil
                errorMessage = "Не удалось подключиться к «\(title)»: \(error.localizedDescription)"
            case .success:
                syncSessions()
                guard connecting[chatID] == attempt else { return }
                Task { [weak self] in
                    try? await Task.sleep(for: .seconds(60))
                    guard let self, connecting[chatID] == attempt else { return }
                    connecting[chatID] = nil
                    errorMessage = "Окно «\(title)» пока не появилось. Проверьте подключение в RDP-клиенте."
                }
            }
        }
        if method == .savedDevice {
            windows.launchSavedDevice(named: deviceName, completion: completion)
        } else if let path = row.chat.connectionFilePath {
            windows.launchConnection(file: URL(fileURLWithPath: path), clientBundleID: row.chat.clientBundleID, completion: completion)
        }
    }

    private func report(_ error: WindowLookupError, for session: SessionWindow) {
        switch error {
        case .ambiguous:
            errorMessage = "Несколько окон с названием «\(session.title)». Откройте нужное окно вручную."
        case .unavailable:
            errorMessage = "Не удалось найти окно «\(session.title)». Откройте его вручную."
        case .focusFailed:
            errorMessage = "Окно не вышло вперёд"
        }
        if frontmostApplication()?.bundleID == session.clientBundleID { onOpenMainWindow?() }
    }

    // MARK: История

    private func message(_ messageID: UUID, in chatID: UUID) -> Message? {
        row(chatID)?.chat.messages.first { $0.id == messageID && $0.canReuseText }
    }

    /// Отправить текст сообщения ещё раз в окно чата.
    public func resend(messageID: UUID, chatID: UUID) {
        guard let text = message(messageID, in: chatID)?.text, !text.isEmpty else { return }
        deliver(text, history: .init(chatID: chatID, entry: .resend(messageID: messageID)), clearsDraft: false)
    }

    func resumeReview(messageID: UUID, chatID: UUID) -> ResumeReview? {
        guard canSend(chatID: chatID), let row = row(chatID),
              let message = message(messageID, in: chatID),
              case .stopped = message.result else { return nil }
        var settings = message.stoppedSettings ?? row.chat.settings
        let remaining = message.remainingText(settings: settings) ?? ""
        guard !remaining.isEmpty || message.stoppedSettings == nil else { return nil }
        // Остаток уже обработан. Пробелы в его начале могут быть частью строки.
        settings.stripIndent = false
        return ResumeReview(chatID: chatID, session: CredentialSession(row.chat), window: row.session?.window, message: message,
                            text: remaining, settings: settings)
    }

    func resume(_ review: ResumeReview, text: String) {
        guard !text.isEmpty, canSend(chatID: review.chatID), let row = row(review.chatID),
              CredentialSession(row.chat) == review.session,
              message(review.message.id, in: review.chatID) == review.message,
              let session = row.session, review.window == nil || session.window == review.window else {
            errorMessage = "Сессия или сообщение изменились. Проверьте остаток текста заново."
            return
        }
        let target = Delivery.Target.raise(session)
        perform(Delivery(
            text: text, settings: review.settings, client: client(for: session.clientBundleID),
            target: target, confirmedTarget: target, switchKeyboardMode: settings.switchKeyboardMode,
            waitForModifierRelease: false,
            history: .init(chatID: review.chatID, entry: .new(secret: false, source: .field)),
            draftChatID: nil
        ), target: target)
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

    public func setMessagePinned(_ pinned: Bool, messageID: UUID, chatID: UUID) {
        chats.setMessagePinnedAt(pinned ? now() : nil, messageID: messageID, chatID: chatID, limit: settings.historyLimit)
        refreshRows()
    }

    public func deleteMessage(messageID: UUID, chatID: UUID) {
        chats.deleteMessage(messageID, in: chatID)
        refreshRows()
    }

    // MARK: Отправка

    private func deliver(_ text: String, history: Delivery.History, clearsDraft: Bool) {
        let chatID = history.chatID
        guard canSend(chatID: chatID), let row = row(chatID), let session = row.session else { return }
        let target = Delivery.Target.raise(session)
        request(
            Delivery(
                text: text,
                settings: row.chat.settings,
                client: client(for: row.chat.clientBundleID),
                target: target,
                confirmedTarget: target,
                switchKeyboardMode: settings.switchKeyboardMode,
                waitForModifierRelease: false,
                history: history,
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
        guard let pending = pendingConfirmation, pending.id == confirmation.id else { return }
        pendingConfirmation = nil
        perform(pending.delivery, target: pending.delivery.confirmedTarget)
    }

    /// Отказ от длинного текста: ничего не набирается, черновик остаётся.
    public func cancelPendingConfirmation(_ confirmation: LongTextConfirmation) {
        guard pendingConfirmation?.id == confirmation.id else { return }
        pendingConfirmation = nil
    }

    private func perform(_ delivery: Delivery, target: Delivery.Target) {
        guard !isTyping else { return }
        switch target {
        case .none:
            errorMessage = "Набор отменён: сочетание нажато не в окне сессии, вернуть это окно нельзя"
        case .front(let pid):
            type(delivery, pid: pid)
        case let .frontSession(session, window):
            type(delivery, in: session, window: window)
        case .raise(let session):
            isTyping = true
            isTypingCredentials = delivery.credential != nil
            errorMessage = nil
            cancelledWhileFocusing = false
            windows.raise(session) { [weak self] result in
                guard let self else { return }
                guard !cancelledWhileFocusing else {
                    isTyping = false
                    isTypingCredentials = false
                    return
                }
                let window: TyperKit.WindowRef
                switch result {
                case .failure(let error):
                    isTyping = false
                    isTypingCredentials = false
                    report(error, for: session)
                    return
                case .success(let focused):
                    window = focused
                }
                if let id = delivery.credential?.chatID ?? delivery.history?.chatID, row(id)?.session?.window != window {
                    isTyping = false
                    isTypingCredentials = false
                    report(.unavailable, for: session)
                    return
                }
                if let chatID = delivery.draftChatID, drafts[chatID] == delivery.text {
                    drafts[chatID] = nil
                    secretLocks.remove(chatID)
                }
                type(delivery, in: session, window: window)
            }
        }
    }

    private func type(_ delivery: Delivery, in session: SessionWindow, window: TyperKit.WindowRef) {
        let identity = delivery.credential?.session ?? CredentialSession(
            clientBundleID: session.clientBundleID, title: session.title
        )
        let requiresUnlockedCredentials = delivery.credential != nil
        type(delivery, pid: window.pid) { [weak self] in
            guard let self, !requiresUnlockedCredentials || credentials?.isUnlocked == true else { return false }
            return windows.isFocused(window, in: identity)
        }
    }

    private func type(_ delivery: Delivery, pid: Int32, verifyFocus: (@MainActor @Sendable () -> Bool)? = nil) {
        isTyping = true
        errorMessage = nil
        let total = delivery.credential?.steps.count ?? TypingSteps.prepare(delivery.text, delivery.settings).count
        progress = TypingProgress(typed: 0, total: total)
        statusBar.showProgress(typed: 0, total: total)
        let request = TypingRequest(
            text: delivery.text,
            settings: delivery.settings,
            client: delivery.client,
            clientPID: pid,
            switchKeyboardMode: delivery.switchKeyboardMode,
            waitForModifierRelease: delivery.waitForModifierRelease,
            credentialSteps: delivery.credential?.steps,
            verifyFocus: verifyFocus
        )
        typing.type(request) { [weak self] result in
            self?.finish(delivery, result: result)
        }
    }

    private func finish(_ delivery: Delivery, result: DeliveryResult) {
        isTyping = false
        isTypingCredentials = false
        progress = nil
        statusBar.showIdle()
        if let credential = delivery.credential {
            if result == .finished, let name = credential.historyName {
                let date = now()
                let message = Message(
                    date: date, text: "Введены учётные данные «\(name)»",
                    length: 0, source: .credential, result: .finished
                )
                chats.append(message, to: credential.chatID, limit: settings.historyLimit, now: date)
                refreshRows()
            } else if case .stopped(_, let reason) = result {
                errorMessage = "Ввод учётных данных остановлен: \(reason). Проверьте поля в окне сессии."
            }
        } else if let history = delivery.history {
            let date = now()
            let stoppedSettings: ChatSettings? = if case .stopped = result { delivery.settings } else { nil }
            switch history.entry {
            case let .new(secret, source):
                let message = Message(
                    date: date,
                    text: secret ? nil : delivery.text,
                    length: delivery.text.count,
                    source: source,
                    result: result,
                    stoppedSettings: secret ? nil : stoppedSettings
                )
                let saved = chats.append(message, to: history.chatID, limit: settings.historyLimit, now: date)
                if !saved, let chatID = delivery.draftChatID, drafts[chatID] == nil, !secret {
                    drafts[chatID] = delivery.text
                }
            case .resend(let messageID):
                chats.recordResend(result, messageID: messageID, chatID: history.chatID, now: date,
                                   stoppedSettings: stoppedSettings)
            }
            refreshRows()
        }
        if case .failed(let reason) = result {
            errorMessage = "Набор не удался: \(reason)"
        }
    }

    public func stop() {
        if isTyping && progress == nil { cancelledWhileFocusing = true }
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
        guard !isRecordingHotKey, !isTyping, !isShowingSessionWindow, pendingConfirmation == nil else { return }
        guard let text = clipboard.readString(), !text.isEmpty else { return }
        let secret = action == .typeClipboardSecret

        if let session = windows.frontmostSession() {
            guard let window = session.window else {
                report(.unavailable, for: session)
                return
            }
            syncSessions()
            let row = chats.row(for: session)
            request(
                Delivery(
                    text: text,
                    settings: row?.chat.settings ?? settings.defaultChatSettings,
                    client: client(for: session.clientBundleID),
                    target: .frontSession(session, window),
                    confirmedTarget: .raise(session),
                    switchKeyboardMode: settings.switchKeyboardMode,
                    waitForModifierRelease: true,
                    history: row.map { .init(chatID: $0.id, entry: .new(secret: secret, source: .clipboard)) },
                    draftChatID: nil
                ),
                fromHotKey: true
            )
            return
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
        let previous = settings
        let saved = settingsStore.update(newSettings)
        settingsStorageIssue = settingsStore.storageIssue
        guard saved else { return }
        settings = settingsStore.settings
        if previous.credentialAuthentication != settings.credentialAuthentication { scheduleCredentialIdleTimer() }
        if previous.hotKeys != settings.hotKeys { registerHotKeys() }
        let clientsChanged = previous.clients != settings.clients
        if clientsChanged { windows.configure(clients: settings.clients) }
        if previous.launchAtLogin != settings.launchAtLogin { applyLoginItem() }
        if clientsChanged || previous.inactiveChatDays != settings.inactiveChatDays { syncSessions() }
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
