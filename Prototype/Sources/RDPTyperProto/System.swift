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
        guard let bar: AXUIElement = attribute(app, kAXMenuBarAttribute) else { return [] }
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
        if let title: String = attribute(element, kAXTitleAttribute),
           title.localizedCaseInsensitiveContains("unicode") || title.localizedCaseInsensitiveContains("scancode") {
            let mark: String? = attribute(element, "AXMenuItemMarkChar")
            found.append(Item(title: title, marked: !(mark ?? "").isEmpty))
        }
        let children: [AXUIElement] = attribute(element, kAXChildrenAttribute) ?? []
        for child in children { walk(child, depth: depth + 1, into: &found) }
    }

    private static func attribute<T>(_ element: AXUIElement, _ name: String) -> T? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success else { return nil }
        return value as? T
    }
}
