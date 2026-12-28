//! Тексты чата: время и дата сообщения, длительность, отметка «без сохранения».
//!
//! Порт `Texts.swift`. Склонение числительных и разделитель тысяч — в `I18n`
//! (`chars_count`), названия месяцев и шаблоны — в `chat.ftl`.

use chrono::{DateTime, Datelike as _, FixedOffset, Local, Timelike as _};
use typer_core::Date;

use crate::i18n::{I18n, format_number};

/// Часовой пояс пользователя сейчас: по нему считаются время и дни сообщений.
pub fn local_offset() -> FixedOffset {
    *Local::now().offset()
}

fn local(date: &Date, offset: FixedOffset) -> DateTime<FixedOffset> {
    date.with_timezone(&offset)
}

/// «10:20», 24-часовой формат, как в Swift.
pub fn message_time(date: &Date, offset: FixedOffset) -> String {
    let local = local(date, offset);
    format!("{:02}:{:02}", local.hour(), local.minute())
}

/// «21 декабря 2026 г.» / «December 21, 2026».
pub fn message_date(i18n: &I18n, date: &Date, offset: FixedOffset) -> String {
    let local = local(date, offset);
    i18n.tr_with(
        "chat-date",
        [
            ("day", local.day().to_string().into()),
            ("month", i64::from(local.month()).into()),
            ("year", local.year().to_string().into()),
        ],
    )
}

/// Отметка сообщения без сохранения: «••• 24 символа».
pub fn secret(i18n: &I18n, length: usize) -> String {
    i18n.tr_with("chat-secret", [("chars", i18n.chars_count(length as u64).into())])
}

/// Число с разделителями тысяч по языку.
pub fn number(i18n: &I18n, value: usize) -> String {
    format_number(i18n.lang(), value as u64)
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone as _, Utc};

    use super::*;
    use crate::i18n::Lang;

    fn ru() -> I18n {
        I18n::new(Lang::Ru)
    }

    fn en() -> I18n {
        I18n::new(Lang::En)
    }

    fn midnight() -> Date {
        // 2 января 1970, 00:00 в часовом поясе +03:00.
        Utc.with_ymd_and_hms(1970, 1, 1, 21, 0, 0).unwrap()
    }

    fn msk() -> FixedOffset {
        FixedOffset::east_opt(3 * 3600).unwrap()
    }

    #[test]
    fn russian_plurals_and_secret() {
        let i18n = ru();
        assert_eq!(i18n.chars_count(1), "1 символ");
        assert_eq!(i18n.chars_count(24), "24 символа");
        assert_eq!(i18n.chars_count(11), "11 символов");
        assert_eq!(secret(&i18n, 6), "••• 6 символов");
        assert_eq!(secret(&en(), 1), "••• 1 character");
    }

    #[test]
    fn message_date_and_time_follow_the_offset() {
        let date = midnight();
        assert!(message_date(&ru(), &date, msk()).starts_with("2 января 1970"));
        assert_eq!(message_date(&ru(), &date, msk()), "2 января 1970 г.");
        assert_eq!(message_date(&en(), &date, msk()), "January 2, 1970");
        assert_eq!(message_time(&date, msk()), "00:00");
        assert_eq!(message_time(&(date + chrono::Duration::minutes(7)), msk()), "00:07");
        assert_eq!(message_time(&(date + chrono::Duration::hours(17)), msk()), "17:00");
        // В UTC то же мгновение — предыдущий день.
        assert!(message_date(&ru(), &date, FixedOffset::east_opt(0).unwrap()).starts_with("1 января 1970"));
    }

    #[test]
    fn numbers_use_language_separator() {
        assert_eq!(number(&ru(), 15230), "15\u{a0}230");
        assert_eq!(number(&en(), 15230), "15,230");
    }
}
