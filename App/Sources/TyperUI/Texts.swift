// Тексты интерфейса: числа с падежами, длительность, время сообщения.

import Foundation

enum Texts {
    private static let locale = Locale(identifier: "ru_RU")

    /// Форма слова по числу: 1 символ, 2 символа, 5 символов.
    static func plural(_ n: Int, _ one: String, _ few: String, _ many: String) -> String {
        let n10 = abs(n) % 10
        let n100 = abs(n) % 100
        if n10 == 1 && n100 != 11 { return one }
        if (2...4).contains(n10) && !(12...14).contains(n100) { return few }
        return many
    }

    static func number(_ n: Int) -> String {
        n.formatted(.number.locale(locale))
    }

    /// «15 230 символов».
    static func characters(_ n: Int) -> String {
        "\(number(n)) \(plural(n, "символ", "символа", "символов"))"
    }

    /// «~40 с», «~2 мин 5 с».
    static func duration(_ seconds: Double) -> String {
        let total = max(1, Int(seconds.rounded(.up)))
        guard total >= 60 else { return "~\(total) с" }
        let minutes = total / 60
        let rest = total % 60
        return rest == 0 ? "~\(minutes) мин" : "~\(minutes) мин \(rest) с"
    }

    /// Отметка сообщения без сохранения: «••• 24 символа».
    static func secret(length: Int) -> String {
        "••• \(characters(length))"
    }

    /// Время сообщения: сегодня — только время, иначе дата и время.
    static func messageTime(_ date: Date, now: Date = Date()) -> String {
        if Calendar.current.isDate(date, inSameDayAs: now) {
            return date.formatted(Date.FormatStyle(date: .omitted, time: .shortened).locale(locale))
        }
        return date.formatted(Date.FormatStyle(date: .abbreviated, time: .shortened).locale(locale))
    }
}
