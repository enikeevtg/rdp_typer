//! Порт шифровальных тестов `CredentialTests.swift`. Правила записей и
//! удержание чатов — в `typer-core/tests/credentials.rs`.

#![allow(clippy::assert_is_empty)]

mod common;

use std::fs;

use common::*;
use typer_core::{Credential, CredentialSession};
use typer_store::{CredentialStore, KeyError, StoreError};

const KEY: [u8; 32] = [7; 32];

fn record(name: &str, login: &str, password: &str) -> Credential {
    Credential {
        name: name.into(),
        login: login.into(),
        password: password.into(),
        ..Credential::default()
    }
}

#[test]
fn encrypts_records_and_binds_them_to_their_session() {
    let (_dir, path) = temp_file("credentials.json");
    let mut first = CredentialStore::open(path.clone(), |_create: bool| Ok(KEY));
    let scope = CredentialSession::new(APP_A, "Сервер A");
    let other = CredentialSession::new(APP_B, scope.title.clone());
    let record = record("example-credential", "sample-login-value", "sample-password-value");
    first.replace(std::slice::from_ref(&record), &scope).unwrap();
    let disk = fs::read_to_string(&path).unwrap();
    assert!(!disk.contains(&record.login));
    assert!(!disk.contains(&record.password));
    assert!(!disk.contains(&record.name));

    let mut reopened = CredentialStore::open(path.clone(), |create: bool| {
        assert!(!create);
        Ok(KEY)
    });
    assert_eq!(reopened.sessions(), std::collections::HashSet::from([scope.clone()]));
    assert_eq!(reopened.count(&scope), 1);
    assert_eq!(reopened.records(&scope).unwrap(), [record]);
    assert!(reopened.records(&other).unwrap().is_empty());

    let tampered = disk.replace(APP_A, APP_B);
    fs::write(&path, tampered).unwrap();
    let mut modified = CredentialStore::open(path, |_create: bool| Ok(KEY));
    assert!(modified.records(&other).is_err());
}

#[derive(Debug)]
struct MissingKey;
impl std::fmt::Display for MissingKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ключ недоступен")
    }
}
impl std::error::Error for MissingKey {}

#[test]
fn inaccessible_encryption_key_leaves_existing_file_in_place() {
    let (_dir, path) = temp_file("credentials.json");
    let scope = CredentialSession::new(APP_A, "Сервер");
    let mut initial = CredentialStore::open(path.clone(), |_create: bool| Ok(KEY));
    let record = Credential {
        types_login: false,
        ..record("Профиль", "", "пример")
    };
    initial.replace(std::slice::from_ref(&record), &scope).unwrap();
    let saved = fs::read(&path).unwrap();
    let mut reopen = CredentialStore::open(path.clone(), |create: bool| -> Result<[u8; 32], KeyError> {
        assert!(!create);
        Err(Box::new(MissingKey))
    });
    assert!(matches!(reopen.replace(&[record], &scope), Err(StoreError::Key(_))));
    assert_eq!(fs::read(&path).unwrap(), saved);
}

#[test]
fn first_save_asks_to_create_the_key_and_lock_forgets_it() {
    let (_dir, path) = temp_file("credentials.json");
    let calls = std::cell::RefCell::new(Vec::new());
    let mut store = CredentialStore::open(path, |create: bool| {
        calls.borrow_mut().push(create);
        Ok(KEY)
    });
    let scope = CredentialSession::new(APP_A, "Сервер");
    store.replace(&[record("A", "l", "p")], &scope).unwrap();
    store.unlock().unwrap(); // ключ уже в памяти
    store.lock();
    store.unlock().unwrap(); // файл уже не пуст: создавать ключ не нужно
    assert_eq!(*calls.borrow(), [true, false]);
}

#[test]
fn replace_with_empty_list_and_remove_drop_the_session() {
    let (_dir, path) = temp_file("credentials.json");
    let mut store = CredentialStore::open(path.clone(), |_create: bool| Ok(KEY));
    let (a, b) = (CredentialSession::new(APP_A, "A"), CredentialSession::new(APP_A, "B"));
    store.replace(&[record("x", "l", "p")], &a).unwrap();
    store
        .replace(&[record("x", "l", "p"), record("y", "l", "p")], &b)
        .unwrap();
    assert_eq!(store.count(&b), 2);
    store.replace(&[], &a).unwrap();
    store.remove(&b).unwrap();
    assert!(store.sessions().is_empty());
    assert!(
        CredentialStore::open(path, |_create: bool| Ok(KEY))
            .sessions()
            .is_empty()
    );
}

#[test]
fn invalid_records_are_rejected_before_any_write() {
    let (_dir, path) = temp_file("credentials.json");
    let mut store = CredentialStore::open(path.clone(), |_create: bool| Ok(KEY));
    let result = store.replace(&[record("", "l", "p")], &CredentialSession::new(APP_A, "A"));
    assert!(matches!(result, Err(StoreError::Validation(_))));
    assert!(!path.exists());
}

#[test]
fn unreadable_index_blocks_writing_and_keeps_the_file() {
    let (_dir, path) = temp_file("credentials.json");
    fs::write(&path, "не json").unwrap();
    let mut store = CredentialStore::open(path.clone(), |_create: bool| Ok(KEY));
    let scope = CredentialSession::new(APP_A, "A");
    assert!(matches!(
        store.replace(&[record("x", "l", "p")], &scope),
        Err(StoreError::ReadBlocked(_))
    ));
    assert!(matches!(store.remove(&scope), Err(StoreError::ReadBlocked(_))));
    assert!(matches!(store.unlock(), Err(StoreError::ReadBlocked(_))));
    assert_eq!(fs::read_to_string(&path).unwrap(), "не json");
}

#[test]
fn file_keeps_0_1_0_field_names() {
    let (_dir, path) = temp_file("credentials.json");
    let mut store = CredentialStore::open(path.clone(), |_create: bool| Ok(KEY));
    store
        .replace(&[record("x", "l", "p")], &CredentialSession::new(APP_A, "A"))
        .unwrap();
    let text = fs::read_to_string(path).unwrap();
    assert!(text.contains("\"clientBundleID\""));
    assert!(!text.contains("schemaVersion"));
}
