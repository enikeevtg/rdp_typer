// Окна сессий RDP-клиентов через Accessibility.
//
// `AXWindows` отдаёт окна только текущего рабочего стола (прогон 7б), а
// сессии обычно на весь экран или на другом столе. Поэтому:
// - список сессий — заголовки из меню «Окно» клиента: там окна всех столов
//   (прогон 8). Меню только читается — нажатие пункта подвешивает клиент;
// - окна запоминаются, пока клиент впереди: полученная однажды ссылка
//   остаётся рабочей и поднимает окно с любого стола (прогон 9).

import AppKit
import ApplicationServices
import TyperKit

/// Меню «Окно» клиента: чтение и выбор раздела со списком окон.
enum WindowMenuReader {
    struct Item: Equatable {
        var title: String
        var enabled: Bool
    }

    static let menuTitles = ["Window", "Окно"]

    /// Пункты меню «Окно» по порядку; разделитель — пункт с пустым
    /// заголовком. nil — меню не прочиталось.
    static func items(pid: pid_t) -> [Item]? {
        guard let bar: AXUIElement = AX.attribute(AX.application(pid), kAXMenuBarAttribute),
              let top: [AXUIElement] = AX.attribute(bar, kAXChildrenAttribute),
              let windowItem = top.first(where: { menuTitles.contains(AX.attribute($0, kAXTitleAttribute) ?? "") }),
              let menu = (AX.attribute(windowItem, kAXChildrenAttribute) as [AXUIElement]?)?.first,
              let elements: [AXUIElement] = AX.attribute(menu, kAXChildrenAttribute)
        else { return nil }
        return elements.map { element in
            Item(
                title: AX.attribute(element, kAXTitleAttribute) ?? "",
                enabled: AX.attribute(element, kAXEnabledAttribute) ?? false
            )
        }
    }

    /// Заголовки окон сессий: раздел окон (тот, где есть служебный заголовок
    /// клиента; таких может быть несколько — у Windows App «Settings» бывает
    /// отдельным разделом в конце; иначе последний раздел с доступными
    /// пунктами), без служебных и без повторов.
    ///
    /// Пример Windows App: Fill, Center, —, Move & Resize, Full Screen Tile, —,
    /// Remove Window from Set, Minimize, Close, —, Exit Full Screen, Fit to
    /// Window, —, Connection Center, arsan-win, tatenergo[, —, Settings].
    static func sessionTitles(_ items: [Item], serviceTitles: [String]) -> [String] {
        let service = Set(serviceTitles.map(normalized))
        var sections: [[Item]] = [[]]
        for item in items {
            if normalized(item.title).isEmpty {
                if !(sections.last?.isEmpty ?? true) { sections.append([]) }
            } else {
                sections[sections.count - 1].append(item)
            }
        }
        var chosen = sections.filter { $0.contains { service.contains(normalized($0.title)) } }
        if chosen.isEmpty, let last = sections.last(where: { $0.contains(where: \.enabled) }) {
            chosen = [last]
        }
        var seen = Set<String>()
        var titles: [String] = []
        for item in chosen.joined() {
            let title = item.title
            guard !service.contains(normalized(title)), seen.insert(title).inserted else { continue }
            titles.append(title)
        }
        return titles
    }

