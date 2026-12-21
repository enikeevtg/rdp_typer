// Контракты между частями приложения. Хранилища реализует TyperKit,
// системные службы — TyperSystem, пользуется ими модель приложения TyperUI.
// Все вызовы — на главном потоке.

import Foundation

/// Запомненное окно: ссылку Accessibility держит служба окон, здесь —
/// непрозрачный номер.
public struct WindowRef: Hashable, Sendable {
    public let pid: Int32
    public let token: Int

    public init(pid: Int32, token: Int) {
        self.pid = pid
        self.token = token
    }
}

/// Окно сессии RDP-клиента, как его видит служба окон.
public struct SessionWindow: Hashable, Sendable {
    public var clientBundleID: String
    public var title: String
    /// nil — сессия есть в меню «Окно» клиента, но окно ещё не запомнено
    /// (пользователь в нём не был с запуска приложения).
    public var window: WindowRef?

    public init(clientBundleID: String, title: String, window: WindowRef?) {
        self.clientBundleID = clientBundleID
        self.title = title
        self.window = window
    }
}

/// Строка списка чатов.
public struct ChatRow: Identifiable, Hashable, Sendable {
    public var chat: Chat
    /// Открытое окно чата; nil — чат неактивен.
    public var session: SessionWindow?

    public init(chat: Chat, session: SessionWindow?) {
        self.chat = chat
        self.session = session
    }

    public var id: UUID { chat.id }
    public var isActive: Bool { session != nil }
    /// В открытую сессию можно отправить по ссылке на окно или по заголовку.
    public var canSend: Bool { isActive }
    /// У открытой сессии пока известен только заголовок.
    public var needsVisit: Bool { session != nil && session?.window == nil }
}

@MainActor
public protocol ChatStoring: AnyObject {
    var storageIssue: String? { get }
    /// Сверху закреплённые, ниже остальные по последней отправке (без
    /// отправок — по заголовку), неактивные после активных.
    var rows: [ChatRow] { get }
    /// Сводит чаты с открытыми окнами: находит или создаёт чаты, обновляет
    /// заголовки, удаляет пустые неактивные и старые неактивные с историей.
    func sync(sessions: [SessionWindow], settings: GlobalSettings, now: Date, retaining: Set<CredentialSession>,
              preferring: Set<UUID>)
    /// Чат открытого окна (для сочетания).
    func row(for session: SessionWindow) -> ChatRow?
    /// Добавляет сообщение и оставляет до `limit` последних незакреплённых сообщений.
    @discardableResult func append(_ message: Message, to chatID: UUID, limit: Int, now: Date) -> Bool
    /// Обновляет результат повторной отправки существующего сообщения.
    func recordResend(_ result: DeliveryResult, messageID: UUID, chatID: UUID, now: Date, stoppedSettings: ChatSettings?)
    /// Закрепляет сообщение. При снятии закрепления снова применяется лимит.
    func setMessagePinnedAt(_ date: Date?, messageID: UUID, chatID: UUID, limit: Int)
    func deleteMessage(_ messageID: UUID, in chatID: UUID)
    @discardableResult func clearHistory(_ chatID: UUID) -> Bool
    @discardableResult func deleteChat(_ chatID: UUID) -> Bool
    func setPinned(_ pinned: Bool, chatID: UUID)
    func updateSettings(_ settings: ChatSettings, chatID: UUID)
    @discardableResult func updateConnectionFile(_ path: String?, chatID: UUID) -> Bool
    @discardableResult func updateConnectionMethod(_ method: ConnectionMethod, deviceName: String?, chatID: UUID) -> Bool
}

extension ChatStoring {
    public func recordResend(_ result: DeliveryResult, messageID: UUID, chatID: UUID, now: Date) {
        recordResend(result, messageID: messageID, chatID: chatID, now: now, stoppedSettings: nil)
    }

    public func sync(sessions: [SessionWindow], settings: GlobalSettings, now: Date, retaining: Set<CredentialSession> = []) {
        sync(sessions: sessions, settings: settings, now: now, retaining: retaining, preferring: [])
    }
}

@MainActor
public protocol SettingsStoring: AnyObject {
    var settings: GlobalSettings { get }
    var storageIssue: String? { get }
    @discardableResult func update(_ settings: GlobalSettings) -> Bool
}

