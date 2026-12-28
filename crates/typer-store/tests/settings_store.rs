//! Порт `SettingsStoreTests.swift` (файл и пути). Тесты разбора без файла —
//! в `typer-core/tests/persistence_models.rs`.

#![allow(clippy::assert_is_empty)]

mod common;

use std::fs;
use std::path::Path;

use common::*;
use typer_core::{ChatSettings, GlobalSettings, HotKey, Modifier, Newline, Platform, RdpClient};
use typer_store::SettingsStore;
use typer_store::documents::encode_settings;
use typer_store::json_file::write_json;
use typer_store::paths::{app_directory_in, chats_file, credentials_file, settings_file};

#[test]
fn defaults_when_no_file() {
    let (_dir, path) = temp_file("settings.json");
    assert_eq!(SettingsStore::open(Some(path)).settings(), &GlobalSettings::default());
    assert_eq!(SettingsStore::open(None).settings(), &GlobalSettings::default());
}

#[test]
fn update_is_saved_and_loaded() {
    let (_dir, path) = temp_file("settings.json");
    let mut store = SettingsStore::open(Some(path.clone()));
    let mut changed = GlobalSettings {
        history_limit: 25,
        inactive_chat_days: 7,
        launch_at_login: false,
        ..GlobalSettings::default()
    };
    changed.credential_authentication.after_opening = false;
    changed.credential_authentication.after_inactivity = true;
    changed.credential_authentication.mode = typer_core::CredentialAuthenticationMode::Always;
    changed.default_chat_settings = ChatSettings {
        newline: Newline::ShiftEnter,
        strip_indent: true,
        delay_ms: 10,
        hold_ms: 5,
    };
    changed.hot_keys.type_clipboard = HotKey::new("A", &[Modifier::Super]);
    changed.clients.push(RdpClient {
        client_id: "x.y".into(),
        name: "Икс".into(),
        service_window_titles: vec!["Меню".into()],
        has_keyboard_modes: false,
    });
    assert!(store.update(changed.clone()));
    assert_eq!(store.settings(), &changed);
    assert_eq!(SettingsStore::open(Some(path)).settings(), &changed);
}

#[test]
fn failed_write_keeps_previous_settings_and_can_be_retried() {
    let (_dir, path) = temp_file("settings.json");
    let mut store = SettingsStore::open(Some(path.clone()));
    fs::create_dir(&path).unwrap();
    let mut changed = store.settings().clone();
    changed.history_limit += 1;
    assert!(!store.update(changed.clone()));
    assert_eq!(store.settings(), &GlobalSettings::default());
    assert!(store.storage_issue().unwrap().contains("settings.json"));

    fs::remove_dir(&path).unwrap();
    assert!(store.update(changed.clone()));
    assert_eq!(store.storage_issue(), None);
    assert_eq!(SettingsStore::open(Some(path)).settings(), &changed);
}

#[test]
fn unreadable_settings_are_protected_from_overwrite() {
    let (_dir, path) = temp_file("settings.json");
    fs::create_dir(&path).unwrap();
    let mut store = SettingsStore::open(Some(path.clone()));
    assert!(store.storage_issue().unwrap().contains("Не удалось прочитать"));

    fs::remove_dir(&path).unwrap();
    let mut restored = GlobalSettings::default();
    restored.history_limit += 1;
    write_json(&path, &encode_settings(&restored)).unwrap();
    assert!(!store.update(GlobalSettings::default()));
    assert_eq!(SettingsStore::open(Some(path)).settings(), &restored);
}

#[test]
fn broken_file_gives_defaults_and_is_moved_aside() {
    let (dir, path) = temp_file("settings.json");
    fs::write(&path, "}{").unwrap();
    let mut store = SettingsStore::open(Some(path.clone()));
    assert_eq!(store.settings(), &GlobalSettings::default());
    assert!(dir.path().join("settings.json.broken").exists());
    store.update(GlobalSettings::default());
    assert_eq!(SettingsStore::open(Some(path)).settings(), &GlobalSettings::default());
}

#[test]
fn recovery_preserves_earlier_broken_backup() {
    let (dir, path) = temp_file("settings.json");
    let first_backup = dir.path().join("settings.json.broken");
    fs::write(&first_backup, "first").unwrap();
    fs::write(&path, "second").unwrap();

    let store = SettingsStore::open(Some(path));
    assert_eq!(fs::read(&first_backup).unwrap(), b"first");
    let second_backup = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| *p != first_backup)
        .unwrap();
    let name = second_backup.file_name().unwrap().to_string_lossy().into_owned();
    assert!(Path::new(&name).extension().is_some_and(|e| e == "broken"));
    assert_eq!(fs::read(&second_backup).unwrap(), b"second");
    assert!(store.storage_issue().unwrap().contains(&name));
}

#[test]
fn saved_file_has_schema_version_and_sorted_keys() {
    let (_dir, path) = temp_file("settings.json");
    let mut store = SettingsStore::open(Some(path.clone()));
    store.update(GlobalSettings::default());
    let text = fs::read_to_string(path).unwrap();
    assert!(text.contains("\"schemaVersion\": 2"));
    let confirm = text.find("\"confirmThreshold\"").unwrap();
    let launch = text.find("\"launchAtLogin\"").unwrap();
    let schema = text.find("\"schemaVersion\"").unwrap();
    assert!(confirm < launch && launch < schema);
}

#[test]
fn storage_paths() {
    let dir = Path::new("/tmp/x");
    assert_eq!(chats_file(dir).file_name().unwrap(), "chats.json");
    assert_eq!(settings_file(dir).file_name().unwrap(), "settings.json");
    assert_eq!(credentials_file(dir).file_name().unwrap(), "credentials.json");
    let base = Path::new("/base");
    assert_eq!(app_directory_in(base, Platform::MacOs), base.join("RDP Typer"));
    assert_eq!(app_directory_in(base, Platform::Windows), base.join("RDP Typer"));
    assert_eq!(app_directory_in(base, Platform::Linux), base.join("rdp-typer"));
    let default = typer_store::paths::default_directory();
    let expected = if cfg!(target_os = "macos") {
        "Application Support/RDP Typer"
    } else if cfg!(target_os = "windows") {
        "RDP Typer"
    } else {
        "rdp-typer"
    };
    assert!(default.ends_with(expected), "{}", default.display());
}