    static func normalized(_ title: String) -> String {
        title.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

@MainActor
public final class AXWindowService: WindowService {
    public private(set) var sessions: [SessionWindow] = []
    public var onChange: (() -> Void)?

    /// Запомненное окно клиента.
    private struct Known {
        let token: Int
        let pid: pid_t
        let bundleID: String
        var title: String
        let element: AXUIElement
    }

    private var clients: [RDPClient] = []
    private var known: [Known] = []
    /// Заголовки сессий из меню «Окно» по процессу клиента; нет ключа — меню
    /// не прочиталось.
    private var menus: [pid_t: [String]] = [:]
    private var nextToken = 1
    private var timers: [Timer] = []

    public init() {
        AX.limitMessagingTimeout()
        let center = NSWorkspace.shared.notificationCenter
        let names = [
            NSWorkspace.didActivateApplicationNotification,
            NSWorkspace.didLaunchApplicationNotification,
            NSWorkspace.didTerminateApplicationNotification,
        ]
        for name in names {
            center.addObserver(forName: name, object: nil, queue: .main) { [weak self] note in
                let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
                let name = note.name
                MainActor.assumeIsolated { self?.workspaceEvent(name, app: app) }
            }
        }
        // Окна — раз в секунду, пока клиент впереди; меню — раз в 2 с.
        timers.append(Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.rememberFrontmost() }
        })
        timers.append(Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.refresh() }
        })
    }

    public func configure(clients: [RDPClient]) {
        self.clients = clients
        let ids = Set(clients.map(\.bundleID))
        known.removeAll { !ids.contains($0.bundleID) }
        rememberFrontmost()
        refresh()
    }

    public func frontmostSession() -> SessionWindow? {
        guard let app = NSWorkspace.shared.frontmostApplication,
              let client = client(of: app),
              let focused: AXUIElement = AX.attribute(AX.application(app.processIdentifier), kAXFocusedWindowAttribute)
        else { return nil }
        let index = remember(focused, pid: app.processIdentifier, bundleID: client.bundleID).index
        let window = known[index]
        recompute()
        guard isSessionTitle(window.title, of: client) else { return nil }
        return SessionWindow(
            clientBundleID: client.bundleID, title: window.title,
            window: TyperKit.WindowRef(pid: window.pid, token: window.token)
        )
    }

    public func raise(_ window: TyperKit.WindowRef, completion: @escaping (Bool) -> Void) {
        guard let target = known.first(where: { $0.token == window.token && $0.pid == window.pid }),
              let app = NSRunningApplication(processIdentifier: window.pid)
        else {
            DispatchQueue.main.async { completion(false) }
            return
        }
        let element = target.element
        if AX.attribute(element, kAXMinimizedAttribute) == true {
            AXUIElementSetAttributeValue(element, kAXMinimizedAttribute as CFString, kCFBooleanFalse)
        }
        AXUIElementSetAttributeValue(element, kAXMainAttribute as CFString, kCFBooleanTrue)
        if AXUIElementPerformAction(element, kAXRaiseAction as CFString) == .invalidUIElement {
            // Окно закрыто. Другие ошибки (клиент не ответил вовремя) не
            // означают, что подъёма не будет, — проверяем фокус.
            known.removeAll { $0.token == target.token }
            recompute()
            DispatchQueue.main.async { completion(false) }
            return
        }
        // Окно с другого стола выходит, когда активируют клиент: macOS
        // переключает рабочий стол (прогон 9).
        NSApp.yieldActivation(to: app)
        app.activate()

        let deadline = Date().addingTimeInterval(1.5)
        Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { [weak self] timer in
            MainActor.assumeIsolated {
                let focused = self?.isFocused(window, app: app) ?? false
                if focused || Date() >= deadline {
                    timer.invalidate()
                    // Фокус приходит раньше, чем заканчивается анимация смены
                    // рабочего стола; прототип ждал 400 мс и символов не терял.
                    guard focused else { return completion(false) }
                    DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(250)) {
                        completion(true)
                    }
                }
            }
        }
    }

    /// Окно — сфокусированное у клиента, и клиент впереди: сфокусированное
    /// окно — ключевое окно клиента и до его активации.
    private func isFocused(_ window: TyperKit.WindowRef, app: NSRunningApplication) -> Bool {
        guard app.isActive,
              let target = known.first(where: { $0.token == window.token }),
              let focused: AXUIElement = AX.attribute(AX.application(window.pid), kAXFocusedWindowAttribute)
        else { return false }
        return CFEqual(focused, target.element)
    }

    // MARK: Слежение

    private func workspaceEvent(_ name: Notification.Name, app: NSRunningApplication?) {
        guard let app, client(of: app) != nil else { return }
        switch name {
        case NSWorkspace.didTerminateApplicationNotification:
            known.removeAll { $0.pid == app.processIdentifier }
            menus[app.processIdentifier] = nil
            recompute()
        case NSWorkspace.didActivateApplicationNotification:
            rememberFrontmost()
            refresh()
        default:
            refresh()
        }
    }

    /// Запоминает сфокусированное окно и окна текущего стола, если клиент
    /// впереди.
    private func rememberFrontmost() {
        guard let app = NSWorkspace.shared.frontmostApplication, let client = client(of: app) else { return }
        let pid = app.processIdentifier
        let element = AX.application(pid)
        var windows: [AXUIElement] = AX.attribute(element, kAXWindowsAttribute) ?? []
        if let focused: AXUIElement = AX.attribute(element, kAXFocusedWindowAttribute) {
            windows.append(focused)
        }
        for window in windows {
            remember(window, pid: pid, bundleID: client.bundleID)
        }
        recompute()
    }

    /// Находит окно среди запомненных (сравнение ссылок — `CFEqual`) или
    /// запоминает; обновляет заголовок.
    @discardableResult
    private func remember(_ element: AXUIElement, pid: pid_t, bundleID: String) -> (index: Int, isNew: Bool) {
        let title: String = AX.attribute(element, kAXTitleAttribute) ?? ""
        if let i = known.firstIndex(where: { CFEqual($0.element, element) }) {
            known[i].title = title
            return (i, false)
        }
        known.append(Known(token: nextToken, pid: pid, bundleID: bundleID, title: title, element: element))
        nextToken += 1
        return (known.count - 1, true)
    }

    /// Меню «Окно» всех запущенных клиентов и заголовки запомненных окон;
    /// закрытые окна выбрасываются.
    private func refresh() {
        var running: [pid_t: RDPClient] = [:]
        for client in clients {
            for app in NSRunningApplication.runningApplications(withBundleIdentifier: client.bundleID) {
                running[app.processIdentifier] = client
            }
        }
        menus = [:]
        for (pid, client) in running {
            if let items = WindowMenuReader.items(pid: pid) {
                menus[pid] = WindowMenuReader.sessionTitles(items, serviceTitles: client.serviceWindowTitles)
            }
        }
        // Окно выбрасываем, только если ссылка больше не действует:
        // клиент, не ответивший вовремя, окна не закрыл. Его окна в этот раз
        // пропускаем, чтобы не ждать таймаута на каждом.
        var busy = Set<pid_t>()
        known.removeAll { running[$0.pid] == nil }
        known = known.compactMap { window in
            guard !busy.contains(window.pid) else { return window }
            let (title, error): (String?, AXError) = AX.read(window.element, kAXTitleAttribute)
            switch error {
            case .invalidUIElement:
                return nil
            case .cannotComplete:
                busy.insert(window.pid)
                return window
            default:
                var window = window
                if let title { window.title = title }
                return window
            }
        }
        recompute()
    }

    /// Сессии по порядку клиентов в настройках: заголовки из меню, к каждому —
    /// запомненные окна с тем же заголовком. Меню не прочиталось — сессии
    /// из запомненных окон.
    private func recompute() {
        var result: [SessionWindow] = []
        for client in clients {
            let pids = NSRunningApplication.runningApplications(withBundleIdentifier: client.bundleID)
                .map(\.processIdentifier)
            for pid in pids {
                let windows = known.filter { $0.pid == pid && isSessionTitle($0.title, of: client) }
                let session = { (window: Known) in
                    SessionWindow(
                        clientBundleID: client.bundleID, title: window.title,
                        window: TyperKit.WindowRef(pid: window.pid, token: window.token)
                    )
                }
                if let titles = menus[pid] {
                    for title in titles {
                        let matching = windows.filter { $0.title == title }
                        if matching.isEmpty {
                            result.append(SessionWindow(clientBundleID: client.bundleID, title: title, window: nil))
                        } else {
                            result += matching.map(session)
                        }
                    }
                } else {
                    result += windows.map(session)
                }
            }
        }
        guard result != sessions else { return }
        sessions = result
        onChange?()
    }

    private func client(of app: NSRunningApplication) -> RDPClient? {
        guard let bundleID = app.bundleIdentifier else { return nil }
        return clients.first { $0.bundleID == bundleID }
    }

    private func isSessionTitle(_ title: String, of client: RDPClient) -> Bool {
        let title = WindowMenuReader.normalized(title)
        return !title.isEmpty && !client.serviceWindowTitles.map(WindowMenuReader.normalized).contains(title)
    }
}
