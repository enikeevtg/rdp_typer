// Связь с системой: глобальные сочетания (Carbon), остановка по
// физическому вводу, разрешения.

import AppKit
import ApplicationServices
import Carbon.HIToolbox
import TyperCore

/// Глобальные сочетания через `RegisterEventHotKey`: перехватывается ровно
/// зарегистрированная комбинация, остальные клавиши идут как обычно.
final class HotKeys {
    static let shared = HotKeys()

    private var handlers: [UInt32: () -> Void] = [:]
    private var refs: [EventHotKeyRef] = []
    private var installed = false

    /// - Returns: `noErr` или код ошибки (например, сочетание уже занято).
    func register(id: UInt32, keyCode: Int, modifiers: Int, handler: @escaping () -> Void) -> OSStatus {
        installIfNeeded()
        var ref: EventHotKeyRef?
        let hotKeyID = EventHotKeyID(signature: OSType(0x5244_5054), id: id)
        let status = RegisterEventHotKey(
            UInt32(keyCode), UInt32(modifiers), hotKeyID, GetApplicationEventTarget(), 0, &ref
        )
        if status == noErr, let ref {
            refs.append(ref)
            handlers[id] = handler
        }
        return status
    }

    fileprivate func fire(_ id: UInt32) {
        DispatchQueue.main.async { self.handlers[id]?() }
    }

    private func installIfNeeded() {
        guard !installed else { return }
        installed = true
        var spec = EventTypeSpec(
            eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed)
        )
        InstallEventHandler(GetApplicationEventTarget(), { _, event, _ in
            var hotKeyID = EventHotKeyID()
            GetEventParameter(
                event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID),
                nil, MemoryLayout<EventHotKeyID>.size, nil, &hotKeyID
            )
            HotKeys.shared.fire(hotKeyID.id)
            return noErr
        }, 1, &spec, nil, nil)
    }
}

/// Останавливает набор на любом физическом нажатии клавиши или клике.
/// Свои события отличает по `eventSourceUserData`.
final class StopWatcher {
    private var monitors: [Any] = []

    func start(onStop: @escaping (String) -> Void) {
        stop()
        let mask: NSEvent.EventTypeMask = [
            .keyDown, .flagsChanged, .leftMouseDown, .rightMouseDown, .otherMouseDown,
        ]
        let modifiers: NSEvent.ModifierFlags = [.shift, .control, .option, .command]
        let check: (NSEvent) -> Void = { event in
            let marker = event.cgEvent?.getIntegerValueField(.eventSourceUserData) ?? -1
            guard marker != eventMarker else { return }
            // Модификатор останавливает при нажатии, отпускание пропускаем.
            if event.type == .flagsChanged, event.modifierFlags.intersection(modifiers).isEmpty { return }
            let what = switch event.type {
            case .keyDown: "клавиша \(event.keyCode)"
            case .flagsChanged: "модификатор \(event.keyCode)"
            default: "клик мыши"
            }
            onStop("\(what), userData=\(marker)")
        }
        if let global = NSEvent.addGlobalMonitorForEvents(matching: mask, handler: check) {
            monitors.append(global)
        }
        if let local = NSEvent.addLocalMonitorForEvents(matching: mask, handler: { check($0); return $0 }) {
            monitors.append(local)
        }
    }

    func stop() {
        monitors.forEach(NSEvent.removeMonitor)
        monitors.removeAll()
    }
}

struct Permissions: Equatable {
    /// Отправка событий (`CGEventPost`).
    var post: Bool
    /// Слежение за вводом (остановка по физическому нажатию).
    var listen: Bool
    /// «Универсальный доступ».
    var accessibility: Bool

    static func current() -> Permissions {
        Permissions(
            post: CGPreflightPostEventAccess(),
            listen: CGPreflightListenEventAccess(),
            accessibility: AXIsProcessTrusted()
        )
    }

    static func request() {
        _ = CGRequestPostEventAccess()
        _ = CGRequestListenEventAccess()
        _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
    }
}

/// Режим клавиатуры Windows App — по отметке в его меню (Connections →
/// Keyboard Mode). Меню читается через Accessibility, не открываясь.
enum KeyboardModeReader {
    struct Item {
        var title: String
        var marked: Bool
    }

    /// Пункты меню, в названии которых есть «Unicode» или «Scancode».
    static func items(pid: pid_t) -> [Item] {
        let app = AXUIElementCreateApplication(pid)
        guard let bar: AXUIElement = axAttribute(app, kAXMenuBarAttribute) else { return [] }
        var found: [Item] = []
        walk(bar, depth: 0, into: &found)
        return found
    }

