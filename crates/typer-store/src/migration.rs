//! Миграция файлов 0.1.0 → формат 2 (docs/rust-plan.md, «Порядок миграции»).
//!
//! Нужна только на macOS: на Windows и Linux версии 0.1.0 не было, но код от
//! ОС не зависит. Вызывается один раз при запуске, до открытия хранилищ.
//!
//! 1. 0.1.0 узнаётся по отсутствию `schemaVersion`: `chats.json` — массив,
//!    `settings.json` — объект без поля.
//! 2. Перед записью все существующие файлы копируются в `backup-0.1.0/`;
//!    уже лежащая там копия не перезаписывается.
//! 3. `chats.json` и `settings.json` преобразуются; `credentials.json` не трогается.
//! 4. При ошибке файлы остаются как были, ошибка несёт путь к копии.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use typer_core::{Chat, GlobalSettings, HotKey, HotKeyAction, HotKeyBindings, Modifier};

use crate::documents::{SCHEMA_KEY, encode_chats, encode_settings};
use crate::json_file::{to_pretty_bytes, write_atomic};
use crate::keycodes::key_name;
use crate::paths::{CHATS_FILE_NAME, CREDENTIALS_FILE_NAME, SETTINGS_FILE_NAME};

pub const BACKUP_DIR_NAME: &str = "backup-0.1.0";

// Модификаторы Carbon.
const COMMAND: u64 = 0x0100;
const SHIFT: u64 = 0x0200;
const OPTION: u64 = 0x0800;
const CONTROL: u64 = 0x1000;

#[derive(Debug)]
pub enum MigrationOutcome {
    /// Файлов 0.1.0 нет (или всё уже в формате 2).
    NotNeeded,
    Migrated(MigrationReport),
}

#[derive(Debug)]
pub struct MigrationReport {
    pub backup_dir: PathBuf,
    /// Имена преобразованных файлов.
    pub migrated_files: Vec<&'static str>,
    /// Что пришлось заменить умолчанием (например, неизвестная клавиша).
    pub warnings: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum MigrationFailure {
    #[error("ошибка файла «{}»: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{file}: {reason}")]
    Invalid { file: &'static str, reason: String },
}

/// Файлы остались как были; копия 0.1.0 — в `backup_dir`.
#[derive(Debug, thiserror::Error)]
#[error("Не удалось перенести данные 0.1.0: {source}. Резервная копия: {}", backup_dir.display())]
pub struct MigrationError {
    pub backup_dir: PathBuf,
    #[source]
    pub source: MigrationFailure,
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> MigrationFailure + '_ {
    |source| MigrationFailure::Io {
        path: path.to_owned(),
        source,
    }
}

/// Исходный файл 0.1.0: имя, путь, байты и разобранное значение.
struct Legacy {
    name: &'static str,
    path: PathBuf,
    bytes: Vec<u8>,
    value: Value,
}

/// Читает файл, если он существует, разобран и в формате 0.1.0 (`is_legacy`).
fn read_legacy(
    directory: &Path,
    name: &'static str,
    is_legacy: fn(&Value) -> bool,
) -> Result<Option<Legacy>, MigrationFailure> {
    let path = directory.join(name);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(MigrationFailure::Io { path, source: error }),
    };
    // Не JSON — не 0.1.0: хранилище отложит такой файл в `.broken`.
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return Ok(None);
    };
    Ok(is_legacy(&value).then_some(Legacy {
        name,
        path,
        bytes,
        value,
    }))
}

pub fn migrate(directory: &Path) -> Result<MigrationOutcome, MigrationError> {
    let backup_dir = directory.join(BACKUP_DIR_NAME);
    run(directory, &backup_dir).map_err(|source| MigrationError { backup_dir, source })
}

fn run(directory: &Path, backup_dir: &Path) -> Result<MigrationOutcome, MigrationFailure> {
    let chats = read_legacy(directory, CHATS_FILE_NAME, Value::is_array)?;
    let settings = read_legacy(directory, SETTINGS_FILE_NAME, |v| {
        v.is_object() && v.get(SCHEMA_KEY).is_none()
    })?;
    if chats.is_none() && settings.is_none() {
        return Ok(MigrationOutcome::NotNeeded);
    }

    backup(directory, backup_dir)?;

    // Всё преобразуется в памяти до первой записи.
    let mut warnings = Vec::new();
    let mut outputs: Vec<(&Legacy, Vec<u8>)> = Vec::new();
    if let Some(legacy) = &chats {
        outputs.push((legacy, convert_chats(legacy.value.clone())?));
    }
    if let Some(legacy) = &settings {
        outputs.push((legacy, convert_settings(legacy.value.clone(), &mut warnings)?));
    }

    for (index, (legacy, bytes)) in outputs.iter().enumerate() {
        if let Err(error) = write_atomic(&legacy.path, bytes) {
            // Возвращаем уже записанные файлы в исходный вид.
            for (done, _) in &outputs[..index] {
                let _ = write_atomic(&done.path, &done.bytes);
            }
            return Err(MigrationFailure::Io {
                path: legacy.path.clone(),
                source: error,
            });
        }
    }
    Ok(MigrationOutcome::Migrated(MigrationReport {
        backup_dir: backup_dir.to_owned(),
        migrated_files: outputs.iter().map(|(legacy, _)| legacy.name).collect(),
        warnings,
    }))
}

