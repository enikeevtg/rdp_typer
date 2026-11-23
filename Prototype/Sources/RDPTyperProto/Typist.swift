// Отправка нажатий. Работает в фоновом потоке: паузы между символами —
// обычный sleep, остановка — флаг, который проверяется перед каждым шагом.

import CoreGraphics
import Foundation
import TyperCore

/// Метка своих событий (`eventSourceUserData`): по ней остановка отличает
/// синтетические нажатия от физических.
let eventMarker: Int64 = 0x5244_5054  // "RDPT"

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

struct Timing: Sendable {
    /// Пауза между символами.
    var delayMs: Int
    /// Сколько клавиша «держится» между нажатием и отпусканием.
    var holdMs: Int
    /// Пауза после переключения раскладки и после Alt-кода: Windows нужно
    /// время, чтобы сменить язык.
    var switchPauseMs: Int
    /// Обходы потери первого символа в терминале (Scancode), для проверки.
    var warmShift = false
    var firstPauseMs = 0
    var firstHoldMs = 0
}

struct RunResult: Sendable {
    var typedChars: Int
    var totalChars: Int
    var stopReason: String?
    var seconds: Double
    /// Понадобилось ли в конце вернуть исходную раскладку.
    var switchedBack: Bool
}

/// Модификаторы с битами левой клавиши (NX_DEVICEL…KEYMASK) — так их
/// помечает физическая клавиатура.
enum Mod {
    static let shift = CGEventFlags(rawValue: CGEventFlags.maskShift.rawValue | 0x02)
    static let control = CGEventFlags(rawValue: CGEventFlags.maskControl.rawValue | 0x01)
    static let alt = CGEventFlags(rawValue: CGEventFlags.maskAlternate.rawValue | 0x20)
    static let command = CGEventFlags(rawValue: CGEventFlags.maskCommand.rawValue | 0x08)
}

/// Чьё состояние модификаторов у источника событий. `privateState` — только
/// наши события; `hidSystemState` — общее с физической клавиатурой
/// (если клиент читает модификаторы из состояния системы, а не из событий).
enum SourceState: String, CaseIterable, Sendable {
    case privateState
    case hidSystem

    var title: String { self == .privateState ? "собственное" : "HID-система" }
}

enum Poster {
    nonisolated(unsafe) static var state: SourceState = .privateState

    private static let sources: [SourceState: CGEventSource] = {
        var sources: [SourceState: CGEventSource] = [:]
        for (key, id) in [(SourceState.privateState, CGEventSourceStateID.privateState),
                          (.hidSystem, .hidSystemState)] {
            if let source = CGEventSource(stateID: id) {
                source.userData = eventMarker
                sources[key] = source
            }
        }
        return sources
    }()

    private static var source: CGEventSource? { sources[state] }

    /// Журнал первых событий набора: включается `startTrace`, читается
    /// `finishTrace`. Пишется только из потока набора.
    nonisolated(unsafe) private static var trace: [String]?
    nonisolated(unsafe) private static var traceStart = Date()
    private static let traceLimit = 10

    static func startTrace() {
        trace = []
        traceStart = Date()
    }

    static func finishTrace() -> [String] {
        defer { trace = nil }
        return trace ?? []
    }

    private static func post(_ event: CGEvent?) {
        guard let event else { return }
        event.setIntegerValueField(.eventSourceUserData, value: eventMarker)
        if var lines = trace, lines.count < traceLimit {
            let type = switch event.type {
            case .keyDown: "down"
            case .keyUp: "up"
            case .flagsChanged: "flags"
            default: "\(event.type.rawValue)"
            }
            let code = event.getIntegerValueField(.keyboardEventKeycode)
            let ms = Int(Date().timeIntervalSince(traceStart) * 1000)
            lines.append("+\(ms) мс \(type) код \(code) флаги 0x\(String(event.flags.rawValue, radix: 16))")
            trace = lines
        }
        event.post(tap: .cghidEventTap)
    }

    static func key(_ code: UInt16, down: Bool, flags: CGEventFlags = []) {
        let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)
        event?.flags = flags
        post(event)
    }

    /// Модификатор — событием flagsChanged, как от клавиатуры: Windows App в
    /// режиме Scancode следит за модификаторами по ним, флаги на обычном
    /// нажатии не учитывает. `flags` — состояние после события.
    static func modifier(_ code: UInt16, down: Bool, flags: CGEventFlags) {
        let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)
        event?.type = .flagsChanged
        event?.flags = flags
        post(event)
    }

    static func tap(_ code: UInt16, flags: CGEventFlags = [], holdMs: Int) {
        key(code, down: true, flags: flags)
        sleep(ms: holdMs)
        key(code, down: false, flags: flags)
    }

    /// Unicode-строка в событии с кодом клавиши 0; не больше 20 единиц UTF-16
    /// за событие — длинную графему режем.
    static func unicode(_ text: String, holdMs: Int) {
        let utf16 = Array(text.utf16)
        for start in stride(from: 0, to: utf16.count, by: 20) {
            let chunk = Array(utf16[start..<min(start + 20, utf16.count)])
            for down in [true, false] {
                let event = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: down)
                event?.flags = []
                event?.keyboardSetUnicodeString(stringLength: chunk.count, unicodeString: chunk)
                post(event)
                if down { sleep(ms: holdMs) }
            }
        }
    }
}

