// Заглушки служб для тестов модели приложения.

import Foundation
import TyperKit

@MainActor
final class StubSettings: SettingsStoring {
    var settings: GlobalSettings
    var storageIssue: String?
    init(_ settings: GlobalSettings = GlobalSettings()) { self.settings = settings }
    func update(_ settings: GlobalSettings) -> Bool {
        guard storageIssue == nil else { return false }
        self.settings = settings
        return true
    }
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
    private(set) var launchedConnections: [(URL, String)] = []
    private(set) var launchedDevices: [String] = []
    var finishConnectionLaunch: ((Result<Void, Error>) -> Void)?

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

    func launchConnection(file: URL, clientBundleID: String, completion: @escaping (Result<Void, Error>) -> Void) {
        launchedConnections.append((file, clientBundleID))
        finishConnectionLaunch = completion
    }

    func launchSavedDevice(named name: String, completion: @escaping (Result<Void, Error>) -> Void) {
        launchedDevices.append(name)
        finishConnectionLaunch = completion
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
