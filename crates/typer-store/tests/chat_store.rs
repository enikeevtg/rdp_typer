//! Порт `PersistenceTests.swift` (хранилище чатов и файл).
//! Тесты чтения с отсутствующими полями — в `typer-core/tests/persistence_models.rs`.

#![allow(clippy::assert_is_empty)]

mod common;

use std::fs;

use common::*;
use std::collections::HashSet;
use typer_core::Chat;
use typer_core::{ChatSettings, ConnectionMethod, DeliveryResult, WINDOWS_APP_CLIENT_ID};
use typer_store::ChatStore;
use typer_store::documents::encode_chats;
use typer_store::json_file::write_json;

#[test]
fn legacy_windows_app_file_uses_saved_device_by_default_and_explicit_file_remains_available() {
    let (_dir, path) = temp_file("chats.json");
    let mut old = Chat::new(WINDOWS_APP_CLIENT_ID, "Сервер", ChatSettings::default(), t(0));
    old.connection_file_path = Some("/tmp/server.rdp".into());
    write_json(&path, &encode_chats(std::slice::from_ref(&old))).unwrap();
    let mut store = ChatStore::open(Some(path.clone()));
    let chat = store.chats().first().unwrap().clone();
    assert_eq!(chat.effective_connection_method(), ConnectionMethod::SavedDevice);
    assert_eq!(chat.effective_connection_device_name(), "Сервер");
    assert_eq!(chat.connection_file_path.as_deref(), Some("/tmp/server.rdp"));
    assert!(store.update_connection_method(ConnectionMethod::File, None, old.id));
    assert_eq!(
        ChatStore::open(Some(path))
            .chats()
            .first()
            .unwrap()
            .effective_connection_method(),
        ConnectionMethod::File
    );
}

#[test]
fn saved_device_binding_retains_empty_chat_and_does_not_pass_to_new_chat() {
    let (_dir, path) = temp_file("chats.json");
    let mut store = ChatStore::open(Some(path.clone()));
    let client = WINDOWS_APP_CLIENT_ID;
    store.sync_simple(&[session_in("A", 1, client)], &defaults(), t(0));
    let id = store.rows().first().unwrap().id();
    assert!(store.update_connection_method(ConnectionMethod::SavedDevice, Some("Custom PC".into()), id));
    let mut reloaded = ChatStore::open(Some(path));
    reloaded.sync_simple(&[session_in("B", 2, client)], &defaults(), t(day(31)));
    let rows = reloaded.rows();
    let saved = rows.iter().find(|r| r.id() == id).unwrap();
    assert_eq!(saved.chat.effective_connection_device_name(), "Custom PC");
    assert!(!saved.is_active());
    assert_eq!(saved.chat.connection_file_path, None);
    assert_eq!(
        rows.iter()
            .find(|r| r.chat.title == "B")
            .unwrap()
            .chat
            .connection_device_name,
        None
    );
}

#[test]
fn connection_file_retains_closed_chat_and_is_not_inherited() {
    let (_dir, path) = temp_file("chats.json");
    let mut store = ChatStore::open(Some(path.clone()));
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    let id = store.rows().first().unwrap().id();
    assert!(store.update_connection_file(Some("/tmp/Сервер.rdp".into()), id));
    store.append(message(Some("текст"), t(0)), id, 3, t(0));
    let mut restored = ChatStore::open(Some(path));
    restored.sync_simple(&[session("B", 2)], &defaults(), t(day(31)));
    let rows = restored.rows();
    let saved = rows.iter().find(|r| r.id() == id).unwrap();
    assert_eq!(saved.chat.connection_file_path.as_deref(), Some("/tmp/Сервер.rdp"));
    assert!(saved.chat.messages.is_empty());
    assert!(!saved.is_active());
    assert_eq!(
        rows.iter()
            .find(|r| r.chat.title == "B")
            .unwrap()
            .chat
            .connection_file_path,
        None
    );
    assert!(restored.update_connection_file(None, id));
    restored.sync_simple(&[], &defaults(), t(day(32)));
    assert!(restored.rows().is_empty());
}

#[test]
fn launch_prefers_bound_chat_when_one_matching_window_appears() {
    let mut store = ChatStore::open(None);
    store.sync_simple(&[session("A", 1), session("A", 2)], &defaults(), t(0));
    let first = store.row_for(&session("A", 1)).unwrap().id();
    let second = store.row_for(&session("A", 2)).unwrap().id();
    store.update_connection_file(Some("/tmp/first.rdp".into()), first);
    store.update_connection_file(Some("/tmp/second.rdp".into()), second);
    store.sync_simple(&[], &defaults(), t(1));
    store.sync(
        &[session("A", 3)],
        &defaults(),
        t(2),
        &HashSet::new(),
        &HashSet::from([second]),
    );
    assert_eq!(store.row_for(&session("A", 3)).unwrap().id(), second);
    assert!(!store.rows().iter().find(|r| r.id() == first).unwrap().is_active());
}

