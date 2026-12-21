// Окна сессий RDP-клиентов через Accessibility.
//
// `AXWindows` отдаёт окна только текущего рабочего стола (прогон 7б), а
// сессии обычно на весь экран или на другом столе. Поэтому:
// - список сессий — заголовки из меню «Окно» клиента: там окна всех столов
//   (прогон 8). При переходе пункт выбирается только в раскрытом меню;
// - окна запоминаются, пока клиент впереди: полученная однажды ссылка
//   остаётся рабочей и поднимает окно с любого стола (прогон 9).

import AppKit
import ApplicationServices
import TyperKit

/// Меню «Окно» клиента: чтение и выбор раздела со списком окон.
enum WindowMenuReader {
    struct Item {
        var title: String
        var enabled: Bool
        let element: AXUIElement
    }

    static let menuTitles = ["Window", "Окно"]

    static func windowMenu(pid: pid_t) -> (button: AXUIElement, menu: AXUIElement)? {
        guard let bar: AXUIElement = AX.attribute(AX.application(pid), kAXMenuBarAttribute),
              let top: [AXUIElement] = AX.attribute(bar, kAXChildrenAttribute),
              let windowItem = top.first(where: { menuTitles.contains(AX.attribute($0, kAXTitleAttribute) ?? "") }),
              let menu = (AX.attribute(windowItem, kAXChildrenAttribute) as [AXUIElement]?)?.first
        else { return nil }
        return (windowItem, menu)
    }

    static func items(in menu: AXUIElement) -> [Item]? {
        guard let elements: [AXUIElement] = AX.attribute(menu, kAXChildrenAttribute) else { return nil }
        return elements.map { element in
            Item(
                title: AX.attribute(element, kAXTitleAttribute) ?? "",
                enabled: AX.attribute(element, kAXEnabledAttribute) ?? false,
                element: element
            )
        }
    }

    /// Заголовки окон сессий: раздел окон (тот, где есть служебный заголовок
    /// клиента; таких может быть несколько — у Windows App «Settings» бывает
    /// отдельным разделом в конце; иначе последний раздел с доступными
    /// пунктами), без служебных. Повторы важны при выборе пункта по заголовку.
    ///
    /// Пример Windows App: Fill, Center, —, Move & Resize, Full Screen Tile, —,
    /// Remove Window from Set, Minimize, Close, —, Exit Full Screen, Fit to
    /// Window, —, Connection Center, arsan-win, tatenergo[, —, Settings].
    static func sessionItems(_ items: [Item], serviceTitles: [String], knownTitles: [String]? = nil) -> [Item] {
        let service = Set(serviceTitles.map(normalized))
        let titleCounts = Dictionary(grouping: items, by: { normalized($0.title) })
        let anchors = service.union((knownTitles ?? []).map(normalized).filter { titleCounts[$0]?.count == 1 })
        var sections: [[Item]] = [[]]
        for item in items {
            if normalized(item.title).isEmpty {
                if !(sections.last?.isEmpty ?? true) { sections.append([]) }
            } else {
                sections[sections.count - 1].append(item)
            }
        }
        var chosen = sections.filter { $0.contains { anchors.contains(normalized($0.title)) } }
        // Без подтверждённого раздела можно показать заголовки в списке,
        // но нельзя нажимать пункт: последний раздел может содержать команды.
        if knownTitles == nil, chosen.isEmpty, let last = sections.last(where: { $0.contains(where: \.enabled) }) {
            chosen = [last]
        }
        return chosen.joined().filter { !service.contains(normalized($0.title)) }
    }

    static func uniqueItem(titled title: String, in menu: AXUIElement, client: RDPClient, knownTitles: [String]) throws -> Item {
        guard let items = items(in: menu) else { throw WindowLookupError.unavailable }
        return try uniqueItem(titled: title, in: items, client: client, knownTitles: knownTitles)
    }

