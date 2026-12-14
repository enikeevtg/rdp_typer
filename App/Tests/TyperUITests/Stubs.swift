// Заглушки служб для тестов модели приложения.

import Foundation
import TyperKit

@MainActor
final class StubChats: ChatStoring {
    var chats: [Chat] = []
    private var sessionsByChat: [UUID: SessionWindow] = [:]
    private(set) var syncCount = 0

    var rows: [ChatRow] {
        chats.map { ChatRow(chat: $0, session: sessionsByChat[$0.id]) }
    }

    func sync(sessions: [SessionWindow], settings: GlobalSettings, now: Date) {
        syncCount += 1
        sessionsByChat = [:]
        for session in sessions {
            if let index = chats.firstIndex(where: {
                $0.clientBundleID == session.clientBundleID && $0.title == session.title
            }) {
                sessionsByChat[chats[index].id] = session
            } else {
                let chat = Chat(
                    clientBundleID: session.clientBundleID, title: session.title,
                    settings: settings.defaultChatSettings, lastSeenAt: now
                )
                chats.append(chat)
                sessionsByChat[chat.id] = session
            }
        }
        chats.removeAll { sessionsByChat[$0.id] == nil && $0.messages.isEmpty }
    }

    func row(for session: SessionWindow) -> ChatRow? {
        rows.first { $0.session == session }
    }

    func append(_ message: Message, to chatID: UUID, limit: Int, now: Date) {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return }
        chats[index].messages.append(message)
        chats[index].messages = Array(chats[index].messages.suffix(limit))
        chats[index].lastSentAt = now
    }

    func deleteMessage(_ messageID: UUID, in chatID: UUID) {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return }
        chats[index].messages.removeAll { $0.id == messageID }
    }

    func deleteChat(_ chatID: UUID) {
        chats.removeAll { $0.id == chatID }
    }

    func setPinned(_ pinned: Bool, chatID: UUID) {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return }
        chats[index].pinned = pinned
    }

    func updateSettings(_ settings: ChatSettings, chatID: UUID) {
        guard let index = chats.firstIndex(where: { $0.id == chatID }) else { return }
        chats[index].settings = settings
    }
}

@MainActor
final class StubSettings: SettingsStoring {
    var settings: GlobalSettings
    init(_ settings: GlobalSettings = GlobalSettings()) { self.settings = settings }
    func update(_ settings: GlobalSettings) { self.settings = settings }
}

@MainActor
final class StubWindows: WindowService {
    var sessions: [SessionWindow] = []
    var onChange: (() -> Void)?
    var frontmost: SessionWindow?
    /// Выйдет ли окно вперёд.
    var raiseSucceeds = true
    private(set) var configured: [[RDPClient]] = []
    private(set) var raised: [TyperKit.WindowRef] = []
    private(set) var titleRequests: [SessionWindow] = []
    var finishTitleLookup: ((Result<TyperKit.WindowRef, WindowLookupError>) -> Void)?

    func configure(clients: [RDPClient]) { configured.append(clients) }
    func frontmostSession() -> SessionWindow? { frontmost }

    func raise(_ window: TyperKit.WindowRef, completion: @escaping (Bool) -> Void) {
        raised.append(window)
        completion(raiseSucceeds)
    }

    func raiseWindow(titled title: String, clientBundleID: String,
                     completion: @escaping (Result<TyperKit.WindowRef, WindowLookupError>) -> Void) {
        titleRequests.append(SessionWindow(clientBundleID: clientBundleID, title: title, window: nil))
        finishTitleLookup = completion
    }

    /// Меняет список сессий и извещает, как настоящая служба.
    func open(_ sessions: [SessionWindow]) {
        self.sessions = sessions
        onChange?()
    }
}

@MainActor
final class StubTyping: TypingService {
    var isTyping = false
    var onProgress: ((Int, Int) -> Void)?
    private(set) var requests: [TypingRequest] = []
    private var completion: ((DeliveryResult) -> Void)?

    func type(_ request: TypingRequest, completion: @escaping (DeliveryResult) -> Void) {
        requests.append(request)
        isTyping = true
        self.completion = completion
    }

    /// Завершает текущий набор.
    func finish(_ result: DeliveryResult = .finished) {
        isTyping = false
        let completion = completion
        self.completion = nil
        completion?(result)
    }

    private(set) var stopCount = 0
    func stop() { stopCount += 1 }
}

@MainActor
final class StubHotKeys: HotKeyService {
    var errors: [HotKeyAction: String] = [:]
    private(set) var handler: ((HotKeyAction) -> Void)?
    private(set) var registered: [HotKeyBindings] = []

    func register(_ bindings: HotKeyBindings, handler: @escaping (HotKeyAction) -> Void) -> [HotKeyAction: String] {
        registered.append(bindings)
        self.handler = handler
        return errors
    }

    func press(_ action: HotKeyAction) { handler?(action) }
}

@MainActor
final class StubPermissions: PermissionsService {
    var state = PermissionState(accessibility: true, inputMonitoring: true)
    var onChange: (() -> Void)?
    func request() {}
    func openSystemSettings() {}
}

@MainActor
final class StubStatusBar: StatusBarService {
    var onOpenWindow: (() -> Void)?
    var onOpenSettings: (() -> Void)?
    var onStop: (() -> Void)?
    private(set) var progress: [(Int, Int)] = []
    private(set) var idleCount = 0
    func showProgress(typed: Int, total: Int) { progress.append((typed, total)) }
    func showIdle() { idleCount += 1 }
}

@MainActor
final class StubLoginItem: LoginItemService {
    struct Failure: Error {}
    var isEnabled = false
    var fails = false
    func setEnabled(_ enabled: Bool) throws {
        if fails { throw Failure() }
        isEnabled = enabled
    }
}

@MainActor
final class StubClipboard: ClipboardService {
    var text: String?
    func readString() -> String? { text }
}