#[test]
fn cleared_history_retains_chat_and_stopped_settings_survive_reload() {
    let (_dir, path) = temp_file("chats.json");
    let mut store = ChatStore::open(Some(path.clone()));
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    let id = store.rows().first().unwrap().id();
    let original = message(Some("  abc"), t(1));
    store.append(original.clone(), id, 3, t(1));
    let used = ChatSettings {
        strip_indent: true,
        ..ChatSettings::default()
    };
    store.record_resend(
        DeliveryResult::Stopped {
            typed: 1,
            reason: "стоп".into(),
        },
        original.id,
        id,
        t(2),
        Some(used),
    );
    let mut restored = ChatStore::open(Some(path.clone()));
    let first = restored.chats()[0].messages[0].clone();
    assert_eq!(first.remaining_text(&ChatSettings::default()).as_deref(), Some("bc"));
    assert_eq!(first.stopped_settings, Some(used));
    assert!(restored.clear_history(id));
    let mut cleared = ChatStore::open(Some(path));
    cleared.sync_simple(&[], &defaults(), t(3));
    let rows = cleared.rows();
    assert_eq!(rows[0].id(), id);
    assert!(rows[0].chat.messages.is_empty());
    assert_eq!(rows[0].chat.last_sent_at, None);
}

#[test]
fn chats_survive_reload() {
    let (_dir, path) = temp_file("chats.json");
    let mut first = ChatStore::open(Some(path.clone()));
    first.sync_simple(&[session("A", 1), session("B", 2)], &defaults(), t(0));
    let a = first.rows().iter().find(|r| r.chat.title == "A").unwrap().id();
    let secret = message(None, t(3));
    let pinned = message(Some("привет 👨‍👩‍👧"), t(2));
    first.append(pinned.clone(), a, 1, t(2));
    first.set_message_pinned_at(Some(t(3)), pinned.id, a, 1);
    first.append(secret.clone(), a, 1, t(3));
    first.record_resend(DeliveryResult::Finished, pinned.id, a, t(4), None);
    first.set_pinned(true, a);
    first.update_settings(
        ChatSettings {
            newline: typer_core::Newline::ShiftEnter,
            strip_indent: true,
            delay_ms: 5,
            hold_ms: 2,
        },
        a,
    );

    let mut second = ChatStore::open(Some(path));
    assert_eq!(second.chats(), first.chats());
    // После перезапуска окна не привязаны: все чаты неактивны, привязка — по заголовку.
    assert!(second.rows().iter().all(|r| !r.is_active()));
    second.sync_simple(&[session("A", 40)], &defaults(), t(100));
    let rows = second.rows();
    let row = rows.iter().find(|r| r.id() == a).unwrap();
    assert!(row.is_active());
    let restored = &row.chat.messages;
    assert_eq!(
        restored.iter().map(|m| m.id).collect::<Vec<_>>(),
        [pinned.id, secret.id]
    );
    assert_eq!(restored[0].pinned_at, Some(t(3)));
    assert_eq!(restored[0].date, t(2));
    assert_eq!(restored[0].send_count(), 2);
    assert_eq!(row.chat.last_sent_at, Some(t(4)));
}

#[test]
fn file_uses_iso8601_dates() {
    let (_dir, path) = temp_file("chats.json");
    let mut store = ChatStore::open(Some(path.clone()));
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    let text = fs::read_to_string(path).unwrap();
    assert!(text.contains("2023-11-14T22:13:20"));
    assert!(text.contains("\"schemaVersion\": 2"));
    assert!(text.contains("\"clientId\""));
}

#[test]
fn every_change_is_written() {
    let (_dir, path) = temp_file("chats.json");
    let mut store = ChatStore::open(Some(path.clone()));
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    let id = store.rows()[0].id();
    let reloaded = || ChatStore::open(Some(path.clone())).chats().first().cloned();
    assert!(!reloaded().unwrap().pinned);
    store.set_pinned(true, id);
    assert!(reloaded().unwrap().pinned);
    let m = message(Some("текст"), t(0));
    store.append(m.clone(), id, 3, t(1));
    assert_eq!(reloaded().unwrap().messages, std::slice::from_ref(&m));
    store.delete_message(m.id, id);
    assert!(reloaded().unwrap().messages.is_empty());
    store.delete_chat(id);
    assert!(ChatStore::open(Some(path.clone())).chats().is_empty());
}

