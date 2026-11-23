// План набора: текст → последовательность шагов. Без отправки событий,
// чтобы маршрут каждого символа можно было показать заранее и проверить
// тестами.

import Foundation

public enum TypingMethod: String, CaseIterable, Sendable {
    case unicode
    case scancode

    public var title: String { self == .unicode ? "Unicode" : "Scancode" }
}

public enum Newline: String, CaseIterable, Sendable {
    case enter
    case shiftEnter

    public var title: String { self == .enter ? "Enter" : "⇧Enter" }
}

public enum LayoutSwitch: String, CaseIterable, Sendable {
    case altShift
    case ctrlShift
    case winSpace

    public var title: String {
        switch self {
        case .altShift: "Alt+Shift"
        case .ctrlShift: "Ctrl+Shift"
        case .winSpace: "Win+Space"
        }
    }
}

public struct PlanSettings: Sendable {
    public var method: TypingMethod = .unicode
    /// Раскладка удалённой машины перед набором (только Scancode).
    public var startLayout: RemoteLayout = .en
    public var newline: Newline = .enter
    public var stripIndent = false
    public var useAltCodes = true
    public var graveCode: UInt16 = KeyCode.grave

    public init() {}
}

public enum Step: Equatable, Sendable {
    /// Клавиша (с Shift, если нужен).
    case key(Key)
    /// Символ Unicode-строкой (способ Unicode).
    case unicode(String)
    /// Нажать сочетание переключения; после него раскладка — `to`.
    case switchLayout(to: RemoteLayout)
    /// Alt + цифры на цифровой клавиатуре.
    case altCode(String)
}

/// Как набирается символ, которого нет на клавишах обеих раскладок.
public enum Route: Equatable, Sendable {
    case altCode(String)
    case replaced(String)
    case skipped
}

public struct Plan: Sendable {
    public var steps: [Step] = []
    /// Символы, набранные не своей клавишей, в порядке первого появления.
    public var unusual: [(Character, Route)] = []
    public var layoutSwitches = 0
    /// Для прогресса: `charIndex[i]` — номер символа текста, к которому
    /// относится шаг i.
    public var charIndex: [Int] = []
    public var charCount = 0
}

public func prepare(_ text: String, _ settings: PlanSettings) -> String {
    var text = text.replacingOccurrences(of: "\r\n", with: "\n")
        .replacingOccurrences(of: "\r", with: "\n")
    if settings.stripIndent {
        text = text.split(separator: "\n", omittingEmptySubsequences: false)
            .map { $0.drop(while: { $0 == " " || $0 == "\t" }) }
            .joined(separator: "\n")
    }
    return text
}

public func makePlan(_ text: String, _ settings: PlanSettings) -> Plan {
    let text = prepare(text, settings)
    var plan = Plan()
    let tables: [RemoteLayout: LayoutTable] = [
        .en: LayoutTable(.en, graveCode: settings.graveCode),
        .ru: LayoutTable(.ru, graveCode: settings.graveCode),
    ]
    var current = settings.startLayout
    var seen = Set<Character>()

    func note(_ char: Character, _ route: Route) {
        if seen.insert(char).inserted { plan.unusual.append((char, route)) }
    }

    func add(_ step: Step, _ index: Int) {
        plan.steps.append(step)
        plan.charIndex.append(index)
    }

    /// Символ клавишей: текущая раскладка, иначе другая с переключением.
    func typeKey(_ char: Character, _ index: Int) -> Bool {
        if let key = tables[current]!.key(for: char) {
            add(.key(key), index)
            return true
        }
        let other = current.other
        if let key = tables[other]!.key(for: char) {
            add(.switchLayout(to: other), index)
            plan.layoutSwitches += 1
            current = other
            add(.key(key), index)
            return true
        }
        return false
    }

    for (index, char) in text.enumerated() {
        plan.charCount = index + 1
        switch char {
        case "\n":
            add(.key(Key(code: KeyCode.returnKey, shift: settings.newline == .shiftEnter)), index)
            continue
        case "\t":
            add(.key(Key(code: KeyCode.tab)), index)
            continue
        default:
            break
        }
        if settings.method == .unicode {
            add(.unicode(String(char)), index)
            continue
        }
        if typeKey(char, index) { continue }
        if settings.useAltCodes, let code = altCodes[char] {
            add(.altCode(code), index)
            note(char, .altCode(code))
            continue
        }
        if let replacement = replacements[char],
           replacement.allSatisfy({ tables[.en]!.contains($0) || tables[.ru]!.contains($0) }) {
            for r in replacement { _ = typeKey(r, index) }
            note(char, .replaced(replacement))
            continue
        }
        note(char, .skipped)
    }
    return plan
}
