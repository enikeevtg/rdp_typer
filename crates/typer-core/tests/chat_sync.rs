//! Порт `ChatSyncTests.swift`.

#![allow(clippy::assert_is_empty)]

mod common;

use std::collections::HashMap;

use common::*;
use typer_core::{ChatBook, ChatSettings, GlobalSettings, Newline};

#[test]
fn new_session_creates_chat() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("Сервер 1", Some(1))], &defaults(), t(0));
    assert_eq!(book.rows().len(), 1);
    let row = &book.rows()[0];
    assert_eq!(row.chat.title, "Сервер 1");
    assert_eq!(row.chat.client_id, APP_A);
    assert_eq!(row.chat.last_seen_at, t(0));
    assert!(row.is_active() && row.can_send() && !row.needs_visit());
    assert_eq!(row.chat.settings, defaults().default_chat_settings);
}

#[test]
fn same_window_keeps_chat_and_follows_title() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("Вкладка 1", Some(1))], &defaults(), t(0));
    let id = book.rows()[0].id();
    book.sync_simple(&[session("Вкладка 2", Some(1))], &defaults(), t(10));
    let rows = book.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id(), id);
    assert_eq!(rows[0].chat.title, "Вкладка 2");
    assert_eq!(rows[0].session.as_ref().unwrap().title, "Вкладка 2");
    assert_eq!(rows[0].chat.last_seen_at, t(10));
}

#[test]
fn title_change_does_not_steal_other_chat() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1)), session("B", Some(2))], &defaults(), t(0));
    let id_a = id_of(&book, "A");
    let id_b = id_of(&book, "B");
    // Окно 1 переименовано в «B»: чат по-прежнему его, а не чат окна 2.
    book.sync_simple(&[session("B", Some(1)), session("C", Some(2))], &defaults(), t(5));
    let by_id: HashMap<_, _> = book.rows().into_iter().map(|r| (r.id(), r.chat.title)).collect();
    assert_eq!(by_id[&id_a], "B");
    assert_eq!(by_id[&id_b], "C");
    assert_eq!(by_id.len(), 2);
}

#[test]
fn reconnect_matches_by_client_and_title() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("Сервер", Some(1))], &defaults(), t(0));
    let id = book.rows()[0].id();
    book.append(message("текст", t(1)), id, 11, t(1));
    // Окно закрыто: чат неактивен, но с историей остаётся.
    book.sync_simple(&[], &defaults(), t(60));
    assert_eq!(book.rows().len(), 1);
    assert!(!book.rows()[0].is_active());
    // То же приложение и заголовок, новое окно.
    book.sync_simple(&[session("Сервер", Some(7))], &defaults(), t(120));
    let rows = book.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id(), id);
    assert!(rows[0].is_active());
    assert_eq!(rows[0].chat.messages.len(), 1);
    // Теперь чат привязан к окну 7: смена заголовка его не теряет.
    book.sync_simple(&[session("Другой", Some(7))], &defaults(), t(180));
    let rows = book.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id(), id);
    assert_eq!(rows[0].chat.title, "Другой");
}

#[test]
fn different_client_same_title_is_other_chat() {
    let mut book = ChatBook::default();
    book.sync_simple(
        &[session_in("X", Some(1), APP_A), session_in("X", Some(2), APP_B)],
        &defaults(),
        t(0),
    );
    assert_eq!(book.rows().len(), 2);
}

