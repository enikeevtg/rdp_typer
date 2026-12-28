//! Миграция 0.1.0 → формат 2 на настоящих файлах, созданных Swift-кодом
//! (`tests/fixtures/0.1.0/`, см. README там).

#![allow(clippy::assert_is_empty)]

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use chrono::DateTime;
use common::*;
use typer_core::{ChatSettings, Date};
use typer_core::{
    ConnectionMethod, CredentialAuthenticationMode, CredentialSession, DeliveryResult, HotKey, HotKeyBindings,
    MessageSource, Modifier, Newline, Platform, WINDOWS_APP_CLIENT_ID,
};
use typer_store::migration::BACKUP_DIR_NAME;
use typer_store::{ChatStore, CredentialStore, MigrationOutcome, SettingsStore, migrate};

use Modifier::{Alt, Ctrl, Shift, Super};

const OTHER: &str = "com.example.rdp-other";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/0.1.0")
}

/// Копия фикстур во временной папке: как будто это папка данных 0.1.0.
fn data_dir() -> tempfile::TempDir {
    let dir = tempfile::TempDir::new().unwrap();
    for name in ["chats.json", "settings.json", "credentials.json"] {
        fs::copy(fixtures().join(name), dir.path().join(name)).unwrap();
    }
    dir
}

fn key() -> [u8; 32] {
    let hex = fs::read_to_string(fixtures().join("key.hex")).unwrap();
    let bytes: Vec<u8> = (0..64)
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    bytes.try_into().unwrap()
}

/// Секунды и миллисекунды от точки отсчёта генератора.
fn ts(seconds: i64, millis: u32) -> Date {
    DateTime::from_timestamp(1_700_000_000 + seconds, millis * 1_000_000).unwrap()
}

fn read(dir: &Path, name: &str) -> Vec<u8> {
    fs::read(dir.join(name)).unwrap()
}

fn migrated() -> tempfile::TempDir {
    let dir = data_dir();
    match migrate(dir.path()).unwrap() {
        MigrationOutcome::Migrated(report) => {
            assert_eq!(report.migrated_files, ["chats.json", "settings.json"]);
            assert!(report.warnings.is_empty(), "{:?}", report.warnings);
            assert_eq!(report.backup_dir, dir.path().join(BACKUP_DIR_NAME));
        }
        MigrationOutcome::NotNeeded => panic!("файлы 0.1.0 не опознаны"),
    }
    dir
}

#[test]
fn backup_holds_exact_copies_and_credentials_are_untouched() {
    let dir = data_dir();
    migrate(dir.path()).unwrap();
    let backup = dir.path().join(BACKUP_DIR_NAME);
    for name in ["chats.json", "settings.json", "credentials.json"] {
        assert_eq!(read(&backup, name), fs::read(fixtures().join(name)).unwrap(), "{name}");
    }
    assert_eq!(
        read(dir.path(), "credentials.json"),
        fs::read(fixtures().join("credentials.json")).unwrap()
    );
    assert_ne!(read(dir.path(), "chats.json"), read(&backup, "chats.json"));
}

