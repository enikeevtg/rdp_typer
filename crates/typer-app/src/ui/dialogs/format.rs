//! Форматирование для диалогов: длительность («~40 с», «~2 мин 5 с») и время
//! сообщения в часовом поясе пользователя.

use typer_core::Date;

use crate::i18n::{I18n, format_number};

/// Секунды набора округляются вверх, но не меньше одной.
fn total_seconds(seconds: f64) -> u64 {
    if !seconds.is_finite() || seconds <= 1.0 {
        return 1;
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // значение положительное и конечное
    let total = seconds.ceil() as u64;
    total
}

/// «~40 с», «~2 мин», «~2 мин 5 с» (в английском — «~40 s», «~2 min 5 s»).
pub fn duration(i18n: &I18n, seconds: f64) -> String {
    let total = total_seconds(seconds);
    if total < 60 {
        return i18n.tr_with("dialogs-duration-seconds", [("seconds", total.into())]);
    }
    let (minutes, rest) = (total / 60, total % 60);
    if rest == 0 {
        i18n.tr_with("dialogs-duration-minutes", [("minutes", minutes.into())])
    } else {
        i18n.tr_with(
            "dialogs-duration-minutes-seconds",
            [("minutes", minutes.into()), ("seconds", rest.into())],
        )
    }
}

/// Число с разделителями тысяч по языку.
pub fn number(i18n: &I18n, value: usize) -> String {
    format_number(i18n.lang(), value as u64)
}

/// Смещение местного времени от UTC в секундах на момент `timestamp`.
#[cfg(unix)]
fn local_offset(timestamp: i64) -> i64 {
    use std::ffi::{c_char, c_int, c_long};

    #[repr(C)]
    #[allow(clippy::struct_field_names)] // имена полей C-структуры
    struct Tm {
        tm_sec: c_int,
        tm_min: c_int,
        tm_hour: c_int,
        tm_mday: c_int,
        tm_mon: c_int,
        tm_year: c_int,
        tm_wday: c_int,
        tm_yday: c_int,
        tm_isdst: c_int,
        tm_gmtoff: c_long,
        tm_zone: *const c_char,
    }
    unsafe extern "C" {
        fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm;
    }
    let mut tm = Tm {
        tm_sec: 0,
        tm_min: 0,
        tm_hour: 0,
        tm_mday: 0,
        tm_mon: 0,
        tm_year: 0,
        tm_wday: 0,
        tm_yday: 0,
        tm_isdst: 0,
        tm_gmtoff: 0,
        tm_zone: std::ptr::null(),
    };
    // SAFETY: `localtime_r` потокобезопасна и пишет только в `tm`; указатели живут весь вызов.
    let done = unsafe { localtime_r(&raw const timestamp, &raw mut tm) };
    #[allow(clippy::useless_conversion)] // `c_long` — 32 бита на части платформ
    let offset = i64::from(tm.tm_gmtoff);
    if done.is_null() { 0 } else { offset }
}

#[cfg(not(unix))]
fn local_offset(_timestamp: i64) -> i64 {
    0
}

/// Год, месяц (1..=12), день по числу дней от 1970-01-01.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // день и месяц малы
    let (day, month) = (
        (doy - (153 * mp + 2) / 5 + 1) as u32,
        if mp < 10 { mp + 3 } else { mp - 9 } as u32,
    );
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// Местная дата и время: (год, месяц, день, часы, минуты).
fn parts(date: &Date, offset: i64) -> (i64, u32, u32, i64, i64) {
    let local = date.timestamp() + offset;
    let (year, month, day) = civil_from_days(local.div_euclid(86_400));
    let seconds = local.rem_euclid(86_400);
    (year, month, day, seconds / 3600, seconds % 3600 / 60)
}

fn format_parts(i18n: &I18n, (year, month, day, hour, minute): (i64, u32, u32, i64, i64)) -> String {
    let month_name = i18n.tr(&format!("dialogs-month-{month}"));
    i18n.tr_with(
        "dialogs-date-time",
        [
            ("day", day.to_string().into()),
            ("month", month_name.into()),
            ("year", year.to_string().into()),
            ("time", format!("{hour:02}:{minute:02}").into()),
        ],
    )
}

/// «29 декабря 2026, 14:05» в часовом поясе пользователя.
pub fn message_time(i18n: &I18n, date: &Date) -> String {
    let offset = local_offset(date.timestamp());
    format_parts(i18n, parts(date, offset))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;

    #[test]
    fn duration_matches_swift_texts() {
        let ru = I18n::new(Lang::Ru);
        assert_eq!(duration(&ru, 0.2), "~1 с");
        assert_eq!(duration(&ru, 0.0), "~1 с");
        assert_eq!(duration(&ru, 40.0), "~40 с");
        assert_eq!(duration(&ru, 40.1), "~41 с");
        assert_eq!(duration(&ru, 59.0), "~59 с");
        assert_eq!(duration(&ru, 60.0), "~1 мин");
        assert_eq!(duration(&ru, 125.0), "~2 мин 5 с");
        assert_eq!(duration(&ru, 120.0), "~2 мин");
    }

    #[test]
    fn duration_in_english() {
        let en = I18n::new(Lang::En);
        assert_eq!(duration(&en, 40.0), "~40 s");
        assert_eq!(duration(&en, 125.0), "~2 min 5 s");
        assert_eq!(duration(&en, 180.0), "~3 min");
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_816), (2026, 12, 29));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn message_time_text() {
        let date = typer_core::time::parse_date("2026-12-29T11:05:00Z").unwrap();
        let ru = I18n::new(Lang::Ru);
        let en = I18n::new(Lang::En);
        // Смещение 3 часа: 14:05 по Москве.
        assert_eq!(format_parts(&ru, parts(&date, 3 * 3600)), "29 декабря 2026, 14:05");
        assert_eq!(format_parts(&en, parts(&date, 3 * 3600)), "December 29, 2026, 14:05");
        // Переход через полночь.
        assert_eq!(format_parts(&ru, parts(&date, 14 * 3600)), "30 декабря 2026, 01:05");
    }
}