#[test]
fn new_chat_inherits_settings_of_latest_chat_of_same_client() {
    let custom = ChatSettings {
        newline: Newline::ShiftEnter,
        strip_indent: true,
        delay_ms: 5,
        hold_ms: 3,
    };
    let other = ChatSettings {
        newline: Newline::Enter,
        strip_indent: false,
        delay_ms: 20,
        hold_ms: 10,
    };
    let mut book = ChatBook::default();
    let open = || {
        vec![
            session("Старый", Some(1)),
            session("Новый", Some(2)),
            session_in("Чужой", Some(3), APP_B),
        ]
    };
    book.sync_simple(&open(), &defaults(), t(0));
    book.update_settings(custom, id_of(&book, "Новый"));
    book.update_settings(other, id_of(&book, "Чужой"));
    book.sync_simple(&open(), &defaults(), t(10));
    let mut with_third = open();
    with_third.push(session("Третий", Some(4)));
    book.sync_simple(&with_third, &defaults(), t(20));
    let third = book.rows().into_iter().find(|r| r.chat.title == "Третий").unwrap().chat;
    // Активные чаты виделись одновременно — при равенстве берётся созданный позже («Новый»), не чужого клиента.
    assert_eq!(third.settings, custom);
}

#[test]
fn inheritance_prefers_latest_send() {
    let custom = ChatSettings {
        newline: Newline::ShiftEnter,
        strip_indent: true,
        delay_ms: 5,
        hold_ms: 3,
    };
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1)), session("B", Some(2))], &defaults(), t(0));
    let a = id_of(&book, "A");
    book.update_settings(custom, a);
    book.append(message("текст", t(500)), a, 11, t(500));
    book.sync_simple(
        &[session("A", Some(1)), session("B", Some(2)), session("C", Some(3))],
        &defaults(),
        t(1000),
    );
    // lastSentAt у A (500) меньше lastSeenAt (500 — now отправки), у B — 0; A новее.
    let c = book.rows().into_iter().find(|r| r.chat.title == "C").unwrap();
    assert_eq!(c.chat.settings, custom);
}

#[test]
fn first_chat_of_client_uses_defaults() {
    let global = GlobalSettings {
        default_chat_settings: ChatSettings {
            newline: Newline::ShiftEnter,
            strip_indent: true,
            delay_ms: 2,
            hold_ms: 2,
        },
        ..GlobalSettings::default()
    };
    let mut book = ChatBook::default();
    book.sync_simple(&[session_in("A", Some(1), APP_A)], &global, t(0));
    book.update_settings(
        ChatSettings {
            newline: Newline::Enter,
            strip_indent: false,
            delay_ms: 9,
            hold_ms: 9,
        },
        book.rows()[0].id(),
    );
    book.sync_simple(
        &[session_in("A", Some(1), APP_A), session_in("B", Some(2), APP_B)],
        &global,
        t(5),
    );
    let b = book.rows().into_iter().find(|r| r.chat.title == "B").unwrap();
    assert_eq!(b.chat.settings, global.default_chat_settings);
}

#[test]
fn empty_inactive_chat_is_deleted_immediately() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1)), session("B", Some(2))], &defaults(), t(0));
    book.sync_simple(&[session("A", Some(1))], &defaults(), t(1));
    assert_eq!(titles(&book), ["A"]);
}

#[test]
fn old_inactive_chat_with_history_is_deleted_after_days() {
    let global = GlobalSettings {
        inactive_chat_days: 30,
        ..GlobalSettings::default()
    };
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1))], &global, t(0));
    book.append(message("текст", t(0)), book.rows()[0].id(), 11, t(0));
    book.sync_simple(&[], &global, t(day(30)));
    assert_eq!(book.rows().len(), 1); // ровно 30 дней — ещё не «больше»
    book.sync_simple(&[], &global, t(day(30) + 1));
    assert!(book.rows().is_empty());
}

#[test]
fn inactive_clock_starts_from_last_seen() {
    let global = GlobalSettings {
        inactive_chat_days: 10,
        ..GlobalSettings::default()
    };
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1))], &global, t(0));
    book.append(message("текст", t(0)), book.rows()[0].id(), 11, t(0));
    book.sync_simple(&[session("A", Some(1))], &global, t(day(20))); // активен — часы идут заново
    book.sync_simple(&[], &global, t(day(25)));
    assert_eq!(book.rows().len(), 1);
    book.sync_simple(&[], &global, t(day(31)));
    assert!(book.rows().is_empty());
}