#[test]
fn chats_are_converted_with_everything_preserved() {
    let dir = migrated();
    let text = fs::read_to_string(dir.path().join("chats.json")).unwrap();
    assert!(text.contains("\"schemaVersion\": 2") && text.contains("\"clientId\"") && !text.contains("clientBundleID"));
    // Идентификаторы остаются заглавными, как их писал Swift.
    assert!(text.contains("\"id\": \"6E927AFB-B0C8-4F98-8BC3-08A951584852\""));

    let store = ChatStore::open(Some(dir.path().join("chats.json")));
    assert_eq!(store.storage_issue(), None);
    assert_eq!(store.chats().len(), 4);
    let chat = |title: &str| store.chats().iter().find(|c| c.title == title).unwrap().clone();

    let s1 = chat("Сервер 1");
    assert_eq!(s1.client_id, WINDOWS_APP_CLIENT_ID);
    assert!(s1.pinned && !s1.retains_empty_history);
    assert_eq!(
        s1.settings,
        ChatSettings {
            newline: Newline::ShiftEnter,
            strip_indent: false,
            delay_ms: 7,
            hold_ms: 3
        }
    );
    assert_eq!(s1.last_sent_at, Some(ts(70, 0)));
    assert_eq!(s1.last_seen_at, ts(200, 0));
    assert_eq!(s1.messages.len(), 5);
    let [hello, stopped, secret, failed, credential] = &s1.messages[..] else {
        panic!()
    };

    assert_eq!(hello.text.as_deref(), Some("привет 👨‍👩‍👧\nвторая строка"));
    assert_eq!(hello.date, ts(10, 500));
    assert_eq!(hello.pinned_at, Some(ts(80, 500)));
    assert_eq!(hello.send_count(), 2);
    assert_eq!(hello.result, DeliveryResult::Finished);
    assert_eq!(hello.source, MessageSource::Field);

    assert_eq!(
        stopped.result,
        DeliveryResult::Stopped {
            typed: 4,
            reason: "Нажата клавиша".into()
        }
    );
    assert_eq!(
        stopped.stopped_settings,
        Some(ChatSettings {
            newline: Newline::ShiftEnter,
            strip_indent: true,
            delay_ms: 4,
            hold_ms: 1
        })
    );
    assert_eq!(stopped.source, MessageSource::Clipboard);
    // Остаток по настройкам прерванного набора: «  длинный…» без отступов, минус 4 символа («длин»).
    assert_eq!(
        stopped.remaining_text(&ChatSettings::default()).as_deref(),
        Some("ный текст\nс отступами")
    );

    assert!(secret.is_secret());
    assert_eq!(secret.date, ts(30, 250));
    assert_eq!(failed.result, DeliveryResult::Failed("Окно потеряло фокус".into()));
    assert_eq!(failed.send_count(), 0);
    assert_eq!(credential.source, MessageSource::Credential);
    assert!(credential.is_secret() && !credential.can_reuse_text());

    let s2 = chat("Сервер 2");
    assert_eq!(
        s2.connection_file_path.as_deref(),
        Some("/Users/example/Documents/Сервер 2.rdp")
    );
    assert_eq!(s2.connection_method, Some(ConnectionMethod::File));
    assert_eq!(s2.messages.len(), 1);

    let debug = chat("Отладка");
    assert_eq!(debug.connection_method, Some(ConnectionMethod::SavedDevice));
    assert_eq!(debug.connection_device_name.as_deref(), Some("Debug PC"));
    assert!(debug.has_connection_binding());

    let foreign = chat("Чужой");
    assert_eq!(foreign.client_id, OTHER);
    assert!(foreign.retains_empty_history && foreign.messages.is_empty() && foreign.last_sent_at.is_none());
}

#[test]
fn settings_are_converted_including_hotkeys_and_clients() {
    let dir = migrated();
    let text = fs::read_to_string(dir.path().join("settings.json")).unwrap();
    assert!(text.contains("\"schemaVersion\": 2") && !text.contains("bundleID") && !text.contains("keyCode"));

    let store = SettingsStore::open(Some(dir.path().join("settings.json")));
    assert_eq!(store.storage_issue(), None);
    let s = store.settings();
    assert_eq!(
        (s.history_limit, s.confirm_threshold, s.inactive_chat_days),
        (5, 500, 14)
    );
    assert!(!s.switch_keyboard_mode && !s.launch_at_login);
    assert_eq!(
        s.default_chat_settings,
        ChatSettings {
            newline: Newline::ShiftEnter,
            strip_indent: true,
            delay_ms: 3,
            hold_ms: 2
        }
    );
    // F5 (0x60) с ⌃⌥⌘ и Return (0x24) с ⌃⌥⇧⌘.
    assert_eq!(s.hot_keys.type_clipboard, HotKey::new("F5", &[Ctrl, Alt, Super]));
    assert_eq!(
        s.hot_keys.type_clipboard_secret,
        HotKey::new("Enter", &[Ctrl, Alt, Shift, Super])
    );
    assert_eq!(s.clients.len(), 2);
    assert_eq!(s.clients[0].client_id, WINDOWS_APP_CLIENT_ID);
    assert!(s.clients[0].has_keyboard_modes);
    assert_eq!(s.clients[0].service_window_titles, ["Connection Center", "Settings"]);
    assert_eq!(s.clients[1].client_id, OTHER);
    assert_eq!(s.clients[1].name, "Другой клиент");
    assert_eq!(s.clients[1].service_window_titles, ["Меню", "Hub"]);
    assert!(!s.clients[1].has_keyboard_modes);
    let auth = s.credential_authentication;
    assert!(!auth.after_opening && auth.after_system_unlock && auth.after_inactivity);
    assert_eq!(auth.mode, CredentialAuthenticationMode::Always);
}