    static func uniqueItem(titled title: String, in items: [Item], client: RDPClient, knownTitles: [String] = []) throws -> Item {
        let matches = sessionItems(items, serviceTitles: client.serviceWindowTitles, knownTitles: knownTitles)
            .filter { $0.title == title }
        guard matches.count <= 1 else { throw WindowLookupError.ambiguous }
        guard let item = matches.first else { throw WindowLookupError.unavailable }
        return item
    }

    static func uniqueServiceItem(titled titles: Set<String>, in menu: AXUIElement) throws -> Item {
        guard let items = items(in: menu) else { throw WindowLookupError.unavailable }
        let matches = items.filter { titles.contains($0.title) }
        guard matches.count <= 1 else { throw WindowLookupError.ambiguous }
        guard let item = matches.first else { throw WindowLookupError.unavailable }
        return item
    }

    /// Меню задаёт число окон с таким заголовком. Если запомненных окон
    /// больше, берём последние найденные: старые ссылки могут пережить
    /// переподключение до следующей проверки Accessibility.
    static func sessions(titled titles: [String], clientBundleID: String, known: [SessionWindow]) -> [SessionWindow] {
        let counts = titles.reduce(into: [String: Int]()) { $0[$1, default: 0] += 1 }
        let windows = Dictionary(grouping: known, by: \.title)
        var seen = Set<String>()
        return titles.filter { seen.insert($0).inserted }.flatMap { title in
            guard let matching = windows[title] else {
                return [SessionWindow(clientBundleID: clientBundleID, title: title, window: nil)]
            }
            return Array(matching.suffix(counts[title, default: 1]))
        }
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
    private var connectionCenters: [pid_t: AXUIElement] = [:]
    /// Заголовки сессий из меню «Окно» по процессу клиента; нет ключа — меню
    /// не прочиталось.
    private var menus: [pid_t: [String]] = [:]
    private var nextToken = 1
    private var activeSpaceRevision: UInt64 = 0
    private var workspaceObservers: [NSObjectProtocol] = []
    private var timers: [Timer] = []

    public init() {
        AX.limitMessagingTimeout()
        let center = NSWorkspace.shared.notificationCenter
        let names = [
            NSWorkspace.didActivateApplicationNotification,
            NSWorkspace.didLaunchApplicationNotification,
            NSWorkspace.didTerminateApplicationNotification,
            NSWorkspace.activeSpaceDidChangeNotification,
        ]
        workspaceObservers = names.map { name in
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

    isolated deinit {
        let center = NSWorkspace.shared.notificationCenter
        workspaceObservers.forEach { center.removeObserver($0) }
        timers.forEach { $0.invalidate() }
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
        guard !isConnectionCenter(focused, pid: app.processIdentifier, client: client) else { return nil }
        let index = remember(focused, pid: app.processIdentifier, client: client).index
        let window = known[index]
        recompute()
        guard isSessionTitle(window.title, of: client) else { return nil }
        return SessionWindow(
            clientBundleID: client.bundleID, title: window.title,
            window: TyperKit.WindowRef(pid: window.pid, token: window.token)
        )
    }

    public func isFocused(_ window: TyperKit.WindowRef, in session: CredentialSession) -> Bool {
        guard let app = NSWorkspace.shared.frontmostApplication, app.processIdentifier == window.pid,
              app.bundleIdentifier == session.clientBundleID,
              let target = known.first(where: { $0.token == window.token && $0.pid == window.pid }),
              isFocused(target.element, in: app)
        else { return false }
        return AX.attribute(target.element, kAXTitleAttribute) == session.title
    }

    public func launchConnection(file: URL, clientBundleID: String, completion: @escaping (Result<Void, Error>) -> Void) {
        guard file.isFileURL, file.pathExtension.lowercased() == "rdp",
              let values = try? file.resolvingSymlinksInPath().resourceValues(forKeys: [.isRegularFileKey, .isReadableKey]),
              values.isRegularFile == true, values.isReadable == true else {
            completion(.failure(ConnectionLaunchError.unavailableFile))
            return
        }
        guard let application = NSWorkspace.shared.urlForApplication(withBundleIdentifier: clientBundleID) else {
            completion(.failure(ConnectionLaunchError.unavailableClient))
            return
        }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        NSWorkspace.shared.open([file], withApplicationAt: application, configuration: configuration) { app, error in
            DispatchQueue.main.async {
                if let error {
                    completion(.failure(error))
                } else if app != nil {
                    completion(.success(()))
                } else {
                    completion(.failure(ConnectionLaunchError.launchFailed))
                }
            }
        }
    }

    public func launchSavedDevice(named name: String, completion: @escaping (Result<Void, Error>) -> Void) {
        Task { @MainActor in
            do {
                let app = try await windowsApp()
                do { try await activateForWindowSelection(app) }
                catch { throw SavedDeviceError.activationFailed }
                let application = AX.application(app.processIdentifier)
                var center: AXUIElement?
                guard try await waitUntil(timeout: .seconds(5), {
                    guard app.isActive else { return false }
                    if let focused: AXUIElement = AX.attribute(application, kAXFocusedWindowAttribute),
                       WindowsAppDeviceReader.isConnectionCenter(focused) {
                        center = focused
                        return true
                    }
                    let visible: [AXUIElement] = AX.attribute(application, kAXWindowsAttribute) ?? []
                    let centers = visible.filter(WindowsAppDeviceReader.isConnectionCenter)
                    guard centers.count <= 1 else { throw SavedDeviceError.centerUnavailable }
                    if let visibleCenter = centers.first {
                        if AX.attribute(visibleCenter, kAXMinimizedAttribute) == true {
                            AXUIElementSetAttributeValue(visibleCenter, kAXMinimizedAttribute as CFString, kCFBooleanFalse)
                        }
                        AXUIElementSetAttributeValue(visibleCenter, kAXMainAttribute as CFString, kCFBooleanTrue)
                        AXUIElementPerformAction(visibleCenter, kAXRaiseAction as CFString)
                        center = visibleCenter
                        return true
                    }
                    guard let menu = WindowMenuReader.windowMenu(pid: app.processIdentifier) else { return false }
                    do {
                        return try WindowMenuReader.uniqueServiceItem(titled: WindowsAppDeviceReader.centerMenuTitles, in: menu.menu).enabled
                    } catch WindowLookupError.unavailable { return false }
                }) else { throw SavedDeviceError.centerUnavailable }
                if center == nil {
                    for _ in 0..<2 {
                        if let selected = try await pickWindow(
                            app: app,
                            itemInMenu: { try WindowMenuReader.uniqueServiceItem(titled: WindowsAppDeviceReader.centerMenuTitles, in: $0) },
                            matchesWindow: WindowsAppDeviceReader.isConnectionCenter,
                            focusTimeout: .seconds(5)
                        ) {
                            center = selected
                            break
                        }
                    }
                }
                guard let center, await waitUntil({ isFocused(center, in: app) }) else { throw SavedDeviceError.centerUnavailable }
                connectionCenters[app.processIdentifier] = center
                known.removeAll { CFEqual($0.element, center) }
                recompute()
                var devicesTab: AXUIElement?
                guard try await waitUntil(timeout: .seconds(3), {
                    guard isFocused(center, in: app) else { return false }
                    devicesTab = try WindowsAppDeviceReader.devicesTab(in: center)
                    return devicesTab != nil
                }), let devicesTab else { throw SavedDeviceError.devicesUnavailable }
                try WindowsAppDeviceReader.selectDevicesTab(devicesTab)
                var device: AXUIElement?
                guard try await waitUntil(timeout: .seconds(3), {
                    guard isFocused(center, in: app) else { return false }
                    guard let currentTab = try WindowsAppDeviceReader.devicesTab(in: center),
                          WindowsAppDeviceReader.isDevicesTabSelected(currentTab) != false else { return false }
                    device = try WindowsAppDeviceReader.device(named: name, in: center, excluding: currentTab)
                    return device != nil
                }), let device else { throw SavedDeviceError.deviceUnavailable(name) }
                guard isFocused(center, in: app) else { throw WindowLookupError.focusFailed }
                let result = AXUIElementPerformAction(device, kAXPressAction as CFString)
                guard result == .success || result == .cannotComplete else { throw SavedDeviceError.deviceUnavailable(name) }
                completion(.success(()))
            } catch WindowLookupError.focusFailed {
                completion(.failure(SavedDeviceError.focusFailed))
            } catch is WindowLookupError {
                completion(.failure(SavedDeviceError.centerUnavailable))
            } catch {
                completion(.failure(error))
            }
        }
    }

    private func windowsApp() async throws -> NSRunningApplication {
        let bundleID = RDPClient.windowsApp.bundleID
        let running = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID)
        guard running.count <= 1 else { throw WindowLookupError.ambiguous }
        if let app = running.first { return app }
        guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) else {
            throw ConnectionLaunchError.unavailableClient
        }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        return try await NSWorkspace.shared.openApplication(at: url, configuration: configuration)
    }

    private enum ConnectionLaunchError: LocalizedError {
        case unavailableFile, unavailableClient, launchFailed

        var errorDescription: String? {
            switch self {
            case .unavailableFile: "Файл .rdp недоступен. Выберите его заново в настройках сессии."
            case .unavailableClient: "RDP-клиент не найден на Mac."
            case .launchFailed: "Не удалось открыть файл подключения."
            }
        }
    }

    public func raiseWindow(titled title: String, clientBundleID: String,
                            completion: @escaping (Result<TyperKit.WindowRef, WindowLookupError>) -> Void) {
        guard let client = clients.first(where: { $0.bundleID == clientBundleID }),
              isSessionTitle(title, of: client) else { return completion(.failure(.unavailable)) }
        let apps = NSRunningApplication.runningApplications(withBundleIdentifier: clientBundleID)
        guard apps.count <= 1 else { return completion(.failure(.ambiguous)) }
        guard let app = apps.first else { return completion(.failure(.unavailable)) }
        let pid = app.processIdentifier
        Task { @MainActor in
            do {
                guard let menu = WindowMenuReader.windowMenu(pid: pid) else { throw WindowLookupError.unavailable }

                // Даже у фонового клиента могут быть доступны окна текущего стола.
                let application = AX.application(pid)
                var visible: [AXUIElement] = AX.attribute(application, kAXWindowsAttribute) ?? []
                if let focused: AXUIElement = AX.attribute(application, kAXFocusedWindowAttribute),
                   !visible.contains(where: { CFEqual($0, focused) }) {
                    visible.append(focused)
                }
                let matches = visible.filter { AX.attribute($0, kAXTitleAttribute) == title }
                guard matches.count <= 1 else { throw WindowLookupError.ambiguous }
                let titles: [String] = visible.compactMap { AX.attribute($0, kAXTitleAttribute) }
                _ = try WindowMenuReader.uniqueItem(titled: title, in: menu.menu, client: client, knownTitles: titles)
                if let element = matches.first {
                    let index = remember(element, pid: pid, client: client).index
                    let ref = TyperKit.WindowRef(pid: pid, token: known[index].token)
                    recompute()
                    raise(ref) { focused in
                        let stillMatches = focused && AX.attribute(element, kAXTitleAttribute) == title
                        completion(stillMatches ? .success(ref) : .failure(.focusFailed))
                    }
                    return
                }

                let ref = try await selectWindowFromMenu(titled: title, client: client, app: app)
                completion(.success(ref))
            } catch {
                completion(.failure(error as? WindowLookupError ?? .unavailable))
            }
        }
    }

    private func selectWindowFromMenu(titled title: String, client: RDPClient, app: NSRunningApplication) async throws -> TyperKit.WindowRef {
        try await activateForWindowSelection(app)
        let pid = app.processIdentifier
        let application = AX.application(pid)
        let previous: AXUIElement? = AX.attribute(application, kAXFocusedWindowAttribute)
        let previousTitle: String? = previous.flatMap { AX.attribute($0, kAXTitleAttribute) }
        var targetWindow = previous
        if previousTitle != title {
            targetWindow = nil
            // Если меню исчезло до выбора пункта, раскрываем его ещё раз.
            for _ in 0..<2 {
                if let selected = try await pickWindow(titled: title, client: client, app: app) {
                    targetWindow = selected
                    break
                }
            }
        }
        guard let window = targetWindow else { throw WindowLookupError.unavailable }
        guard await settleFocus(on: window, in: app, previous: previous),
              AX.attribute(window, kAXTitleAttribute) == title else { throw WindowLookupError.focusFailed }
        let index = remember(window, pid: pid, client: client).index
        let ref = TyperKit.WindowRef(pid: pid, token: known[index].token)
        recompute()
        return ref
    }

    private func activateForWindowSelection(_ app: NSRunningApplication) async throws {
        if app.isActive { return }
        let spaceBeforeActivation = activeSpaceRevision
        let clientWasOnscreen = Self.hasOnscreenWindow(pid: app.processIdentifier)
        NSApp.yieldActivation(to: app)
        app.activate()
        guard await waitUntil({ app.isActive }) else { throw WindowLookupError.focusFailed }
        // Клиент может стать активным ещё до смены рабочего стола. В таком
        // случае меню, открытое сразу после активации, может исчезнуть.
        if !clientWasOnscreen {
            _ = await waitUntil(timeout: .seconds(1)) {
                activeSpaceRevision != spaceBeforeActivation || !app.isActive
            }
        }
        // Переход на другой стол происходит не при каждой активации.
        // По таймауту всё равно проверяем видимость пункта перед нажатием.
        guard app.isActive, !Task.isCancelled else { throw WindowLookupError.focusFailed }
    }

    /// nil — меню не показало доступный пункт. После нажатия пункта повторять
    /// выбор нельзя: ждём закрытия меню и запоминаем конкретное окно.
    private func pickWindow(titled title: String, client: RDPClient, app: NSRunningApplication) async throws -> AXUIElement? {
        let application = AX.application(app.processIdentifier)
        let windows: [AXUIElement] = AX.attribute(application, kAXWindowsAttribute) ?? []
        let titles: [String] = windows.compactMap { AX.attribute($0, kAXTitleAttribute) }
        return try await pickWindow(app: app,
            itemInMenu: { try WindowMenuReader.uniqueItem(titled: title, in: $0, client: client, knownTitles: titles) },
            matchesWindow: { AX.attribute($0, kAXTitleAttribute) == title }
        )
    }

    private func pickWindow(app: NSRunningApplication, itemInMenu: (AXUIElement) throws -> WindowMenuReader.Item,
                            matchesWindow: (AXUIElement) -> Bool, focusTimeout: Duration = .seconds(2)) async throws -> AXUIElement? {
        guard app.isActive else { throw WindowLookupError.focusFailed }
        let pid = app.processIdentifier
        let application = AX.application(pid)
        guard let menu = WindowMenuReader.windowMenu(pid: pid) else { throw WindowLookupError.unavailable }
        _ = try itemInMenu(menu.menu)
        // AXPress верхнего пункта может ждать окончания отслеживания меню
        // до таймаута. Проверяем само открытое меню после возврата из AX.
        let opened = await Task.detached {
            AXUIElementPerformAction(menu.button, kAXPressAction as CFString)
        }.value
        guard opened == .success || opened == .cannotComplete else { throw WindowLookupError.unavailable }
        var openMenu = menu.menu
        var didDismiss = false
        defer {
            if !didDismiss { AXUIElementPerformAction(openMenu, kAXCancelAction as CFString) }
        }
        var target: AXUIElement?
        let ready = try await waitUntil {
            guard app.isActive else { throw WindowLookupError.focusFailed }
            guard let current = WindowMenuReader.windowMenu(pid: pid) else { return false }
            openMenu = current.menu
            let item: WindowMenuReader.Item
            do {
                item = try itemInMenu(openMenu)
            } catch WindowLookupError.unavailable {
                return false
            }
            if item.enabled && Self.isVisibleMenuItem(item.element) { target = item.element }
            return target != nil
        }
        guard ready, let target else { return nil }
        let picked = AXUIElementPerformAction(target, kAXPressAction as CFString)
        guard picked == .success || picked == .cannotComplete else { throw WindowLookupError.focusFailed }
        var targetWindow: AXUIElement?
        guard try await waitUntil(timeout: focusTimeout, {
            guard app.isActive else { throw WindowLookupError.focusFailed }
            if targetWindow == nil, let focused: AXUIElement = AX.attribute(application, kAXFocusedWindowAttribute),
               matchesWindow(focused) {
                targetWindow = focused
            }
            didDismiss = !Self.isVisibleMenuItem(target) && AX.attribute(menu.button, kAXSelectedAttribute) != true
            return didDismiss && targetWindow != nil
        }) else { throw WindowLookupError.focusFailed }
        return targetWindow
    }

    /// Закрытое меню тоже отдаёт AXChildren. Только hit-test на экране
    /// подтверждает, что пункт сейчас действительно раскрыт и доступен.
    private static func isVisibleMenuItem(_ item: AXUIElement) -> Bool {
        guard let position: AXValue = AX.attribute(item, kAXPositionAttribute),
              let size: AXValue = AX.attribute(item, kAXSizeAttribute) else { return false }
        var origin = CGPoint.zero
        var extent = CGSize.zero
        guard AXValueGetValue(position, .cgPoint, &origin), AXValueGetValue(size, .cgSize, &extent),
              extent.width > 0, extent.height > 0 else { return false }
        var hit: AXUIElement?
        let result = AXUIElementCopyElementAtPosition(AXUIElementCreateSystemWide(),
            Float(origin.x + extent.width / 2), Float(origin.y + extent.height / 2), &hit)
        return result == .success && hit.map { CFEqual($0, item) } == true
    }

    private static func hasOnscreenWindow(pid: pid_t) -> Bool {
        let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        let windows = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] ?? []
        return windows.contains {
            $0[kCGWindowOwnerPID as String] as? pid_t == pid && $0[kCGWindowLayer as String] as? Int == 0
        }
    }

