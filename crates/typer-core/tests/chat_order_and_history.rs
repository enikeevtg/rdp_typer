//! Порт `ChatOrderAndHistoryTests.swift`.

#![allow(clippy::assert_is_empty)]

mod common;

use common::*;
use typer_core::{ChatBook, ChatSettings, Newline};
use uuid::Uuid;

#[test]
fn order_pinned_then_active_then_last_sent_then_title() {
    let mut book = ChatBook::default();
    let all: Vec<_> = ["Б", "А", "В", "Г", "Д", "Е"]
        .iter()
        .zip(1..)
        .map(|(title, n)| session(title, Some(n)))
        .collect();
    book.sync_simple(&all, &defaults(), t(0));
    book.append(message("текст", t(10)), id_of(&book, "В"), 11, t(10));
    book.append(message("текст", t(20)), id_of(&book, "Г"), 11, t(20));
    book.append(message("текст", t(5)), id_of(&book, "Д"), 11, t(5));
    // Без отправок — по заголовку: А, Б, Е; с отправками новые выше: Г, В, Д.
    assert_eq!(titles(&book), ["Г", "В", "Д", "А", "Б", "Е"]);
    // Закреплённый — вверху, внутри группы тот же порядок.
    book.set_pinned(true, id_of(&book, "Е"));
    book.set_pinned(true, id_of(&book, "В"));
    assert_eq!(titles(&book), ["В", "Е", "Г", "Д", "А", "Б"]);
}

#[test]
fn inactive_after_active_inside_each_group() {
    let mut book = ChatBook::default();
    book.sync_simple(
        &[
            session("А", Some(1)),
            session("Б", Some(2)),
            session("В", Some(3)),
            session("Г", Some(4)),
        ],
        &defaults(),
        t(0),
    );
    for title in ["А", "Б", "В", "Г"] {
        book.append(message("текст", t(1)), id_of(&book, title), 11, t(1));
    }
    book.append(message("текст", t(100)), id_of(&book, "А"), 11, t(100)); // самая свежая отправка
    book.set_pinned(true, id_of(&book, "А"));
    book.set_pinned(true, id_of(&book, "Б"));
    // А и Б закреплены; А неактивен (окно закрыто) и свежее, но активный Б выше.
    book.sync_simple(&[session("Б", Some(2)), session("В", Some(3))], &defaults(), t(200));
    assert_eq!(titles(&book), ["Б", "А", "В", "Г"]);
}

#[test]
fn titles_sorted_naturally() {
    let mut book = ChatBook::default();
    book.sync_simple(
        &[
            session("Сервер 10", Some(1)),
            session("Сервер 2", Some(2)),
            session("Сервер 1", Some(3)),
        ],
        &defaults(),
        t(0),
    );
    assert_eq!(titles(&book), ["Сервер 1", "Сервер 2", "Сервер 10"]);
}

#[test]
fn append_keeps_last_limit_and_sets_last_sent() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1))], &defaults(), t(0));
    let chat = book.rows()[0].id();
    for i in 1..=5 {
        book.append(message(&format!("m{i}"), t(i)), chat, 3, t(i));
    }
    let now = &book.rows()[0].chat;
    let texts: Vec<_> = now.messages.iter().map(|m| m.text.clone()).collect();
    assert_eq!(texts, [Some("m3".into()), Some("m4".into()), Some("m5".into())]);
    assert_eq!(now.last_sent_at, Some(t(5)));
}

#[test]
fn trimming_preserves_multiple_pins_in_history_order() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1))], &defaults(), t(0));
    let chat = id_of(&book, "A");
    let messages: Vec<_> = (1..=6).map(|n| message(&format!("m{n}"), t(n))).collect();
    for (index, message) in messages.iter().enumerate() {
        book.append(message.clone(), chat, 2, message.date);
        if index == 0 || index == 2 {
            book.set_message_pinned_at(Some(message.date), message.id, chat, 2);
        }
    }
    let row = &book.rows()[0].chat;
    let ids: Vec<_> = row.messages.iter().map(|m| m.id).collect();
    assert_eq!(ids, [0, 2, 4, 5].map(|i| messages[i].id));
    let pinned: Vec<_> = row.messages.iter().filter(|m| m.is_pinned()).map(|m| m.id).collect();
    assert_eq!(pinned, [messages[0].id, messages[2].id]);
    assert_eq!(row.last_sent_at, Some(messages[5].date));
}

#[test]
fn delete_message_chat_pin_and_settings() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1)), session("B", Some(2))], &defaults(), t(0));
    let a = id_of(&book, "A");
    let (m1, m2) = (message("1", t(0)), message("2", t(0)));
    book.append(m1.clone(), a, 11, t(0));
    book.append(m2.clone(), a, 11, t(0));
    book.delete_message(m1.id, a);
    let find = |book: &ChatBook| book.rows().into_iter().find(|r| r.id() == a).unwrap();
    assert_eq!(find(&book).chat.messages, [m2]);
    let s = ChatSettings {
        newline: Newline::ShiftEnter,
        strip_indent: true,
        delay_ms: 5,
        hold_ms: 5,
    };
    book.update_settings(s, a);
    book.set_pinned(true, a);
    assert_eq!(find(&book).chat.settings, s);
    let rows = book.rows();
    assert!(rows[0].id() == a && rows[0].chat.pinned);
    book.delete_chat(a);
    assert_eq!(titles(&book), ["B"]);
}

#[test]
fn unknown_ids_are_ignored() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1))], &defaults(), t(0));
    let before = book.rows();
    let ghost = Uuid::new_v4();
    book.append(message("текст", t(0)), ghost, 3, t(0));
    book.delete_message(Uuid::new_v4(), ghost);
    book.delete_message(Uuid::new_v4(), before[0].id());
    book.delete_chat(ghost);
    book.set_pinned(true, ghost);
    book.update_settings(
        ChatSettings {
            delay_ms: 99,
            ..ChatSettings::default()
        },
        ghost,
    );
    assert_eq!(book.rows(), before);
}

#[test]
fn deleted_chat_of_open_window_reappears_on_next_sync() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1))], &defaults(), t(0));
    let old = book.rows()[0].id();
    book.delete_chat(old);
    assert!(book.rows().is_empty());
    book.sync_simple(&[session("A", Some(1))], &defaults(), t(1));
    assert!(book.rows().len() == 1 && book.rows()[0].id() != old);
}