    static func mode(_ items: [Item]) -> TypingMethod? {
        guard let marked = items.first(where: \.marked) else { return nil }
        if marked.title.localizedCaseInsensitiveContains("unicode") { return .unicode }
        if marked.title.localizedCaseInsensitiveContains("scancode") { return .scancode }
        return nil
    }

    private static func walk(_ element: AXUIElement, depth: Int, into found: inout [Item]) {
        guard depth < 6 else { return }
        if let title: String = axAttribute(element, kAXTitleAttribute),
           title.localizedCaseInsensitiveContains("unicode") || title.localizedCaseInsensitiveContains("scancode") {
            let mark: String? = axAttribute(element, "AXMenuItemMarkChar")
            found.append(Item(title: title, marked: !(mark ?? "").isEmpty))
        }
        let children: [AXUIElement] = axAttribute(element, kAXChildrenAttribute) ?? []
        for child in children { walk(child, depth: depth + 1, into: &found) }
    }

}

func axAttribute<T>(_ element: AXUIElement, _ name: String) -> T? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success else { return nil }
    return value as? T
}

/// Окна приложения через Accessibility — для выбора, какие из них чаты.
enum WindowLister {
    struct Window: CustomStringConvertible {
        var title: String
        var role: String
        var subrole: String
        var size: CGSize
        var minimized: Bool
        var main: Bool
        var fullScreen: Bool

        var description: String {
            var flags: [String] = []
            if main { flags.append("главное") }
            if minimized { flags.append("свёрнуто") }
            if fullScreen { flags.append("на весь экран") }
            let size = "\(Int(self.size.width))×\(Int(self.size.height))"
            return "«\(title)» \(role)/\(subrole) \(size) \(flags.joined(separator: ", "))"
        }
    }

    /// Код результата чтения `AXWindows` — для диагностики пустого списка.
    static func windowsError(pid: pid_t) -> AXError {
        var value: CFTypeRef?
        return AXUIElementCopyAttributeValue(AXUIElementCreateApplication(pid), kAXWindowsAttribute as CFString, &value)
    }

    /// Окна всех рабочих столов по данным WindowServer. Заголовки отдаются
    /// только с разрешением «Запись экрана» — без него `name` пустой.
    static func serverWindows(pids: Set<pid_t>) -> [String] {
        let options: CGWindowListOption = [.optionAll, .excludeDesktopElements]
        let list = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] ?? []
        return list.compactMap { info in
            guard let pid = info[kCGWindowOwnerPID as String] as? pid_t, pids.contains(pid) else { return nil }
            let number = info[kCGWindowNumber as String] as? Int ?? 0
            let layer = info[kCGWindowLayer as String] as? Int ?? 0
            let owner = info[kCGWindowOwnerName as String] as? String ?? "?"
            let name = info[kCGWindowName as String] as? String
            let onscreen = info[kCGWindowIsOnscreen as String] as? Bool ?? false
            var size = "?"
            if let bounds = info[kCGWindowBounds as String] as? [String: CGFloat] {
                size = "\(Int(bounds["Width"] ?? 0))×\(Int(bounds["Height"] ?? 0))"
            }
            return "#\(number) \(owner)[\(pid)] слой \(layer) \(size)"
                + (onscreen ? " на экране" : "") + (name.map { " «\($0)»" } ?? "")
        }
    }

    static func windows(pid: pid_t) -> [Window] {
        let app = AXUIElementCreateApplication(pid)
        let elements: [AXUIElement] = axAttribute(app, kAXWindowsAttribute) ?? []
        return elements.map { element in
            var size = CGSize.zero
            if let value: AXValue = axAttribute(element, kAXSizeAttribute) {
                AXValueGetValue(value, .cgSize, &size)
            }
            return Window(
                title: axAttribute(element, kAXTitleAttribute) ?? "",
                role: axAttribute(element, kAXRoleAttribute) ?? "?",
                subrole: axAttribute(element, kAXSubroleAttribute) ?? "?",
                size: size,
                minimized: axAttribute(element, kAXMinimizedAttribute) ?? false,
                main: axAttribute(element, kAXMainAttribute) ?? false,
                fullScreen: axAttribute(element, "AXFullScreen") ?? false
            )
        }
    }
}

/// Окна приложения по его меню «Окно»: там перечислены окна всех рабочих
/// столов, а `AXWindows` отдаёт только окна текущего. Только чтение: нажатие
/// пункта закрытого меню через Accessibility открывает меню у клиента и
/// оставляет его висеть, перехватывая ввод (прогон 8).
enum WindowMenu {
    struct Item: Identifiable {
        let id: Int
        var title: String
        var marked: Bool
        var enabled: Bool
        var element: AXUIElement
    }

    static let menuTitles = ["Window", "Окно"]

