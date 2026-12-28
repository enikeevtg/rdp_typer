//! Общие помощники тестов: те же, что `Support.swift` в Swift-тестах.
#![allow(dead_code)]

use chrono::DateTime;
use typer_core::typing::grapheme_len;
use typer_core::{ChatBook, Date, DeliveryResult, GlobalSettings, Message, MessageSource, SessionWindow, WindowRef};

pub const APP_A: &str = "com.example.rdp-a";
pub const APP_B: &str = "com.example.rdp-b";

/// Секунды от фиксированной точки отсчёта.
pub fn t(seconds: i64) -> Date {
    DateTime::from_timestamp(1_700_000_000 + seconds, 0).unwrap()
}

pub fn day(days: i64) -> i64 {
    days * 86_400
}

pub fn win(token: u64) -> WindowRef {
    WindowRef(token)
}

pub fn session(title: &str, token: Option<u64>) -> SessionWindow {
    session_in(title, token, APP_A)
}

pub fn session_in(title: &str, token: Option<u64>, client: &str) -> SessionWindow {
    SessionWindow::new(client, title, token.map(win))
}

/// Сообщение с текстом; длина — в графемах.
pub fn message(text: &str, at: Date) -> Message {
    Message::new(
        at,
        Some(text.to_owned()),
        grapheme_len(text),
        MessageSource::Field,
        DeliveryResult::Finished,
    )
}

/// Отправленное без сохранения: только отметка.
pub fn secret_message(at: Date) -> Message {
    Message::new(at, None, 5, MessageSource::Field, DeliveryResult::Finished)
}

pub fn defaults() -> GlobalSettings {
    GlobalSettings::default()
}

pub fn titles(book: &ChatBook) -> Vec<String> {
    book.rows().into_iter().map(|r| r.chat.title).collect()
}

pub fn id_of(book: &ChatBook, title: &str) -> uuid::Uuid {
    book.rows().into_iter().find(|r| r.chat.title == title).unwrap().id()
}