/// Копирует существующие файлы; уже лежащую в копии не трогает.
fn backup(directory: &Path, backup_dir: &Path) -> Result<(), MigrationFailure> {
    fs::create_dir_all(backup_dir).map_err(io_error(backup_dir))?;
    for name in [CHATS_FILE_NAME, SETTINGS_FILE_NAME, CREDENTIALS_FILE_NAME] {
        let (source, target) = (directory.join(name), backup_dir.join(name));
        if !source.is_file() || target.exists() {
            continue;
        }
        fs::copy(&source, &target).map_err(io_error(&target))?;
    }
    Ok(())
}

fn invalid(file: &'static str, reason: &impl ToString) -> MigrationFailure {
    MigrationFailure::Invalid {
        file,
        reason: reason.to_string(),
    }
}

fn rename_key(object: &mut Map<String, Value>, from: &str, to: &str) {
    if let Some(value) = object.remove(from)
        && !object.contains_key(to)
    {
        object.insert(to.to_owned(), value);
    }
}

/// `clientBundleID` → `clientId`; остальное — как в 0.1.0.
fn convert_chats(mut value: Value) -> Result<Vec<u8>, MigrationFailure> {
    for chat in value.as_array_mut().into_iter().flatten() {
        if let Some(object) = chat.as_object_mut() {
            rename_key(object, "clientBundleID", "clientId");
        }
    }
    let chats: Vec<Chat> = serde_json::from_value(value).map_err(|e| invalid(CHATS_FILE_NAME, &e))?;
    Ok(to_pretty_bytes(&encode_chats(&chats)))
}

/// `bundleID` → `clientId`, сочетания Carbon → имя клавиши и модификаторы.
fn convert_settings(mut value: Value, warnings: &mut Vec<String>) -> Result<Vec<u8>, MigrationFailure> {
    let object = value
        .as_object_mut()
        .ok_or_else(|| invalid(SETTINGS_FILE_NAME, &"ожидался объект"))?;
    for client in object
        .get_mut("clients")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(client) = client.as_object_mut() {
            rename_key(client, "bundleID", "clientId");
        }
    }
    if let Some(hot_keys) = object.get_mut("hotKeys").and_then(Value::as_object_mut) {
        for (field, action) in [
            ("typeClipboard", HotKeyAction::TypeClipboard),
            ("typeClipboardSecret", HotKeyAction::TypeClipboardSecret),
        ] {
            if let Some(legacy) = hot_keys.get(field) {
                let converted = convert_hot_key(legacy, action, warnings)?;
                hot_keys.insert(
                    field.to_owned(),
                    serde_json::to_value(converted).expect("сочетание сериализуется"),
                );
            }
        }
    }
    let settings: GlobalSettings = serde_json::from_value(value).map_err(|e| invalid(SETTINGS_FILE_NAME, &e))?;
    Ok(to_pretty_bytes(&encode_settings(&settings)))
}

fn convert_hot_key(
    legacy: &Value,
    action: HotKeyAction,
    warnings: &mut Vec<String>,
) -> Result<HotKey, MigrationFailure> {
    let field = |name: &str| {
        legacy
            .get(name)
            .and_then(Value::as_u64)
            .ok_or_else(|| invalid(SETTINGS_FILE_NAME, &format!("в сочетании нет числа «{name}»")))
    };
    let (code, mask) = (field("keyCode")?, field("modifiers")?);
    let modifiers = [
        (CONTROL, Modifier::Ctrl),
        (OPTION, Modifier::Alt),
        (SHIFT, Modifier::Shift),
        (COMMAND, Modifier::Super),
    ]
    .into_iter()
    .filter(|(bit, _)| mask & bit != 0)
    .map(|(_, modifier)| modifier)
    .collect();
    if let Some(key) = u32::try_from(code).ok().and_then(key_name) {
        return Ok(HotKey {
            key: key.to_owned(),
            modifiers,
        });
    }
    warnings.push(format!(
        "Неизвестный код клавиши {code} в сочетании {action:?}: взято сочетание по умолчанию."
    ));
    Ok(HotKeyBindings::default().get(action).clone())
}