@MainActor
public protocol WindowService: AnyObject {
    /// Открытые окна сессий настроенных клиентов, без служебных.
    var sessions: [SessionWindow] { get }
    /// Список сессий изменился.
    var onChange: (() -> Void)? { get set }
    func configure(clients: [RDPClient])
    /// Сессия, окно которой сейчас впереди; nil — впереди не окно сессии.
    func frontmostSession() -> SessionWindow?
    /// Проверка целевого окна во время набора. Сам список сессий не меняется.
    func isFocused(_ window: WindowRef, in session: CredentialSession) -> Bool
    /// Делает окно главным, поднимает и активирует клиент — macOS
    /// переключает рабочий стол. `completion(true)` — окно в фокусе.
    func raise(_ window: WindowRef, completion: @escaping (Bool) -> Void)
    /// Находит ещё не запомненное окно и проверяет фокус после перехода.
    func raiseWindow(titled title: String, clientBundleID: String,
                     completion: @escaping (Result<WindowRef, WindowLookupError>) -> Void)
    /// Передаёт файл подключения установленному RDP-клиенту.
    func launchConnection(file: URL, clientBundleID: String, completion: @escaping (Result<Void, Error>) -> Void)
    /// Открывает сохранённое устройство Windows App с его настройками и учётными данными.
    func launchSavedDevice(named name: String, completion: @escaping (Result<Void, Error>) -> Void)
}

extension WindowService {
    public func isFocused(_ window: WindowRef, in session: CredentialSession) -> Bool {
        guard let focused = frontmostSession() else { return false }
        return focused.window == window && focused.clientBundleID == session.clientBundleID && focused.title == session.title
    }

    /// Возвращает ссылку на окно, фокус которого подтверждён.
    public func raise(_ session: SessionWindow, completion: @escaping (Result<WindowRef, WindowLookupError>) -> Void) {
        if let window = session.window {
            raise(window) { completion($0 ? .success(window) : .failure(.focusFailed)) }
        } else {
            raiseWindow(titled: session.title, clientBundleID: session.clientBundleID, completion: completion)
        }
    }
}

public enum WindowLookupError: Error {
    case unavailable, ambiguous, focusFailed
}

public struct TypingRequest: Sendable {
    public var text: String
    public var settings: ChatSettings
    /// Клиент: у него читается и переключается режим клавиатуры.
    public var client: RDPClient
    public var clientPID: Int32
    public var switchKeyboardMode: Bool
    /// Набор по сочетанию: ждать, пока отпущены модификаторы.
    public var waitForModifierRelease: Bool
    /// Готовые шаги для учётных данных, в обход правил обработки обычного текста.
    public var credentialSteps: [TypingStep]?
    /// При потере фокуса целевого окна набор прекращается.
    public var verifyFocus: (@MainActor @Sendable () -> Bool)?

    public init(
        text: String, settings: ChatSettings, client: RDPClient, clientPID: Int32,
        switchKeyboardMode: Bool, waitForModifierRelease: Bool,
        credentialSteps: [TypingStep]? = nil, verifyFocus: (@MainActor @Sendable () -> Bool)? = nil
    ) {
        self.text = text
        self.settings = settings
        self.client = client
        self.clientPID = clientPID
        self.switchKeyboardMode = switchKeyboardMode
        self.waitForModifierRelease = waitForModifierRelease
        self.credentialSteps = credentialSteps
        self.verifyFocus = verifyFocus
    }
}

@MainActor
public protocol TypingService: AnyObject {
    var isTyping: Bool { get }
    /// (набрано, всего) символов.
    var onProgress: ((Int, Int) -> Void)? { get set }
    /// Набирает текст в окно, которое сейчас впереди. Любое физическое
    /// нажатие или клик останавливает набор.
    func type(_ request: TypingRequest, completion: @escaping (DeliveryResult) -> Void)
    func stop()
}

@MainActor
public protocol HotKeyService: AnyObject {
    /// Перерегистрирует оба сочетания. Возвращает ошибки по действиям
    /// (сочетание занято и т. п.); пустой словарь — всё зарегистрировано.
    func register(_ bindings: HotKeyBindings, handler: @escaping (HotKeyAction) -> Void) -> [HotKeyAction: String]
}

public struct PermissionState: Hashable, Sendable {
    /// «Универсальный доступ»: набор, окна, меню клиента.
    public var accessibility: Bool
    /// «Мониторинг ввода»: остановка по физическому вводу.
    public var inputMonitoring: Bool

    public init(accessibility: Bool, inputMonitoring: Bool) {
        self.accessibility = accessibility
        self.inputMonitoring = inputMonitoring
    }

    public var allGranted: Bool { accessibility && inputMonitoring }
}

@MainActor
public protocol PermissionsService: AnyObject {
    var state: PermissionState { get }
    /// Состояние изменилось (служба проверяет его сама).
    var onChange: (() -> Void)? { get set }
    func request()
    func openSystemSettings()
}

@MainActor
public protocol StatusBarService: AnyObject {
    var onOpenWindow: (() -> Void)? { get set }
    var onOpenSettings: (() -> Void)? { get set }
    var onStop: (() -> Void)? { get set }
    func showProgress(typed: Int, total: Int)
    func showIdle()
}

@MainActor
public protocol LoginItemService: AnyObject {
    var isEnabled: Bool { get }
    func setEnabled(_ enabled: Bool) throws
}

@MainActor
public protocol ClipboardService: AnyObject {
    func readString() -> String?
}