#[test]
fn failed_history_writes_keep_existing_chat() {
    let (dir, path) = temp_file("chats.json");
    let mut store = ChatStore::open(Some(path.clone()));
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    let id = store.rows()[0].id();
    let original = message(Some("исходное"), t(0));
    assert!(store.append(original.clone(), id, 1, t(0)));
    let backup = dir.path().join("saved-chats.json");
    fs::rename(&path, &backup).unwrap();
    fs::create_dir(&path).unwrap();

    assert!(!store.append(message(Some("новое"), t(0)), id, 1, t(0)));
    assert!(!store.delete_chat(id));
    assert_eq!(store.rows()[0].chat.messages, [original]);
    assert!(store.rows()[0].is_active());
    assert!(store.storage_issue().unwrap().contains("chats.json"));

    fs::remove_dir(&path).unwrap();
    fs::rename(&backup, &path).unwrap();
    assert!(store.delete_chat(id));
    assert_eq!(store.storage_issue(), None);
    assert!(ChatStore::open(Some(path)).chats().is_empty());
}

#[test]
fn failed_sync_save_is_retried_with_the_same_snapshot() {
    let (_dir, path) = temp_file("chats.json");
    let mut store = ChatStore::open(Some(path.clone()));
    let open = [session("A", 1)];
    fs::create_dir(&path).unwrap();
    store.sync_simple(&open, &defaults(), t(0));
    let id = store.rows()[0].id();
    assert!(store.storage_issue().is_some());

    fs::remove_dir(&path).unwrap();
    store.sync_simple(&open, &defaults(), t(0));
    assert_eq!(store.storage_issue(), None);
    assert_eq!(ChatStore::open(Some(path)).chats()[0].id, id);
}

#[test]
fn sync_that_only_touches_last_seen_is_throttled() {
    let (_dir, path) = temp_file("chats.json");
    let mut store = ChatStore::open(Some(path.clone()));
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    store.sync_simple(&[session("A", 1)], &defaults(), t(5));
    assert_eq!(ChatStore::open(Some(path.clone())).chats()[0].last_seen_at, t(0));
    store.sync_simple(&[session("A", 1)], &defaults(), t(61));
    assert_eq!(ChatStore::open(Some(path)).chats()[0].last_seen_at, t(61));
}

#[test]
fn broken_chats_file_is_moved_aside() {
    let (dir, path) = temp_file("chats.json");
    fs::write(&path, "{ это не json").unwrap();
    let mut store = ChatStore::open(Some(path.clone()));
    assert!(store.chats().is_empty());
    let broken = dir.path().join("chats.json.broken");
    assert!(broken.exists());
    assert!(!path.exists());
    assert_eq!(fs::read_to_string(&broken).unwrap(), "{ это не json");
    // Новый список пишется в чистый файл.
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    assert_eq!(ChatStore::open(Some(path)).chats().len(), 1);
}

#[test]
fn missing_file_gives_empty_list() {
    let (_dir, path) = temp_file("chats.json");
    assert!(ChatStore::open(Some(path)).chats().is_empty());
}

#[test]
fn memory_only_store_writes_nothing() {
    let mut store = ChatStore::open(None);
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    assert_eq!(store.rows().len(), 1);
}

#[test]
fn unmigrated_0_1_0_file_is_not_touched_and_blocks_writing() {
    let (dir, path) = temp_file("chats.json");
    let legacy = r#"[{"clientBundleID":"app","title":"Старый"}]"#;
    fs::write(&path, legacy).unwrap();
    let mut store = ChatStore::open(Some(path.clone()));
    assert!(store.chats().is_empty());
    assert!(store.storage_issue().unwrap().contains("Не удалось прочитать"));
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    assert_eq!(fs::read_to_string(&path).unwrap(), legacy);
    assert!(!dir.path().join("chats.json.broken").exists());
}

#[test]
fn newer_schema_blocks_writing() {
    let (_dir, path) = temp_file("chats.json");
    fs::write(&path, r#"{"schemaVersion":3,"chats":[]}"#).unwrap();
    let mut store = ChatStore::open(Some(path.clone()));
    assert!(!store.append(message(Some("x"), t(0)), uuid::Uuid::new_v4(), 3, t(0)));
    store.sync_simple(&[session("A", 1)], &defaults(), t(0));
    assert_eq!(fs::read_to_string(&path).unwrap(), r#"{"schemaVersion":3,"chats":[]}"#);
}
