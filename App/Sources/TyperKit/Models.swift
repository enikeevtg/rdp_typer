// Модели данных приложения. Устройство — docs/design.md.

import Foundation

public enum Newline: String, Codable, CaseIterable, Sendable {
    /// Перевод строки — Enter.
    case enter
    /// Перевод строки — ⇧Enter (чаты, где Enter отправляет сообщение).
    case shiftEnter
}

/// Настройки чата.
public struct ChatSettings: Codable, Hashable, Sendable {
    public var newline: Newline
    /// Убирать начальные отступы строк (для IDE с автоотступом).
    public var stripIndent: Bool
    /// Пауза между символами, мс.
    public var delayMs: Int
    /// Удержание клавиши между нажатием и отпусканием, мс.
    public var holdMs: Int

    public init(newline: Newline = .enter, stripIndent: Bool = false, delayMs: Int = 0, holdMs: Int = 1) {
        self.newline = newline
        self.stripIndent = stripIndent
        self.delayMs = delayMs
        self.holdMs = holdMs
    }
}

/// Глобальное сочетание: код клавиши (kVK_*) и модификаторы Carbon.
public struct HotKey: Codable, Hashable, Sendable {
    public static let command: UInt32 = 0x0100
    public static let shift: UInt32 = 0x0200
    public static let option: UInt32 = 0x0800
    public static let control: UInt32 = 0x1000

    public var keyCode: UInt32
    public var modifiers: UInt32

    public init(keyCode: UInt32, modifiers: UInt32) {
        self.keyCode = keyCode
        self.modifiers = modifiers
    }
}

public enum HotKeyAction: String, Codable, CaseIterable, Sendable {
    /// Набрать буфер обмена в текущее окно и сохранить в историю.
    case typeClipboard
    /// То же без сохранения: в истории — отметка.
    case typeClipboardSecret
}

public struct HotKeyBindings: Codable, Hashable, Sendable {
    public var typeClipboard: HotKey
    public var typeClipboardSecret: HotKey

    public init(
        typeClipboard: HotKey = HotKey(keyCode: 9, modifiers: HotKey.control | HotKey.option | HotKey.command),
        typeClipboardSecret: HotKey = HotKey(
            keyCode: 9, modifiers: HotKey.control | HotKey.option | HotKey.command | HotKey.shift
        )
    ) {
        self.typeClipboard = typeClipboard
        self.typeClipboardSecret = typeClipboardSecret
    }

    public subscript(action: HotKeyAction) -> HotKey {
        get {
            switch action {
            case .typeClipboard: typeClipboard
            case .typeClipboardSecret: typeClipboardSecret
            }
        }
        set {
            switch action {
            case .typeClipboard: typeClipboard = newValue
            case .typeClipboardSecret: typeClipboardSecret = newValue
            }
        }
    }
}

/// RDP-клиент: окна его сессий становятся чатами.
public struct RDPClient: Codable, Hashable, Sendable, Identifiable {
    public var id: String { bundleID }
    public var bundleID: String
    public var name: String
    /// Заголовки служебных окон — они не чаты.
    public var serviceWindowTitles: [String]
    /// Есть ли у клиента режимы клавиатуры (меню Keyboard Mode, ⌃⌘U/⌃⌘K).
    public var hasKeyboardModes: Bool

    public init(bundleID: String, name: String, serviceWindowTitles: [String], hasKeyboardModes: Bool) {
        self.bundleID = bundleID
        self.name = name
        self.serviceWindowTitles = serviceWindowTitles
        self.hasKeyboardModes = hasKeyboardModes
    }

    public static let windowsApp = RDPClient(
        bundleID: "com.microsoft.rdc.macos",
        name: "Windows App",
        serviceWindowTitles: ["Connection Center", "Settings"],
        hasKeyboardModes: true
    )
}

/// Глобальные настройки.
public struct GlobalSettings: Codable, Hashable, Sendable {
    public var clients: [RDPClient]
    /// Настройки первого чата клиента; следующие берут их у последнего чата
    /// того же клиента.
    public var defaultChatSettings: ChatSettings
    public var hotKeys: HotKeyBindings
    /// Перед набором включать в клиенте Unicode, после — вернуть исходный режим.
    public var switchKeyboardMode: Bool
    /// Сколько последних незакреплённых сообщений хранить на чат.
    public var historyLimit: Int
    /// Текст длиннее — только после подтверждения.
    public var confirmThreshold: Int
    /// Через сколько дней удалять неактивный чат с историей.
    public var inactiveChatDays: Int
    public var launchAtLogin: Bool
    public var credentialAuthentication: CredentialAuthenticationSettings