#[test]
fn duplicate_titles_give_separate_chats() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("Один", Some(1)), session("Один", Some(2))], &defaults(), t(0));
    assert_eq!(book.rows().len(), 2);
    let ids: std::collections::HashSet<_> = book.rows().iter().map(typer_core::ChatRow::id).collect();
    // Повторный sync и смена порядка не плодят чатов и не путают привязки.
    book.sync_simple(&[session("Один", Some(2)), session("Один", Some(1))], &defaults(), t(1));
    assert_eq!(
        book.rows()
            .iter()
            .map(typer_core::ChatRow::id)
            .collect::<std::collections::HashSet<_>>(),
        ids
    );
    let chat1 = book.row_for(&session("Один", Some(1))).unwrap().id();
    let chat2 = book.row_for(&session("Один", Some(2))).unwrap().id();
    assert_ne!(chat1, chat2);
    // Одно окно закрылось — второй чат пуст и уходит, другой остаётся за своим окном.
    book.sync_simple(&[session("Один", Some(2))], &defaults(), t(2));
    assert_eq!(
        book.rows().iter().map(typer_core::ChatRow::id).collect::<Vec<_>>(),
        [chat2]
    );
}

#[test]
fn second_duplicate_without_window_gets_own_chat() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("Один", Some(1))], &defaults(), t(0));
    book.sync_simple(&[session("Один", Some(1)), session("Один", None)], &defaults(), t(1));
    assert_eq!(book.rows().len(), 2);
    assert_eq!(book.rows().iter().filter(|r| r.needs_visit()).count(), 1);
    // Порядок в списке сессий не меняет, кому достался чат.
    let with_window = book.row_for(&session("Один", Some(1))).unwrap().id();
    book.sync_simple(&[session("Один", None), session("Один", Some(1))], &defaults(), t(2));
    assert_eq!(book.row_for(&session("Один", Some(1))).unwrap().id(), with_window);
    assert_eq!(book.rows().len(), 2);
}

#[test]
fn session_without_window_is_active_and_needs_visit() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", None)], &defaults(), t(0));
    let row = &book.rows()[0];
    assert!(row.is_active() && row.needs_visit() && row.can_send());
}

#[test]
fn session_without_window_matches_by_title_and_gets_bound_later() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1))], &defaults(), t(0));
    let id = book.rows()[0].id();
    book.sync_simple(&[], &defaults(), t(1)); // пустой чат удалён
    book.sync_simple(&[session("A", None)], &defaults(), t(2));
    let id2 = book.rows()[0].id();
    assert_ne!(id2, id);
    book.sync_simple(&[session("A", Some(5))], &defaults(), t(3));
    assert!(book.rows().len() == 1 && book.rows()[0].id() == id2);
    assert!(book.rows()[0].can_send());
    // Привязка к окну 5 сработала: заголовок меняется без потери чата.
    book.sync_simple(&[session("B", Some(5))], &defaults(), t(4));
    assert!(book.rows().len() == 1 && book.rows()[0].id() == id2);
    assert_eq!(book.rows()[0].chat.title, "B");
}

#[test]
fn unmatched_chat_with_history_matched_by_title_without_window() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1))], &defaults(), t(0));
    let id = book.rows()[0].id();
    book.append(message("текст", t(0)), id, 11, t(0));
    book.sync_simple(&[], &defaults(), t(1));
    book.sync_simple(&[session("A", None)], &defaults(), t(2));
    assert!(book.rows().len() == 1 && book.rows()[0].id() == id);
    assert!(book.rows()[0].needs_visit());
}

#[test]
fn row_for_session() {
    let mut book = ChatBook::default();
    book.sync_simple(&[session("A", Some(1)), session("B", None)], &defaults(), t(0));
    assert_eq!(book.row_for(&session("A", Some(1))).unwrap().chat.title, "A");
    assert_eq!(book.row_for(&session("B", None)).unwrap().chat.title, "B");
    assert!(book.row_for(&session("C", Some(3))).is_none());
    // Окно, которого чат не знает, не подхватывает чат другого окна.
    assert!(book.row_for(&session("A", Some(9))).is_none());
}
