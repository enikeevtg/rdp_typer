// Тексты интерфейса: числа с падежами, длительность, время сообщения.

import Foundation
import TyperKit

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

    static func credentialError(_ error: Error) -> String {
        switch error {
        case CredentialValidationError.missingName: "Введите название записи."
        case CredentialValidationError.duplicateName: "Названия записей в одной сессии должны различаться."
        case CredentialValidationError.missingPassword(let name): "Введите пароль для записи «\(name)»."
        case CredentialValidationError.missingLogin(let name): "Введите логин для записи «\(name)»."
        case CredentialValidationError.controlCharacter(let name):
            "Логин и пароль записи «\(name)» должны быть однострочными и без табуляции."
        case CredentialAccess.Failure.locked: "Откройте доступ к учётным данным кнопкой с ключом."
        case CredentialAccess.Failure.editorInUse:
            "Сохраните или закройте открытое окно настройки учётных данных."
        default: "Хранилище учётных данных недоступно. Проверьте файл данных и Связку ключей macOS."
        }
    }

    static func messageTime(_ date: Date, calendar: Calendar = .current) -> String {
        date.formatted(Date.VerbatimFormatStyle(
            format: "\(hour: .twoDigits(clock: .twentyFourHour, hourCycle: .zeroBased)):\(minute: .twoDigits)",
            locale: locale,
            timeZone: calendar.timeZone,
            calendar: calendar
        ))
    }

    static func messageDate(_ date: Date, calendar: Calendar = .current) -> String {
        date.formatted(Date.FormatStyle(locale: locale, calendar: calendar, timeZone: calendar.timeZone)
            .day().month(.wide).year())
    }
}
