// Unicode-набор синтетическими нажатиями (перенесено из прототипа, прогоны
// 1–3, 9). Набор идёт в фоновом потоке: паузы — обычный sleep, остановка —
// флаг, который проверяется перед каждым шагом.

import AppKit
import ApplicationServices
import CoreGraphics
import Foundation
import TyperKit

/// Метка своих событий (`eventSourceUserData`): по ней остановка отличает
/// синтетические нажатия от физических.
let eventMarker: Int64 = 0x5244_5054  // "RDPT"

/// Флаг остановки: ставится на главном потоке, читается в потоке набора.
final class StopFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var value = false
    private var why: String?

    func set(_ reason: String) {
        lock.lock(); defer { lock.unlock() }
        if !value { value = true; why = reason }
    }

    var isSet: Bool { lock.lock(); defer { lock.unlock() }; return value }
    var reason: String? { lock.lock(); defer { lock.unlock() }; return why }
}

/// Коды клавиш (kVK_*).
enum KeyCode {
    static let returnKey: UInt16 = 36
    static let tab: UInt16 = 48
    static let shift: UInt16 = 56
    static let u: UInt16 = 32
    static let k: UInt16 = 40
}

/// Отправка событий от собственного источника. Источник с `privateState` —
/// своё состояние модификаторов, физическая клавиатура в него не попадает.
final class KeyPoster: @unchecked Sendable {
    /// Shift с битом левой клавиши (NX_DEVICELSHIFTKEYMASK) — так его помечает
    /// физическая клавиатура.
    static let shiftFlags = CGEventFlags(rawValue: CGEventFlags.maskShift.rawValue | 0x02)

    private let source: CGEventSource
    private let targetPID: Int32?

    init?(targetPID: Int32? = nil) {
        guard let source = CGEventSource(stateID: .privateState) else { return nil }
        source.userData = eventMarker
        self.source = source
        self.targetPID = targetPID
    }

    private func post(_ event: CGEvent?) {
        guard let event else { return }
        // Метка и в самом событии: источник её не всегда переносит.
        event.setIntegerValueField(.eventSourceUserData, value: eventMarker)
        if let targetPID {
            event.postToPid(targetPID)
        } else {
            event.post(tap: .cghidEventTap)
        }
    }

    func key(_ code: UInt16, down: Bool, flags: CGEventFlags = []) {
        let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)
        event?.flags = flags
        post(event)
    }

    /// Модификатор — событием flagsChanged, как от клавиатуры: флаги на
    /// обычном нажатии Windows App учитывает не во всех режимах.
    /// `flags` — состояние после события.
    func modifier(_ code: UInt16, down: Bool, flags: CGEventFlags) {
        let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)
        event?.type = .flagsChanged
        event?.flags = flags
        post(event)
    }

    func tap(_ code: UInt16, flags: CGEventFlags = [], holdMs: Int) {
        key(code, down: true, flags: flags)
        sleep(ms: holdMs)
        key(code, down: false, flags: flags)
    }

    /// Unicode-строка в событии с кодом клавиши 0; не больше 20 единиц UTF-16
    /// за событие — длинную графему режем.
    func unicode(_ text: String, holdMs: Int, canContinue: () -> Bool) -> Bool {
        let utf16 = Array(text.utf16)
        for start in stride(from: 0, to: utf16.count, by: 20) {
            if start != 0, !canContinue() { return false }
            let chunk = Array(utf16[start..<min(start + 20, utf16.count)])
            for down in [true, false] {
                let event = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: down)
                event?.flags = []
                event?.keyboardSetUnicodeString(stringLength: chunk.count, unicodeString: chunk)
                post(event)
                if down { sleep(ms: holdMs) }
            }
        }
        return true
    }

    /// ⇧Enter: Shift отдельными событиями flagsChanged вокруг Return.
    func shiftReturn(holdMs: Int) {
        modifier(KeyCode.shift, down: true, flags: Self.shiftFlags)
        tap(KeyCode.returnKey, flags: Self.shiftFlags, holdMs: holdMs)
        modifier(KeyCode.shift, down: false, flags: [])
    }

    /// ⌃⌘U / ⌃⌘K — режим клавиатуры Windows App. Только клавиша с флагами,
    /// без нажатий самих модификаторов: если клиент не примет сочетание как
    /// команду меню, в сессию не уйдут Ctrl и Win. Пауз до и после не нужно —
    /// сочетание и символы идут в одну очередь событий клиента (прогон 3).
    func modeShortcut(_ mode: KeyboardMode) {
        let code = mode == .unicode ? KeyCode.u : KeyCode.k
        tap(code, flags: [.maskControl, .maskCommand], holdMs: 10)
    }
}