    /// - Returns: заголовки меню верхнего уровня (для диагностики) и пункты
    ///   меню «Окно».
    static func read(pid: pid_t) -> (topTitles: [String], items: [Item]) {
        let app = AXUIElementCreateApplication(pid)
        guard let bar: AXUIElement = axAttribute(app, kAXMenuBarAttribute) else { return ([], []) }
        let top: [AXUIElement] = axAttribute(bar, kAXChildrenAttribute) ?? []
        let titles = top.map { (axAttribute($0, kAXTitleAttribute) as String?) ?? "" }
        guard let index = titles.firstIndex(where: menuTitles.contains),
              let menu = (axAttribute(top[index], kAXChildrenAttribute) as [AXUIElement]?)?.first
        else { return (titles, []) }
        let elements: [AXUIElement] = axAttribute(menu, kAXChildrenAttribute) ?? []
        let items = elements.enumerated().map { i, element in
            Item(
                id: i,
                title: axAttribute(element, kAXTitleAttribute) ?? "",
                marked: !((axAttribute(element, "AXMenuItemMarkChar") as String?) ?? "").isEmpty,
                enabled: axAttribute(element, kAXEnabledAttribute) ?? false,
                element: element
            )
        }
        return (titles, items)
    }
}

/// Запоминает окна клиента, пока пользователь в них работает: `AXWindows`
/// не отдаёт окна других рабочих столов, но полученная однажды ссылка на окно
/// остаётся рабочей и позволяет поднять его откуда угодно.
final class WindowTracker {
    struct Known: Identifiable {
        let id: Int
        let pid: pid_t
        var title: String
        var element: AXUIElement
        var seen: Date
    }

    private(set) var known: [Known] = []
    private var nextID = 0

    /// Добавляет сфокусированное окно и окна текущего рабочего стола.
    /// - Returns: изменился ли список.
    @discardableResult
    func remember(pid: pid_t) -> Bool {
        let app = AXUIElementCreateApplication(pid)
        var elements: [AXUIElement] = axAttribute(app, kAXWindowsAttribute) ?? []
        if let focused: AXUIElement = axAttribute(app, kAXFocusedWindowAttribute) {
            elements.append(focused)
        }
        var changed = false
        for element in elements {
            let title: String = axAttribute(element, kAXTitleAttribute) ?? ""
            if let i = known.firstIndex(where: { CFEqual($0.element, element) }) {
                if known[i].title != title { known[i].title = title; changed = true }
                known[i].seen = Date()
            } else {
                known.append(Known(id: nextID, pid: pid, title: title, element: element, seen: Date()))
                nextID += 1
                changed = true
            }
        }
        // Закрытые окна: ссылка больше не отвечает.
        let before = known.count
        known.removeAll { (axAttribute($0.element, kAXRoleAttribute) as String?) == nil }
        return changed || known.count != before
    }

    /// Поднимает окно и делает его главным; рабочий стол переключится, когда
    /// приложение активируют.
    static func raise(_ window: Known) -> AXError {
        AXUIElementSetAttributeValue(window.element, kAXMainAttribute as CFString, kCFBooleanTrue)
        return AXUIElementPerformAction(window.element, kAXRaiseAction as CFString)
    }

    static func isFocused(_ window: Known, pid: pid_t) -> Bool {
        let app = AXUIElementCreateApplication(pid)
        guard let focused: AXUIElement = axAttribute(app, kAXFocusedWindowAttribute) else { return false }
        return CFEqual(focused, window.element)
    }
}

/// Выход из зависшего меню клиента: `AXCancel` на пунктах строки меню и их
/// меню, затем Esc прямо в процесс.
enum MenuRescue {
    static func cancel(pid: pid_t) -> [String] {
        var log: [String] = []
        let app = AXUIElementCreateApplication(pid)
        guard let bar: AXUIElement = axAttribute(app, kAXMenuBarAttribute) else {
            return ["строка меню не прочиталась"]
        }
        for item in (axAttribute(bar, kAXChildrenAttribute) as [AXUIElement]?) ?? [] {
            let title: String = axAttribute(item, kAXTitleAttribute) ?? ""
            for menu in (axAttribute(item, kAXChildrenAttribute) as [AXUIElement]?) ?? [] {
                let result = AXUIElementPerformAction(menu, kAXCancelAction as CFString)
                if result == .success { log.append("«\(title)»: меню отменено") }
            }
            let result = AXUIElementPerformAction(item, kAXCancelAction as CFString)
            if result == .success { log.append("«\(title)»: пункт отменён") }
        }
        let source = CGEventSource(stateID: .privateState)
        for down in [true, false] {
            CGEvent(keyboardEventSource: source, virtualKey: 53, keyDown: down)?.postToPid(pid)
        }
        log.append("Esc отправлен в процесс")
        return log
    }
}