func sleep(ms: Int) {
    if ms > 0 { usleep(UInt32(ms) * 1000) }
}

enum Typist {
    static func press(_ key: Key, holdMs: Int) {
        if key.shift {
            Poster.modifier(KeyCode.shift, down: true, flags: Mod.shift)
            Poster.tap(key.code, flags: Mod.shift, holdMs: holdMs)
            Poster.modifier(KeyCode.shift, down: false, flags: [])
        } else {
            Poster.tap(key.code, holdMs: holdMs)
        }
    }

    static func switchLayout(_ combo: LayoutSwitch, holdMs: Int) {
        switch combo {
        case .altShift:
            Poster.modifier(KeyCode.option, down: true, flags: Mod.alt)
            Poster.modifier(KeyCode.shift, down: true, flags: Mod.alt.union(Mod.shift))
            sleep(ms: max(holdMs, 10))
            Poster.modifier(KeyCode.shift, down: false, flags: Mod.alt)
            Poster.modifier(KeyCode.option, down: false, flags: [])
        case .ctrlShift:
            Poster.modifier(KeyCode.control, down: true, flags: Mod.control)
            Poster.modifier(KeyCode.shift, down: true, flags: Mod.control.union(Mod.shift))
            sleep(ms: max(holdMs, 10))
            Poster.modifier(KeyCode.shift, down: false, flags: Mod.control)
            Poster.modifier(KeyCode.control, down: false, flags: [])
        case .winSpace:
            Poster.modifier(KeyCode.command, down: true, flags: Mod.command)
            Poster.tap(KeyCode.space, flags: Mod.command, holdMs: max(holdMs, 10))
            Poster.modifier(KeyCode.command, down: false, flags: [])
        }
    }

    /// Alt + 0nnn на цифровой клавиатуре.
    static func altCode(_ digits: String, holdMs: Int) {
        let flags = Mod.alt.union(.maskNumericPad)
        Poster.modifier(KeyCode.option, down: true, flags: Mod.alt)
        for digit in digits {
            guard let d = digit.wholeNumberValue else { continue }
            Poster.tap(KeyCode.keypad[d], flags: flags, holdMs: max(holdMs, 5))
            sleep(ms: 5)
        }
        Poster.modifier(KeyCode.option, down: false, flags: [])
    }

    /// ⌃⌘U / ⌃⌘K — режим клавиатуры Windows App под способ набора. Шлём только
    /// клавишу с флагами, без нажатий самих модификаторов: если клиент не
    /// примет сочетание как команду меню, в сессию не уйдут Ctrl и Win.
    static func modeShortcut(_ method: TypingMethod) {
        let code = method == .unicode ? KeyCode.u : KeyCode.k
        Poster.tap(code, flags: [.maskControl, .maskCommand], holdMs: 10)
    }

    /// Ждёт, пока пользователь отпустит модификаторы сочетания.
    static func waitModifiersReleased(timeout: Double = 3) {
        let mask: CGEventFlags = [.maskCommand, .maskControl, .maskAlternate, .maskShift]
        let deadline = Date().addingTimeInterval(timeout)
        while !CGEventSource.flagsState(.combinedSessionState).intersection(mask).isEmpty,
              Date() < deadline {
            usleep(10_000)
        }
        usleep(50_000)
    }

    static func run(
        _ plan: Plan,
        settings: PlanSettings,
        combo: LayoutSwitch,
        timing: Timing,
        stop: StopFlag,
        progress: @escaping (Int) -> Void
    ) -> RunResult {
        let started = Date()
        var current = settings.startLayout
        var typed = 0
        if timing.warmShift {
            Poster.modifier(KeyCode.shift, down: true, flags: Mod.shift)
            sleep(ms: max(timing.holdMs, 5))
            Poster.modifier(KeyCode.shift, down: false, flags: [])
            sleep(ms: 5)
        }
        sleep(ms: timing.firstPauseMs)
        var firstKey = true
        for (i, step) in plan.steps.enumerated() {
            if stop.isSet { break }
            switch step {
            case .key(let key):
                let hold = firstKey && timing.firstHoldMs > 0 ? timing.firstHoldMs : timing.holdMs
                firstKey = false
                press(key, holdMs: hold)
            case .unicode(let text):
                Poster.unicode(text, holdMs: timing.holdMs)
            case .switchLayout(let to):
                switchLayout(combo, holdMs: timing.holdMs)
                current = to
                sleep(ms: timing.switchPauseMs)
                continue
            case .altCode(let digits):
                altCode(digits, holdMs: timing.holdMs)
                sleep(ms: timing.switchPauseMs)
            }
            let done = plan.charIndex[i] + 1
            if done != typed { typed = done; progress(typed) }
            sleep(ms: timing.delayMs)
        }
        // И после полного набора, и после остановки — к исходной раскладке.
        var switchedBack = false
        if current != settings.startLayout {
            sleep(ms: timing.switchPauseMs)
            switchLayout(combo, holdMs: timing.holdMs)
            sleep(ms: timing.switchPauseMs)
            switchedBack = true
        }
        return RunResult(
            typedChars: typed,
            totalChars: plan.charCount,
            stopReason: stop.reason,
            seconds: Date().timeIntervalSince(started),
            switchedBack: switchedBack
        )
    }
}