    public init(
        clients: [RDPClient] = [.windowsApp],
        defaultChatSettings: ChatSettings = ChatSettings(),
        hotKeys: HotKeyBindings = HotKeyBindings(),
        switchKeyboardMode: Bool = true,
        historyLimit: Int = 11,
        confirmThreshold: Int = 2000,
        inactiveChatDays: Int = 30,
        launchAtLogin: Bool = true,
        credentialAuthentication: CredentialAuthenticationSettings = CredentialAuthenticationSettings()
    ) {
        self.clients = clients
        self.defaultChatSettings = defaultChatSettings
        self.hotKeys = hotKeys
        self.switchKeyboardMode = switchKeyboardMode
        self.historyLimit = historyLimit
        self.confirmThreshold = confirmThreshold
        self.inactiveChatDays = inactiveChatDays
        self.launchAtLogin = launchAtLogin
        self.credentialAuthentication = credentialAuthentication
    }
}

public enum MessageSource: String, Codable, Sendable {
    /// Поле ввода чата.
    case field
    /// Буфер обмена по сочетанию.
    case clipboard
    /// Отметка о наборе учётных данных.
    case credential
}

public enum DeliveryResult: Codable, Hashable, Sendable {
    case finished
    /// Остановлен пользователем после `typed` символов.
    case stopped(typed: Int, reason: String)
    case failed(String)
}

public struct Message: Codable, Identifiable, Hashable, Sendable {
    public var id: UUID
    public var date: Date
    /// nil — отправлено без сохранения, в истории только отметка.
    public var text: String?
    /// Длина в символах (графемах).
    public var length: Int
    public var source: MessageSource
    public var result: DeliveryResult
    /// Количество завершённых отправок, включая первую.
    public internal(set) var sendCount: Int
    public var pinnedAt: Date?
    /// Настройки последнего прерванного набора сохранённого текста.
    public var stoppedSettings: ChatSettings?

    public init(
        id: UUID = UUID(), date: Date, text: String?, length: Int, source: MessageSource, result: DeliveryResult,
        stoppedSettings: ChatSettings? = nil
    ) {
        self.id = id
        self.date = date
        self.text = text
        self.length = length
        self.source = source
        self.result = result
        self.sendCount = result == .finished ? 1 : 0
        self.stoppedSettings = stoppedSettings
    }

    public var isSecret: Bool { text == nil }
    public var canReuseText: Bool { text != nil && source != .credential }
    public var isPinned: Bool { pinnedAt != nil }

    /// Остаток вычисляется по тем же правилам, что применялись при наборе.
    public func remainingText(settings: ChatSettings) -> String? {
        guard canReuseText, let text, case .stopped(let typed, _) = result,
              typed >= 0 else { return nil }
        let prepared = TypingSteps.prepare(text, stoppedSettings ?? settings)
        return typed < prepared.count ? String(prepared.dropFirst(typed)) : nil
    }

    public var stoppedLength: Int {
        guard let text, let stoppedSettings else { return length }
        return TypingSteps.prepare(text, stoppedSettings).count
    }
}

public enum ConnectionMethod: String, Codable, Hashable, Sendable {
    case savedDevice
    case file
}

/// Чат — окно сессии RDP-клиента. Узнаётся по клиенту и заголовку окна.
public struct Chat: Codable, Identifiable, Hashable, Sendable {
    public var id: UUID
    public var clientBundleID: String
    public var title: String
    public var settings: ChatSettings
    public var pinned: Bool
    /// Старые первыми.
    public var messages: [Message]
    public var lastSentAt: Date?
    /// Когда окно чата последний раз было открыто — для удаления неактивных.
    public var lastSeenAt: Date
    /// Явно очищенный чат остаётся доступен до истечения срока хранения.
    public var retainsEmptyHistory: Bool
    /// Путь к файлу подключения этой сессии. Не наследуется новыми чатами.
    public var connectionFilePath: String?
    /// Явный выбор способа запуска и имя сохранённого устройства Windows App.
    public var connectionMethod: ConnectionMethod?
    public var connectionDeviceName: String?

    public var effectiveConnectionMethod: ConnectionMethod {
        clientBundleID == RDPClient.windowsApp.bundleID ? (connectionMethod ?? .savedDevice) : .file
    }

    public var effectiveConnectionDeviceName: String { connectionDeviceName ?? title }

    public var hasConnectionBinding: Bool {
        connectionFilePath != nil || connectionDeviceName != nil || connectionMethod == .savedDevice
    }

    public init(
        id: UUID = UUID(),
        clientBundleID: String,
        title: String,
        settings: ChatSettings,
        pinned: Bool = false,
        messages: [Message] = [],
        lastSentAt: Date? = nil,
        lastSeenAt: Date,
        retainsEmptyHistory: Bool = false,
        connectionFilePath: String? = nil,
        connectionMethod: ConnectionMethod? = nil,
        connectionDeviceName: String? = nil
    ) {
        self.id = id
        self.clientBundleID = clientBundleID
        self.title = title
        self.settings = settings
        self.pinned = pinned
        self.messages = messages
        self.lastSentAt = lastSentAt
        self.lastSeenAt = lastSeenAt
        self.retainsEmptyHistory = retainsEmptyHistory
        self.connectionFilePath = connectionFilePath
        self.connectionMethod = connectionMethod
        self.connectionDeviceName = connectionDeviceName
    }
}