#[test]
fn credentials_from_swift_decrypt_after_migration() {
    let dir = migrated();
    let mut store = CredentialStore::open(dir.path().join("credentials.json"), |create: bool| {
        assert!(!create);
        Ok(key())
    });
    let s1 = CredentialSession::new(WINDOWS_APP_CLIENT_ID, "Сервер 1");
    let foreign = CredentialSession::new(OTHER, "Чужой");
    assert_eq!(
        store.sessions(),
        std::collections::HashSet::from([s1.clone(), foreign.clone()])
    );
    assert_eq!((store.count(&s1), store.count(&foreign)), (2, 1));

    let records = store.records(&s1).unwrap();
    assert_eq!(records[0].id.to_string(), "11111111-2222-3333-4444-555555555551");
    assert_eq!(records[0].name, "Администратор");
    assert_eq!(
        (records[0].login.as_str(), records[0].password.as_str()),
        ("admin", "p@ss word-1")
    );
    assert!(records[0].types_login && records[0].records_history);
    assert_eq!(records[0].after_login, typer_core::CredentialTransition::Enter);
    assert_eq!(records[0].after_password, typer_core::CredentialTransition::None);
    assert_eq!(records[1].name, "Только пароль");
    assert!(!records[1].types_login);
    assert_eq!(records[1].password, "пароль—ё");

    let other = store.records(&foreign).unwrap();
    assert_eq!(
        (other[0].login.as_str(), other[0].password.as_str()),
        ("user", "secret-2")
    );

    // Запись Rust-кодом в тот же файл остаётся читаемой Rust-кодом с тем же ключом.
    store.replace(&other, &foreign).unwrap();
    let mut again = CredentialStore::open(dir.path().join("credentials.json"), |_create: bool| Ok(key()));
    assert_eq!(again.records(&foreign).unwrap(), other);
    assert_eq!(again.records(&s1).unwrap(), records);
}

#[test]
fn second_run_does_nothing() {
    let dir = migrated();
    let (chats, settings) = (read(dir.path(), "chats.json"), read(dir.path(), "settings.json"));
    assert!(matches!(migrate(dir.path()).unwrap(), MigrationOutcome::NotNeeded));
    assert_eq!(read(dir.path(), "chats.json"), chats);
    assert_eq!(read(dir.path(), "settings.json"), settings);
}

#[test]
fn empty_or_fresh_directory_needs_no_migration() {
    let dir = tempfile::TempDir::new().unwrap();
    assert!(matches!(migrate(dir.path()).unwrap(), MigrationOutcome::NotNeeded));
    assert!(!dir.path().join(BACKUP_DIR_NAME).exists());
    // Только credentials.json: он не меняется, копия не нужна.
    fs::copy(fixtures().join("credentials.json"), dir.path().join("credentials.json")).unwrap();
    assert!(matches!(migrate(dir.path()).unwrap(), MigrationOutcome::NotNeeded));
    assert!(!dir.path().join(BACKUP_DIR_NAME).exists());
}

#[test]
fn existing_backup_is_never_overwritten() {
    let dir = data_dir();
    let backup = dir.path().join(BACKUP_DIR_NAME);
    fs::create_dir(&backup).unwrap();
    fs::write(backup.join("chats.json"), "ранняя копия").unwrap();
    migrate(dir.path()).unwrap();
    assert_eq!(fs::read_to_string(backup.join("chats.json")).unwrap(), "ранняя копия");
    // Недостающие файлы дописаны.
    assert_eq!(
        read(&backup, "settings.json"),
        fs::read(fixtures().join("settings.json")).unwrap()
    );
    assert!(backup.join("credentials.json").exists());
}

