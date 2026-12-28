//! Помощники тестов хранилищ: как `Support.swift` в Swift-тестах.
#![allow(dead_code)]

use std::path::PathBuf;

use chrono::DateTime;
use tempfile::TempDir;
use typer_core::{Date, DeliveryResult, GlobalSettings, Message, MessageSource, SessionWindow, WindowRef};

pub const APP_A: &str = "com.example.rdp-a";
pub const APP_B: &str = "com.example.rdp-b";

/// Секунды от фиксированной точки отсчёта.
pub fn t(seconds: i64) -> Date {
    DateTime::from_timestamp(1_700_000_000 + seconds, 0).unwrap()
}

pub fn day(days: i64) -> i64 {
    days * 86_400
}

pub fn session(title: &str, token: u64) -> SessionWindow {
    session_in(title, token, APP_A)
}

pub fn session_in(title: &str, token: u64, client: &str) -> SessionWindow {
    SessionWindow::new(client, title, Some(WindowRef(token)))
}

pub fn message(text: Option<&str>, at: Date) -> Message {
    let length = text.map_or(5, |t| t.chars().count());
    Message::new(
        at,
        text.map(str::to_owned),
        length,
        MessageSource::Field,
        DeliveryResult::Finished,
    )
}

pub fn defaults() -> GlobalSettings {
    GlobalSettings::default()
}

/// Временная папка и путь файла в ней.
pub fn temp_file(name: &str) -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(name);
    (dir, path)
}
