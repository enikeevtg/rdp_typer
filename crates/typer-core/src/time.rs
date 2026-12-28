//! Даты и UUID в JSON так же, как их пишет и читает Swift-код 0.1.0.
//!
//! Даты — ISO 8601 в UTC с долями секунды до миллисекунд
//! (`2026-12-28T16:20:00.123Z`), читаются и без долей. UUID пишутся
//! заглавными буквами, читаются в любом регистре.

use chrono::{DateTime, SecondsFormat, Utc};

pub type Date = DateTime<Utc>;

/// Самая ранняя дата (аналог `Date.distantPast`).
pub const DISTANT_PAST: Date = DateTime::<Utc>::MIN_UTC;

/// Текущее время. Только для умолчаний при чтении файлов, как `Date()` в Swift.
pub fn now() -> Date {
    Utc::now()
}

pub fn format_date(date: &Date) -> String {
    date.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// С долями секунды и без них.
pub fn parse_date(text: &str) -> Result<Date, chrono::ParseError> {
    DateTime::parse_from_rfc3339(text).map(|d| d.with_timezone(&Utc))
}

/// `#[serde(with = "typer_core::time::date")]` для `Date`.
pub mod date {
    use super::{Date, format_date, parse_date};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(date: &Date, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format_date(date))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Date, D::Error> {
        let text = String::deserialize(d)?;
        parse_date(&text).map_err(D::Error::custom)
    }
}

/// То же для `Option<Date>`; с `default` и `skip_serializing_if`.
pub mod date_option {
    use super::{Date, format_date, parse_date};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    // Сигнатура задана serde: `with` передаёт ссылку на поле.
    #[allow(clippy::ref_option)]
    pub fn serialize<S: Serializer>(date: &Option<Date>, s: S) -> Result<S::Ok, S::Error> {
        match date {
            Some(date) => s.serialize_str(&format_date(date)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Date>, D::Error> {
        Option::<String>::deserialize(d)?
            .map(|text| parse_date(&text).map_err(D::Error::custom))
            .transpose()
    }
}

/// `#[serde(with = "typer_core::time::uuid_upper")]` для `Uuid`.
pub mod uuid_upper {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use uuid::Uuid;

    pub fn serialize<S: Serializer>(id: &Uuid, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(id.hyphenated().encode_upper(&mut Uuid::encode_buffer()))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Uuid, D::Error> {
        let text = String::deserialize(d)?;
        Uuid::parse_str(&text).map_err(D::Error::custom)
    }
}
