//! Порт тех тестов `CredentialTests.swift`, что не требуют шифрования
//! (шифрование — в `typer-store`).

#![allow(clippy::assert_is_empty)]

mod common;

use std::collections::HashSet;

use common::*;
use typer_core::{
    ChatBook, Credential, CredentialSession, CredentialTransition, CredentialValidationError, TypingStep,
};

fn text(s: &str) -> TypingStep {
    TypingStep::Text(s.to_owned())
}

const ENTER: TypingStep = TypingStep::Return { shift: false };

#[test]
fn credential_steps_use_literal_spaces_and_skip_disabled_login_transition() {
    let mut record = Credential {
        name: "  Профиль ".into(),
        login: "x".into(),
        password: " y ".into(),
        after_login: CredentialTransition::Enter,
        after_password: CredentialTransition::None,
        ..Credential::default()
    };
    assert_eq!(
        Credential::validated(std::slice::from_ref(&record)).unwrap()[0].name,
        "Профиль"
    );
    assert_eq!(
        record.typing_steps(),
        [text("x"), ENTER, text(" "), text("y"), text(" "), ENTER]
    );
    record.types_login = false;
    for transition in CredentialTransition::ALL {
        record.after_login = transition;
        assert_eq!(record.typing_steps(), [text(" "), text("y"), text(" "), ENTER]);
    }
    record.after_password = CredentialTransition::Tab;
    assert_eq!(
        record.typing_steps(),
        [text(" "), text("y"), text(" "), TypingStep::Tab, ENTER]
    );
    record.after_login = CredentialTransition::Tab;
    record.types_login = true;
    assert_eq!(
        record.typing_steps(),
        [
            text("x"),
            TypingStep::Tab,
            text(" "),
            text("y"),
            text(" "),
            TypingStep::Tab,
            ENTER
        ]
    );
    let duplicate = Credential {
        name: "профиль".into(),
        ..record.clone()
    };
    assert_eq!(
        Credential::validated(&[record, duplicate]),
        Err(CredentialValidationError::DuplicateName)
    );
}

#[test]
fn validation_rules() {
    let ok = Credential {
        name: "A".into(),
        login: "l".into(),
        password: "p".into(),
        ..Credential::default()
    };
    let check = |change: &dyn Fn(&mut Credential)| {
        let mut record = ok.clone();
        change(&mut record);
        Credential::validated(&[record])
    };
    assert_eq!(
        check(&|r| r.name = "  ".into()),
        Err(CredentialValidationError::MissingName)
    );
    assert_eq!(
        check(&|r| r.password.clear()),
        Err(CredentialValidationError::MissingPassword("A".into()))
    );
    assert_eq!(
        check(&|r| r.login.clear()),
        Err(CredentialValidationError::MissingLogin("A".into()))
    );
    assert!(
        check(&|r| {
            r.login.clear();
            r.types_login = false;
        })
        .is_ok()
    );
    for bad in ["a\nb", "a\u{7}b", "a\u{85}b", "a\u{2028}b", "a\u{7f}b"] {
        assert_eq!(
            check(&|r| r.password = bad.into()),
            Err(CredentialValidationError::ControlCharacter("A".into())),
            "{bad:?}"
        );
    }
}

fn scope(title: &str) -> CredentialSession {
    CredentialSession::new(APP_A, title)
}

#[test]
fn credentials_retain_closed_chats_and_keep_the_old_title_reachable() {
    let retaining = HashSet::from([scope("A")]);
    let mut chats = ChatBook::default();
    chats.sync(&[session("A", Some(1))], &defaults(), t(0), &retaining, &HashSet::new());
    let live_id = chats.rows()[0].id();
    chats.sync(&[session("B", Some(1))], &defaults(), t(1), &retaining, &HashSet::new());
    let rows = chats.rows();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.iter().find(|r| r.id() == live_id).unwrap().chat.title, "B");
    assert!(!rows.iter().find(|r| r.chat.title == "A").unwrap().is_active());
    chats.sync(&[], &defaults(), t(day(90)), &retaining, &HashSet::new());
    assert_eq!(titles(&chats), ["A"]);
    chats.sync(&[], &defaults(), t(day(90)), &HashSet::new(), &HashSet::new());
    assert!(chats.rows().is_empty());
}

#[test]
fn retention_policy_still_removes_old_history_from_credential_chats() {
    let retaining = HashSet::from([scope("Сервер")]);
    let mut chats = ChatBook::default();
    chats.sync(
        &[session("Сервер", Some(1))],
        &defaults(),
        t(0),
        &retaining,
        &HashSet::new(),
    );
    let id = chats.rows()[0].id();
    chats.append(message("текст", t(0)), id, 3, t(0));
    chats.sync(&[], &defaults(), t(day(90)), &retaining, &HashSet::new());
    let rows = chats.rows();
    assert_eq!(rows[0].id(), id);
    assert!(rows[0].chat.messages.is_empty());
    assert_eq!(rows[0].chat.last_sent_at, None);
}