    private func waitUntil(timeout: Duration = .seconds(2), _ condition: () throws -> Bool) async rethrows -> Bool {
        let clock = ContinuousClock()
        let deadline = clock.now + timeout
        repeat {
            guard !Task.isCancelled else { return false }
            if try condition() { return true }
            if clock.now >= deadline { return false }
            do {
                try await clock.sleep(until: min(clock.now + .milliseconds(50), deadline))
            } catch {
                return false
            }
        } while true
    }

    public func raise(_ window: TyperKit.WindowRef, completion: @escaping (Bool) -> Void) {
        guard let target = known.first(where: { $0.token == window.token && $0.pid == window.pid }),
              let app = NSRunningApplication(processIdentifier: window.pid)
        else {
            DispatchQueue.main.async { completion(false) }
            return
        }
        let element = target.element
        let previous: AXUIElement? = AX.attribute(AX.application(window.pid), kAXFocusedWindowAttribute)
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

        Task { @MainActor in
            guard await waitUntil({ isFocused(element, in: app) }) else { return completion(false) }
            completion(await settleFocus(on: element, in: app, previous: previous))
        }
    }

    /// Во время смены рабочего стола Windows App иногда возвращает фокус
    /// предыдущему окну. В этом случае один раз поднимаем уже найденное окно.
    private func settleFocus(on window: AXUIElement, in app: NSRunningApplication, previous: AXUIElement?) async -> Bool {
        try? await Task.sleep(for: .milliseconds(400))
        if isFocused(window, in: app) { return true }
        guard let previous, isFocused(previous, in: app) else { return false }
        AXUIElementSetAttributeValue(window, kAXMainAttribute as CFString, kCFBooleanTrue)
        AXUIElementPerformAction(window, kAXRaiseAction as CFString)
        guard await waitUntil({ isFocused(window, in: app) }) else { return false }
        try? await Task.sleep(for: .milliseconds(400))
        return isFocused(window, in: app)
    }

