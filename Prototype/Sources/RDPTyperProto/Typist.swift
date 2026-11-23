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
}

struct RunResult: Sendable {
    var typedChars: Int
    var totalChars: Int
    var stopReason: String?
    var seconds: Double
    /// Понадобилось ли в конце вернуть исходную раскладку.
    var switchedBack: Bool
}

enum Poster {
    private static let source: CGEventSource? = {
        let source = CGEventSource(stateID: .privateState)
        source?.userData = eventMarker
        return source
    }()

    private static func post(_ event: CGEvent?) {
        guard let event else { return }
        event.setIntegerValueField(.eventSourceUserData, value: eventMarker)
        event.post(tap: .cghidEventTap)
    }

    static func key(_ code: UInt16, down: Bool, flags: CGEventFlags = []) {
        let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)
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
            Poster.key(KeyCode.shift, down: true, flags: .maskShift)
            Poster.tap(key.code, flags: .maskShift, holdMs: holdMs)
            Poster.key(KeyCode.shift, down: false)
        } else {
            Poster.tap(key.code, holdMs: holdMs)
        }
    }

    static func switchLayout(_ combo: LayoutSwitch, holdMs: Int) {
        switch combo {
        case .altShift:
            Poster.key(KeyCode.option, down: true, flags: .maskAlternate)
            Poster.key(KeyCode.shift, down: true, flags: [.maskAlternate, .maskShift])
            sleep(ms: max(holdMs, 10))
            Poster.key(KeyCode.shift, down: false, flags: .maskAlternate)
            Poster.key(KeyCode.option, down: false)
        case .ctrlShift:
            Poster.key(KeyCode.control, down: true, flags: .maskControl)
            Poster.key(KeyCode.shift, down: true, flags: [.maskControl, .maskShift])
            sleep(ms: max(holdMs, 10))
            Poster.key(KeyCode.shift, down: false, flags: .maskControl)
            Poster.key(KeyCode.control, down: false)
        case .winSpace:
            Poster.key(KeyCode.command, down: true, flags: .maskCommand)
            Poster.tap(KeyCode.space, flags: .maskCommand, holdMs: max(holdMs, 10))
            Poster.key(KeyCode.command, down: false)
        }
    }

    /// Alt + 0nnn на цифровой клавиатуре.
    static func altCode(_ digits: String, holdMs: Int) {
        let flags: CGEventFlags = [.maskAlternate, .maskNumericPad]
        Poster.key(KeyCode.option, down: true, flags: .maskAlternate)
        for digit in digits {
            guard let d = digit.wholeNumberValue else { continue }
            Poster.tap(KeyCode.keypad[d], flags: flags, holdMs: max(holdMs, 5))
            sleep(ms: 5)
        }
        Poster.key(KeyCode.option, down: false)
    }

    /// ⌃⌘U / ⌃⌘K — переключение режима клавиатуры Windows App. Шлём только
    /// клавишу с флагами, без нажатий самих модификаторов: если клиент не
    /// примет сочетание как команду меню, в сессию не уйдут Ctrl и Win.
    static func modeShortcut(_ code: UInt16) {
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
        for (i, step) in plan.steps.enumerated() {
            if stop.isSet { break }
            switch step {
            case .key(let key):
                press(key, holdMs: timing.holdMs)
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
