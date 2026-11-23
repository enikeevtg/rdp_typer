// Текст → шаги Unicode-набора. Перевод строки и табуляция — настоящие
// клавиши, остальное — символы целыми графемами.

import Foundation

public enum TypingStep: Hashable, Sendable {
    /// Символ (графема) Unicode-строкой.
    case text(String)
    case returnKey(shift: Bool)
    case tab
}

public enum TypingSteps {
    /// Переводы строк к "\n" и, если нужно, без начальных отступов.
    public static func prepare(_ text: String, _ settings: ChatSettings) -> String {
        var text = text.replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        if settings.stripIndent {
            text = text.split(separator: "\n", omittingEmptySubsequences: false)
                .map { $0.drop(while: { $0 == " " || $0 == "\t" }) }
                .joined(separator: "\n")
        }
        return text
    }

    public static func make(_ text: String, _ settings: ChatSettings) -> [TypingStep] {
        prepare(text, settings).map { char in
            switch char {
            case "\n": .returnKey(shift: settings.newline == .shiftEnter)
            case "\t": .tab
            default: .text(String(char))
            }
        }
    }

    /// Оценка времени набора: прогон прототипа — 173 символа за 0,2 с при
    /// паузе 0 и удержании 1 мс, ~0,2 мс сверх пауз на символ.
    public static func estimatedSeconds(characters: Int, settings: ChatSettings) -> Double {
        Double(characters) * (Double(settings.delayMs + settings.holdMs) + 0.2) / 1000
    }
}