    private func isFocused(_ window: AXUIElement, in app: NSRunningApplication) -> Bool {
        guard app.isActive, let focused: AXUIElement = AX.attribute(AX.application(app.processIdentifier), kAXFocusedWindowAttribute)
        else { return false }
        return CFEqual(focused, window)
    }

    // MARK: Слежение

    private func workspaceEvent(_ name: Notification.Name, app: NSRunningApplication?) {
        if name == NSWorkspace.activeSpaceDidChangeNotification {
            activeSpaceRevision &+= 1
            return
        }
        guard let app, client(of: app) != nil else { return }
        switch name {
        case NSWorkspace.didTerminateApplicationNotification:
            known.removeAll { $0.pid == app.processIdentifier }
            menus[app.processIdentifier] = nil
            connectionCenters[app.processIdentifier] = nil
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
            guard !isConnectionCenter(window, pid: pid, client: client) else { continue }
            remember(window, pid: pid, client: client)
        }
        recompute()
    }

    private func isConnectionCenter(_ element: AXUIElement, pid: pid_t, client: RDPClient) -> Bool {
        guard client.bundleID == RDPClient.windowsApp.bundleID else { return false }
        if let center = connectionCenters[pid], CFEqual(center, element) { return true }
        if known.contains(where: { CFEqual($0.element, element) }) { return false }
        guard WindowsAppDeviceReader.isConnectionCenter(element) else { return false }
        connectionCenters[pid] = element
        known.removeAll { CFEqual($0.element, element) }
        return true
    }

