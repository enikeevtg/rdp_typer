//! Документы формата 2: `chats.json` и `settings.json`.
//!
//! `chats.json` — `{"schemaVersion": 2, "chats": [...]}`. `settings.json` —
//! поля `GlobalSettings` и `schemaVersion: 2` рядом. Файл без `schemaVersion`
//! — формат 0.1.0, его читает только миграция (`migration`).

use serde_json::{Map, Value};
use typer_core::{Chat, GlobalSettings};

use crate::json_file::ParseFailure;

pub const SCHEMA_VERSION: u64 = 2;
pub const SCHEMA_KEY: &str = "schemaVersion";

pub fn encode_chats(chats: &[Chat]) -> Value {
    let mut object = Map::new();
    object.insert(SCHEMA_KEY.into(), SCHEMA_VERSION.into());
    object.insert("chats".into(), serde_json::to_value(chats).expect("чаты сериализуются"));
    Value::Object(object)
}

pub fn encode_settings(settings: &GlobalSettings) -> Value {
    let mut value = serde_json::to_value(settings).expect("настройки сериализуются");
    if let Value::Object(object) = &mut value {
        object.insert(SCHEMA_KEY.into(), SCHEMA_VERSION.into());
    }
    value
}

pub fn decode_chats(bytes: &[u8]) -> Result<Vec<Chat>, ParseFailure> {
    let mut value = parse_versioned(bytes)?;
    let chats = value
        .get_mut("chats")
        .map(Value::take)
        .ok_or_else(|| ParseFailure::Broken("нет поля chats".into()))?;
    serde_json::from_value(chats).map_err(|e| ParseFailure::Broken(e.to_string()))
}

pub fn decode_settings(bytes: &[u8]) -> Result<GlobalSettings, ParseFailure> {
    serde_json::from_value(parse_versioned(bytes)?).map_err(|e| ParseFailure::Broken(e.to_string()))
}

/// Разбирает JSON и проверяет версию: нужна ровно `SCHEMA_VERSION`.
fn parse_versioned(bytes: &[u8]) -> Result<Value, ParseFailure> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| ParseFailure::Broken(e.to_string()))?;
    match value.get(SCHEMA_KEY).map(Value::as_u64) {
        Some(Some(SCHEMA_VERSION)) => Ok(value),
        Some(Some(newer)) if newer > SCHEMA_VERSION => Err(ParseFailure::Unsupported(format!(
            "Файл записан более новой версией приложения (формат {newer})."
        ))),
        Some(_) => Err(ParseFailure::Broken("неверный schemaVersion".into())),
        None if value.is_object() || value.is_array() => Err(ParseFailure::Unsupported(
            "Файл в формате 0.1.0: данные нужно перенести миграцией.".into(),
        )),
        None => Err(ParseFailure::Broken("ожидался объект".into())),
    }
}