// MARK: - Устойчивое декодирование
// Поле, которого нет в старом файле, берётся по умолчанию. Кодирование —
// синтезированное.

extension ChatSettings {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = ChatSettings()
        newline = try c.decodeIfPresent(Newline.self, forKey: .newline) ?? d.newline
        stripIndent = try c.decodeIfPresent(Bool.self, forKey: .stripIndent) ?? d.stripIndent
        delayMs = try c.decodeIfPresent(Int.self, forKey: .delayMs) ?? d.delayMs
        holdMs = try c.decodeIfPresent(Int.self, forKey: .holdMs) ?? d.holdMs
    }
}

extension HotKeyBindings {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = HotKeyBindings()
        typeClipboard = try c.decodeIfPresent(HotKey.self, forKey: .typeClipboard) ?? d.typeClipboard
        typeClipboardSecret =
            try c.decodeIfPresent(HotKey.self, forKey: .typeClipboardSecret) ?? d.typeClipboardSecret
    }
}

extension RDPClient {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        bundleID = try c.decodeIfPresent(String.self, forKey: .bundleID) ?? ""
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? bundleID
        serviceWindowTitles = try c.decodeIfPresent([String].self, forKey: .serviceWindowTitles) ?? []
        hasKeyboardModes =
            try c.decodeIfPresent(Bool.self, forKey: .hasKeyboardModes) ?? (bundleID == RDPClient.windowsApp.bundleID)
    }
}

extension GlobalSettings {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = GlobalSettings()
        clients = try c.decodeIfPresent([RDPClient].self, forKey: .clients) ?? d.clients
        defaultChatSettings =
            try c.decodeIfPresent(ChatSettings.self, forKey: .defaultChatSettings) ?? d.defaultChatSettings
        hotKeys = try c.decodeIfPresent(HotKeyBindings.self, forKey: .hotKeys) ?? d.hotKeys
        switchKeyboardMode = try c.decodeIfPresent(Bool.self, forKey: .switchKeyboardMode) ?? d.switchKeyboardMode
        historyLimit = try c.decodeIfPresent(Int.self, forKey: .historyLimit) ?? d.historyLimit
        confirmThreshold = try c.decodeIfPresent(Int.self, forKey: .confirmThreshold) ?? d.confirmThreshold
        inactiveChatDays = try c.decodeIfPresent(Int.self, forKey: .inactiveChatDays) ?? d.inactiveChatDays
        launchAtLogin = try c.decodeIfPresent(Bool.self, forKey: .launchAtLogin) ?? d.launchAtLogin
        credentialAuthentication =
            try c.decodeIfPresent(CredentialAuthenticationSettings.self, forKey: .credentialAuthentication)
            ?? d.credentialAuthentication
    }
}

extension Message {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(UUID.self, forKey: .id)
        date = try c.decode(Date.self, forKey: .date)
        text = try c.decodeIfPresent(String.self, forKey: .text)
        length = try c.decode(Int.self, forKey: .length)
        source = try c.decode(MessageSource.self, forKey: .source)
        result = try c.decode(DeliveryResult.self, forKey: .result)
        sendCount = try c.decodeIfPresent(Int.self, forKey: .sendCount) ?? (result == .finished ? 1 : 0)
        pinnedAt = try c.decodeIfPresent(Date.self, forKey: .pinnedAt)
        stoppedSettings = try c.decodeIfPresent(ChatSettings.self, forKey: .stoppedSettings)
    }
}

extension Chat {
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decodeIfPresent(UUID.self, forKey: .id) ?? UUID()
        clientBundleID = try c.decodeIfPresent(String.self, forKey: .clientBundleID) ?? ""
        title = try c.decodeIfPresent(String.self, forKey: .title) ?? ""
        settings = try c.decodeIfPresent(ChatSettings.self, forKey: .settings) ?? ChatSettings()
        pinned = try c.decodeIfPresent(Bool.self, forKey: .pinned) ?? false
        messages = try c.decodeIfPresent([Message].self, forKey: .messages) ?? []
        lastSentAt = try c.decodeIfPresent(Date.self, forKey: .lastSentAt)
        // Нет даты — считаем чат только что виденным, чтобы не удалить историю.
        lastSeenAt = try c.decodeIfPresent(Date.self, forKey: .lastSeenAt) ?? Date()
        retainsEmptyHistory = try c.decodeIfPresent(Bool.self, forKey: .retainsEmptyHistory) ?? false
        connectionFilePath = try c.decodeIfPresent(String.self, forKey: .connectionFilePath)
        connectionMethod = try c.decodeIfPresent(ConnectionMethod.self, forKey: .connectionMethod)
        connectionDeviceName = try c.decodeIfPresent(String.self, forKey: .connectionDeviceName)
    }
}