#[test]
fn partial_state_migrates_the_remaining_file() {
    // Чаты уже в формате 2, настройки ещё нет (прерванный прошлый запуск).
    let dir = data_dir();
    migrate(dir.path()).unwrap();
    fs::copy(fixtures().join("settings.json"), dir.path().join("settings.json")).unwrap();
    let chats = read(dir.path(), "chats.json");
    let MigrationOutcome::Migrated(report) = migrate(dir.path()).unwrap() else {
        panic!()
    };
    assert_eq!(report.migrated_files, ["settings.json"]);
    assert_eq!(read(dir.path(), "chats.json"), chats);
}

#[test]
fn failure_leaves_files_intact_and_reports_backup_path() {
    let dir = data_dir();
    // В сочетании нет keyCode: настройки не преобразуются.
    let broken = r#"{"hotKeys": {"typeClipboard": {"modifiers": 256}}}"#;
    fs::write(dir.path().join("settings.json"), broken).unwrap();
    let chats = read(dir.path(), "chats.json");
    let error = migrate(dir.path()).unwrap_err();
    assert_eq!(error.backup_dir, dir.path().join(BACKUP_DIR_NAME));
    assert!(error.to_string().contains(BACKUP_DIR_NAME));
    // Ничего не записано, даже чаты, которые преобразуются без ошибок.
    assert_eq!(read(dir.path(), "chats.json"), chats);
    assert_eq!(fs::read_to_string(dir.path().join("settings.json")).unwrap(), broken);
    assert_eq!(
        fs::read_to_string(error.backup_dir.join("settings.json")).unwrap(),
        broken
    );
    assert_eq!(read(&error.backup_dir, "chats.json"), chats);
    // Хранилища не трогают файлы 0.1.0 и не пишут поверх них.
    let mut store = ChatStore::open(Some(dir.path().join("chats.json")));
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    assert_eq!(read(dir.path(), "chats.json"), chats);
}

#[test]
fn undecodable_chat_fails_the_whole_migration() {
    let dir = data_dir();
    fs::write(
        dir.path().join("chats.json"),
        r#"[{"clientBundleID":"a","messages":[{"id":"не uuid"}]}]"#,
    )
    .unwrap();
    let settings = read(dir.path(), "settings.json");
    assert!(migrate(dir.path()).is_err());
    assert_eq!(read(dir.path(), "settings.json"), settings);
}

#[test]
fn hotkey_modifiers_and_unknown_keys() {
    let dir = tempfile::TempDir::new().unwrap();
    // ⌘ + ⌥ + ⌃ + ⇧ и посторонний бит CapsLock (0x400); 0x7F — неизвестная клавиша.
    let settings = r#"{"hotKeys": {
        "typeClipboard": {"keyCode": 0, "modifiers": 7936},
        "typeClipboardSecret": {"keyCode": 127, "modifiers": 256}}}"#;
    fs::write(dir.path().join("settings.json"), settings).unwrap();
    let MigrationOutcome::Migrated(report) = migrate(dir.path()).unwrap() else {
        panic!()
    };
    assert_eq!(report.warnings.len(), 1);
    let loaded = SettingsStore::open(Some(dir.path().join("settings.json")));
    assert_eq!(
        loaded.settings().hot_keys.type_clipboard,
        HotKey::new("A", &[Ctrl, Alt, Shift, Super])
    );
    assert_eq!(
        loaded.settings().hot_keys.type_clipboard_secret,
        HotKeyBindings::defaults_for(Platform::current()).type_clipboard_secret
    );
}

#[test]
fn key_table_has_unique_names() {
    let mut names = std::collections::HashSet::new();
    for code in 0..=0x7F {
        if let Some(name) = typer_store::keycodes::key_name(code) {
            assert!(names.insert(name), "повтор {name}");
        }
    }
    for (code, name) in [
        (0x09, "V"),
        (0x24, "Enter"),
        (0x7A, "F1"),
        (0x5A, "F20"),
        (0x31, "Space"),
        (0x7B, "Left"),
        (0x1D, "0"),
    ] {
        assert_eq!(typer_store::keycodes::key_name(code), Some(name));
    }
    assert!(names.len() > 100);
    for n in 1..=20 {
        assert!(names.contains(format!("F{n}").as_str()), "F{n}");
    }
}