func sleep(ms: Int) {
    if ms > 0 { usleep(UInt32(ms) * 1000) }
}

/// Ждёт, пока пользователь отпустит модификаторы сочетания (до `timeout`):
/// иначе первые символы уйдут как ⌃⌥⌘+буква.
func waitModifiersReleased(timeout: Double = 3) {
    let mask: CGEventFlags = [.maskCommand, .maskControl, .maskAlternate, .maskShift]
    let deadline = Date().addingTimeInterval(timeout)
    while !CGEventSource.flagsState(.combinedSessionState).intersection(mask).isEmpty, Date() < deadline {
        usleep(10_000)
    }
    usleep(50_000)
}

/// Останавливает набор на физическом нажатии клавиши, нажатии модификатора
/// (не отпускании) или клике. Свои события отличает по метке.
@MainActor
final class StopWatcher {
    private var monitors: [Any] = []

    func start(_ flag: StopFlag) {
        stop()
        let mask: NSEvent.EventTypeMask = [
            .keyDown, .flagsChanged, .leftMouseDown, .rightMouseDown, .otherMouseDown,
        ]
        let modifiers: NSEvent.ModifierFlags = [.shift, .control, .option, .command]
        let check: (NSEvent) -> Void = { event in
            let marker = event.cgEvent?.getIntegerValueField(.eventSourceUserData) ?? -1
            guard marker != eventMarker else { return }
            // Отпускание модификатора — не повод: после сочетания пользователь
            // отпускает клавиши уже во время набора.
            if event.type == .flagsChanged, event.modifierFlags.intersection(modifiers).isEmpty { return }
            let reason = switch event.type {
            case .keyDown: "нажата клавиша"
            case .flagsChanged: "нажат модификатор"
            default: "клик мыши"
            }
            flag.set(reason)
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

enum KeyboardMode: Sendable {
    case unicode
    case scancode
}

/// Режим клавиатуры клиента — по отметке в его меню (у Windows App
/// Connections → Keyboard Mode). Меню читается через Accessibility, не
/// открываясь (прогон 6: верно и в оконном, и в полноэкранном режиме).
/// Только чтение — пункты не нажимаются.
enum KeyboardModeReader {
    /// nil — пунктов режима нет или отмечен не Unicode/Scancode.
    static func mode(pid: pid_t) -> KeyboardMode? {
        guard let bar: AXUIElement = AX.attribute(AX.application(pid), kAXMenuBarAttribute) else { return nil }
        var marked: [String] = []
        walk(bar, depth: 0, into: &marked)
        guard let title = marked.first else { return nil }
        if title.localizedCaseInsensitiveContains("unicode") { return .unicode }
        if title.localizedCaseInsensitiveContains("scancode") { return .scancode }
        return nil
    }

    /// Заголовки отмеченных пунктов, в которых есть «Unicode» или «Scancode».
    private static func walk(_ element: AXUIElement, depth: Int, into marked: inout [String]) {
        guard depth < 6 else { return }
        if let title: String = AX.attribute(element, kAXTitleAttribute),
           title.localizedCaseInsensitiveContains("unicode") || title.localizedCaseInsensitiveContains("scancode") {
            let mark: String? = AX.attribute(element, "AXMenuItemMarkChar")
            if !(mark ?? "").isEmpty { marked.append(title) }
        }
        let children: [AXUIElement] = AX.attribute(element, kAXChildrenAttribute) ?? []
        for child in children { walk(child, depth: depth + 1, into: &marked) }
    }
}

/// Набор Unicode-способом в окно, которое сейчас впереди.
@MainActor
public final class UnicodeTypist: TypingService {
    public private(set) var isTyping = false
    public var onProgress: ((Int, Int) -> Void)?

    private var stopFlag: StopFlag?
    private let watcher = StopWatcher()

    public init() {
        AX.limitMessagingTimeout()
    }

    public func stop() {
        stopFlag?.set("«Стоп»")
    }

    public func type(_ request: TypingRequest, completion: @escaping (DeliveryResult) -> Void) {
        guard !isTyping else {
            DispatchQueue.main.async { completion(.failed("Уже идёт набор")) }
            return
        }
        guard CGPreflightPostEventAccess() else {
            DispatchQueue.main.async {
                completion(.failed("Нет разрешения на отправку нажатий («Универсальный доступ»)"))
            }
            return
        }
        guard let poster = KeyPoster(targetPID: request.verifyFocus == nil ? nil : request.clientPID) else {
            DispatchQueue.main.async { completion(.failed("Не удалось создать источник событий клавиатуры")) }
            return
        }
        let steps = request.credentialSteps ?? TypingSteps.make(request.text, request.settings)
        guard !steps.isEmpty else {
            DispatchQueue.main.async { completion(.finished) }
            return
        }

        // Исходный режим — из меню клиента. Scancode — включить Unicode на
        // время набора и вернуть. Unicode или не прочитался — не трогать.
        let switchMode = request.switchKeyboardMode && request.client.hasKeyboardModes
            && KeyboardModeReader.mode(pid: request.clientPID) == .scancode

        let flag = StopFlag()
        stopFlag = flag
        isTyping = true
        let total = steps.count
        let settings = request.settings
        let waitModifiers = request.waitForModifierRelease
        let verifyFocus = request.verifyFocus
        onProgress?(0, total)

        DispatchQueue.global(qos: .userInitiated).async {
            if waitModifiers { waitModifiersReleased() }
            // Слежение — после ожидания модификаторов: пока пользователь
            // отпускает сочетание по одной клавише, flagsChanged ещё несёт
            // модификаторы и остановил бы набор.
            DispatchQueue.main.sync {
                MainActor.assumeIsolated { self.watcher.start(flag) }
            }
            func hasFocus() -> Bool {
                guard let verifyFocus else { return true }
                return DispatchQueue.main.sync { MainActor.assumeIsolated { verifyFocus() } }
            }
            func canType() -> Bool {
                guard !flag.isSet else { return false }
                guard hasFocus() else {
                    flag.set("окно RDP потеряло фокус")
                    return false
                }
                return !flag.isSet
            }
            let switchedMode = switchMode && canType()
            if switchedMode { poster.modeShortcut(.unicode) }
            var typed = 0
            var shownPercent = 0
            typing: for step in steps {
                if !canType() { break }
                switch step {
                case .text(let text):
                    if !poster.unicode(text, holdMs: settings.holdMs, canContinue: canType) { break typing }
                case .returnKey(shift: true):
                    poster.shiftReturn(holdMs: settings.holdMs)
                case .returnKey(shift: false):
                    poster.tap(KeyCode.returnKey, holdMs: settings.holdMs)
                case .tab:
                    poster.tap(KeyCode.tab, holdMs: settings.holdMs)
                }
                typed += 1
                let percent = typed * 100 / total
                if percent != shownPercent {
                    shownPercent = percent
                    let done = typed
                    DispatchQueue.main.async {
                        MainActor.assumeIsolated { self.onProgress?(done, total) }
                    }
                }
                sleep(ms: settings.delayMs)
            }
            // Сочетание для возврата режима безопасно только в исходном окне.
            if switchedMode && hasFocus() { poster.modeShortcut(.scancode) }
            let result: DeliveryResult =
                if typed < total, let reason = flag.reason { .stopped(typed: typed, reason: reason) } else { .finished }
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    self.watcher.stop()
                    self.isTyping = false
                    if self.stopFlag === flag { self.stopFlag = nil }
                    completion(result)
                }
            }
        }
    }
}