    /// Находит окно среди запомненных (сравнение ссылок — `CFEqual`) или
    /// запоминает; обновляет заголовок.
    @discardableResult
    private func remember(_ element: AXUIElement, pid: pid_t, client: RDPClient) -> (index: Int, isNew: Bool) {
        let title: String = AX.attribute(element, kAXTitleAttribute) ?? ""
        if let i = known.firstIndex(where: { CFEqual($0.element, element) }) {
            known[i].title = title
            return (i, false)
        }
        if isSessionTitle(title, of: client), known.contains(where: { $0.pid == pid && $0.title == title }) {
            // Одноимённое окно могло закрыться между опросами. Перед
            // публикацией проверяем старые ссылки и читаем текущее меню.
            known.removeAll { window in
                guard window.pid == pid, window.title == title else { return false }
                let (_, error): (String?, AXError) = AX.read(window.element, kAXTitleAttribute)
                return error == .invalidUIElement
            }
            menus[pid] = readSessionTitles(pid: pid, client: client)
        }
        known.append(Known(token: nextToken, pid: pid, bundleID: client.bundleID, title: title, element: element))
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
        for (pid, client) in running { menus[pid] = readSessionTitles(pid: pid, client: client) }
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

    private func readSessionTitles(pid: pid_t, client: RDPClient) -> [String]? {
        guard let menu = WindowMenuReader.windowMenu(pid: pid), let items = WindowMenuReader.items(in: menu.menu)
        else { return nil }
        return WindowMenuReader.sessionItems(items, serviceTitles: client.serviceWindowTitles).map(\.title)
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
                let windows = known.filter { $0.pid == pid && isSessionTitle($0.title, of: client) }.map { window in
                    SessionWindow(
                        clientBundleID: client.bundleID, title: window.title,
                        window: TyperKit.WindowRef(pid: window.pid, token: window.token)
                    )
                }
                if let titles = menus[pid] {
                    result += WindowMenuReader.sessions(titled: titles, clientBundleID: client.bundleID, known: windows)
                } else {
                    result += windows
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
