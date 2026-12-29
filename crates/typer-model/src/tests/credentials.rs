//! Тесты учётных данных: порт `CredentialFlowTests.swift` и проверки сверх него.
//!
//! Подтверждение доступа асинхронно: `unlock` ниже запускает его и сразу
//! отвечает на запрос фейка, как делал `StubAuthentication` в Swift.

use std::path::Path;

use chrono::TimeDelta;
use typer_core::{
    Credential, CredentialAuthenticationEvent, CredentialAuthenticationMode, CredentialAuthenticationSettings,
    CredentialSession, CredentialTransition, GlobalSettings, MessageSource, SessionWindow, TypingStep,
    WINDOWS_APP_CLIENT_ID,
};
use typer_platform::{AuthError, AuthOutcome, SecretKeyError, StopReason, TypingOutcome};
use typer_store::SettingsStore;

use super::{Harness, WINDOW, custom_settings, mac_settings, session};
use crate::{CredentialAccessState, CredentialError, CredentialField, ModelError, UiRequest, UnlockStart};

const IDLE: TimeDelta = TimeDelta::minutes(CredentialAuthenticationSettings::INACTIVITY_MINUTES as i64);

fn scope(h: &Harness) -> CredentialSession {
    CredentialSession::of_chat(&h.model.selected_row().unwrap().chat)
}

fn record(name: &str, password: &str) -> Credential {
    Credential {
        name: name.into(),
        password: password.into(),
        types_login: false,
        ..Credential::default()
    }
}

/// Записи прямо в хранилище, как `store.replace` в Swift-тестах.
fn seed(h: &mut Harness, records: &[Credential], scope: &CredentialSession) {
    h.model.credentials.store_mut().replace(records, scope).unwrap();
}

fn stored(h: &mut Harness, scope: &CredentialSession) -> Vec<Credential> {
    h.model.credentials.store_mut().records(scope).unwrap()
}

/// Открывает доступ; запрос подтверждения (если он нужен) принимается или отклоняется.
/// Возвращает, открыт ли доступ по итогам этой попытки.
fn unlock_with(h: &mut Harness, outcome: AuthOutcome) -> bool {
    match h.model.unlock_credentials() {
        UnlockStart::Unlocked => true,
        UnlockStart::Prompting => {
            h.fakes.user_auth.finish(Ok(outcome));
            h.pump();
            outcome == AuthOutcome::Granted && h.model.credential_access() == CredentialAccessState::Unlocked
        }
        UnlockStart::Busy | UnlockStart::Failed | UnlockStart::Unavailable => false,
    }
}

fn unlock(h: &mut Harness) -> bool {
    unlock_with(h, AuthOutcome::Granted)
}

fn requests(h: &Harness) -> usize {
    h.fakes.user_auth.reasons().len()
}

fn settings_with(configure: impl FnOnce(&mut GlobalSettings)) -> GlobalSettings {
    let mut settings = mac_settings();
    configure(&mut settings);
    settings
}

fn inactivity_only(settings: &mut GlobalSettings) {
    let auth = &mut settings.credential_authentication;
    auth.after_opening = false;
    auth.after_system_unlock = false;
    auth.after_inactivity = true;
}

fn session_without_window() -> SessionWindow {
    SessionWindow::new(WINDOWS_APP_CLIENT_ID, "Сервер", None)
}

// MARK: Порт CredentialFlowTests.swift

#[test]
fn clearing_history_and_deleting_credentials_are_independent() {
    let mut h = Harness::new();
    let id = h.chat_id();
    let scope = scope(&h);
    seed(&mut h, &[record("Запись", "sample")], &scope);
    h.model.set_pinned(true, id);
    let custom = custom_settings();
    h.model.update_chat_settings(custom, id);
    h.model.set_draft("текст", id);
    h.model.send(id, false);
    h.pump();
    h.finish(TypingOutcome::Finished);
    let message_id = h.messages()[0].id;
    h.model.set_message_pinned(true, message_id, id);
    h.model.set_draft("черновик", id);

    h.model.clear_history(id, &scope);
    assert!(h.messages().is_empty());
    assert_eq!(h.model.credential_count(&scope), 1);
    assert!(h.model.row(id).unwrap().chat.pinned);
    assert_eq!(h.model.row(id).unwrap().chat.settings, custom);
    assert_eq!(h.model.draft(id), "черновик");

    h.model.send(id, false);
    h.pump();
    h.finish(TypingOutcome::Finished);
    let history = h.messages();
    h.model.delete_credentials(id, &scope, 1);
    assert_eq!(h.model.credential_count(&scope), 0);
    assert_eq!(h.messages(), history);
    assert_eq!(h.model.row(id).unwrap().chat.settings, custom);
}

#[test]
fn credential_activity_resets_the_timeout_and_an_expired_editor_requires_authentication() {
    let mut h = Harness::with_settings(settings_with(inactivity_only));
    let scope = scope(&h);
    assert!(unlock(&mut h));
    assert_eq!(requests(&h), 0);
    h.model.open_credential_editor(&scope);
    h.model.start_adding_credential();
    h.model.set_credential_revealed(CredentialField::Password, true);
    let draft_id = h.model.credential_editor().unwrap().selected_id().unwrap();

    h.clock.advance(IDLE - TimeDelta::seconds(1));
    assert!(h.model.note_credential_activity());
    assert!(h.model.credential_editor().unwrap().shows_password());

    h.clock.advance(IDLE);
    assert!(!h.model.note_credential_activity());
    assert_eq!(h.model.credential_access(), CredentialAccessState::Locked);
    let editor = h.model.credential_editor().unwrap();
    assert!(!editor.shows_password());
    assert_eq!(editor.selected_id(), Some(draft_id));
    assert_eq!(requests(&h), 0);

    assert!(!unlock_with(&mut h, AuthOutcome::Cancelled));
    assert_eq!(h.model.credential_access(), CredentialAccessState::Locked);
    assert!(unlock(&mut h));
    assert_eq!(requests(&h), 2);
    h.model.open_credential_editor(&scope);
    assert_eq!(h.model.credential_editor().unwrap().selected_id(), Some(draft_id));
}

#[test]
fn never_mode_overrides_inactivity_without_discarding_the_setting() {
    let mut settings = settings_with(inactivity_only);
    settings.credential_authentication.mode = CredentialAuthenticationMode::Never;
    let mut h = Harness::with_settings(settings.clone());
    assert!(unlock(&mut h));
    h.clock.advance(IDLE);
    assert!(h.model.note_credential_activity());
    assert_eq!(requests(&h), 0);

    settings.credential_authentication.mode = CredentialAuthenticationMode::Events;
    h.model.save_settings(settings);
    h.model.lock_credentials(CredentialAuthenticationEvent::SystemUnlock);
    h.clock.advance(IDLE);
    assert!(unlock(&mut h));
    assert_eq!(requests(&h), 1);
    assert!(h.model.settings().credential_authentication.after_inactivity);
}

#[test]
fn authentication_prompts_follow_events_and_overrides() {
    let mut settings = settings_with(|s| s.credential_authentication.after_opening = false);
    let mut h = Harness::with_settings(settings.clone());

    assert!(unlock(&mut h));
    h.model.lock_credentials(CredentialAuthenticationEvent::ApplicationOpen);
    assert!(unlock(&mut h));
    assert_eq!(requests(&h), 0);

    h.model.lock_credentials(CredentialAuthenticationEvent::SystemUnlock);
    assert!(unlock(&mut h));
    assert!(unlock(&mut h));
    assert_eq!(requests(&h), 1);

    settings.credential_authentication.mode = CredentialAuthenticationMode::Always;
    h.model.save_settings(settings.clone());
    assert!(unlock(&mut h));
    assert!(!unlock_with(&mut h, AuthOutcome::Cancelled));
    assert_eq!(requests(&h), 3);

    settings.credential_authentication.mode = CredentialAuthenticationMode::Never;
    h.model.save_settings(settings.clone());
    h.model.lock_credentials(CredentialAuthenticationEvent::SystemUnlock);
    assert!(unlock(&mut h));
    assert_eq!(requests(&h), 3);

    settings.credential_authentication.mode = CredentialAuthenticationMode::Events;
    h.model.save_settings(settings);
    assert!(unlock(&mut h));
    assert_eq!(requests(&h), 4);
    assert!(!h.model.settings().credential_authentication.after_opening);
    assert!(h.model.settings().credential_authentication.after_system_unlock);
}

#[test]
fn blocking_access_during_window_lookup_cancels_credential_input() {
    let mut h = Harness::with(mac_settings(), vec![session_without_window()]);
    let scope = scope(&h);
    let mut rec = record("Учётная запись", "sample-password");
    rec.types_login = false;
    seed(&mut h, std::slice::from_ref(&rec), &scope);
    assert!(unlock(&mut h));
    h.model.send_credential(rec.id, h.chat_id(), &scope);
    h.pump();
    assert!(h.model.is_typing());
    assert_eq!(h.fakes.windows.title_requests(), vec![session_without_window()]);
    h.model.lock_credentials(CredentialAuthenticationEvent::SystemUnlock);
    h.fakes.windows.open(vec![session()]);
    h.pump();
    h.fakes.windows.finish_title_lookup(Ok(WINDOW));
    h.pump();
    assert!(!h.model.is_typing());
    assert!(h.fakes.typist.requests().is_empty());
}

#[test]
fn access_is_requested_once_and_lock_conceals_fields_without_discarding_edits() {
    let mut h = Harness::new();
    let scope = scope(&h);
    let rec = Credential {
        name: "Учётная запись".into(),
        login: "test-login".into(),
        password: "test-password".into(),
        ..Credential::default()
    };
    seed(&mut h, &[rec], &scope);
    assert_eq!(h.model.credential_choices(&scope), None);
    assert_eq!(h.model.error(), Some(&ModelError::Credential(CredentialError::Locked)));

    assert!(unlock(&mut h));
    assert!(unlock(&mut h));
    assert_eq!(requests(&h), 1);
    h.model.open_credential_editor(&scope);
    let editor = h.model.credential_editor().unwrap();
    assert!(!editor.shows_login() && !editor.shows_password());
    h.model.set_credential_revealed(CredentialField::Login, true);
    assert!(!h.model.credential_editor().unwrap().shows_password());
    h.model.set_credential_revealed(CredentialField::Password, true);
    let mut draft = h.model.credential_editor().unwrap().selected_record().unwrap().clone();
    draft.password = "edited-test-password".into();
    h.model.update_credential(draft);
    h.model.lock_credentials(CredentialAuthenticationEvent::SystemUnlock);
    assert_eq!(h.model.credential_access(), CredentialAccessState::Locked);
    let editor = h.model.credential_editor().unwrap();
    assert!(!editor.shows_login() && !editor.shows_password());
    assert!(unlock(&mut h));
    assert_eq!(requests(&h), 2);
    h.model.open_credential_editor(&scope);
    let editor = h.model.credential_editor().unwrap();
    assert_eq!(editor.selected_record().unwrap().password, "edited-test-password");
    assert_eq!(stored(&mut h, &scope)[0].password, "test-password");
    h.model.close_credential_editor();
    h.model.open_credential_editor(&scope);
    assert_eq!(
        h.model.credential_editor().unwrap().saved_records()[0].password,
        "test-password"
    );
}

#[test]
fn editor_saves_one_record_at_a_time_and_stays_open() {
    let mut h = Harness::new();
    let scope = scope(&h);
    assert!(unlock(&mut h));
    h.model.open_credential_editor(&scope);
    assert!(h.model.credential_editor().unwrap().selected_record().is_none());

    h.model.start_adding_credential();
    let editor = h.model.credential_editor().unwrap();
    assert!(!editor.shows_login() && !editor.shows_password());
    let mut first = editor.selected_record().unwrap().clone();
    first.name = "Первая запись".into();
    first.types_login = false;
    first.password = "demo-one".into();
    h.model.update_credential(first.clone());
    h.model.set_credential_revealed(CredentialField::Password, true);
    h.model.save_credential_selection().unwrap();
    let editor = h.model.credential_editor().unwrap();
    assert!(!editor.is_creating());
    assert!(!editor.shows_password());
    assert_eq!(stored(&mut h, &scope), vec![first.clone()]);

    first.password = "edited-demo-one".into();
    h.model.update_credential(first.clone());
    h.model.set_credential_revealed(CredentialField::Login, true);
    h.model.start_adding_credential();
    assert!(!h.model.credential_editor().unwrap().shows_login());
    let mut second = h.model.credential_editor().unwrap().selected_record().unwrap().clone();
    second.name = "Вторая запись".into();
    second.types_login = false;
    second.password = "demo-two".into();
    h.model.update_credential(second.clone());
    h.model.save_credential_selection().unwrap();
    let passwords: Vec<String> = stored(&mut h, &scope).into_iter().map(|r| r.password).collect();
    assert_eq!(passwords, ["demo-one", "demo-two"]);

    h.model.select_credential(Some(first.id));
    assert_eq!(h.model.credential_editor().unwrap().selected_record(), Some(&first));
    h.model.save_credential_selection().unwrap();
    assert_eq!(stored(&mut h, &scope), vec![first.clone(), second.clone()]);

    h.model.remove_credential(second.id).unwrap();
    assert_eq!(stored(&mut h, &scope), vec![first.clone()]);
    assert_eq!(h.model.credential_editor().unwrap().selected_id(), Some(first.id));

    h.model.start_adding_credential();
    let unsaved = h.model.credential_editor().unwrap().selected_id().unwrap();
    h.model.remove_credential(first.id).unwrap();
    assert!(stored(&mut h, &scope).is_empty());
    assert_eq!(h.model.credential_editor().unwrap().selected_id(), Some(unsaved));
    h.model.remove_credential(unsaved).unwrap();
    let editor = h.model.credential_editor().unwrap();
    assert!(editor.choices().is_empty());
    assert_eq!(editor.selected_id(), None);
}

#[test]
fn send_checks_target_and_only_successful_opted_in_sends_write_history() {
    let mut h = Harness::new();
    let scope = scope(&h);
    let id = h.chat_id();
    let mut rec = record("Демонстрационная запись", "x");
    rec.after_login = CredentialTransition::Tab;
    rec.after_password = CredentialTransition::None;
    seed(&mut h, std::slice::from_ref(&rec), &scope);
    h.model.send_credential(rec.id, id, &scope);
    h.pump();
    assert!(h.fakes.typist.requests().is_empty());
    assert!(unlock(&mut h));

    h.model.send_credential(rec.id, id, &scope);
    h.pump();
    let request = h.fakes.typist.requests().pop().unwrap();
    assert!(request.text.is_empty());
    assert_eq!(
        request.credential_steps,
        Some(vec![TypingStep::Text("x".into()), TypingStep::Return { shift: false }])
    );
    let verify = request.verify_focus.unwrap();
    h.fakes.windows.set_frontmost(Some(session()));
    assert!(verify());
    h.fakes.windows.set_frontmost(Some(SessionWindow::new(
        WINDOWS_APP_CLIENT_ID,
        scope.title.clone(),
        None,
    )));
    assert!(!verify());
    h.finish(TypingOutcome::Finished);
    assert!(h.messages().is_empty());

    rec.records_history = true;
    seed(&mut h, std::slice::from_ref(&rec), &scope);
    h.model.send_credential(rec.id, id, &scope);
    h.pump();
    h.finish(TypingOutcome::Stopped {
        typed: 1,
        reason: StopReason::FocusLost,
    });
    assert!(h.messages().is_empty());
    assert_eq!(
        h.model.error(),
        Some(&ModelError::CredentialInputStopped(StopReason::FocusLost))
    );

    h.model.send_credential(rec.id, id, &scope);
    h.pump();
    h.finish(TypingOutcome::Finished);
    let mark = h.messages().into_iter().next().unwrap();
    assert_eq!(
        mark.text.as_deref(),
        Some("Введены учётные данные «Демонстрационная запись»")
    );
    assert_eq!(mark.source, MessageSource::Credential);
    assert!(!mark.can_reuse_text());
    h.model.resend(mark.id, id);
    h.pump();
    assert_eq!(h.fakes.typist.requests().len(), 3);

    h.fakes.windows.open(vec![]);
    h.pump();
    assert!(h.model.row(id).is_some());
    h.model.delete_chat(id, Some(&scope), Some(1));
    h.pump();
    assert!(h.model.row(id).is_none());
    assert_eq!(h.model.credential_count(&scope), 0);
}

// MARK: Сверх Swift-тестов

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../typer-store/tests/fixtures/0.1.0")
}

/// Записи 0.1.0 (шифрование CryptoKit, ключ из Связки) открываются моделью 0.2.0.
#[test]
fn records_written_by_0_1_0_open_through_the_model() {
    let hex = std::fs::read_to_string(fixtures().join("key.hex")).unwrap();
    let key: [u8; 32] = (0..64)
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect::<Vec<u8>>()
        .try_into()
        .unwrap();
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::copy(fixtures().join("credentials.json"), dir.path().join("credentials.json")).unwrap();
    let s1 = SessionWindow::new(WINDOWS_APP_CLIENT_ID, "Сервер 1", Some(WINDOW));
    let mut store = SettingsStore::open(None);
    assert!(store.update(mac_settings()));
    let mut h = Harness::build(store, vec![s1], dir, |fakes| fakes.secret_keys.set_key(Some(key)));
    let scope = CredentialSession::new(WINDOWS_APP_CLIENT_ID, "Сервер 1");
    assert_eq!(h.model.credential_count(&scope), 2);

    assert!(unlock(&mut h));
    let names: Vec<String> = h
        .model
        .credential_choices(&scope)
        .unwrap()
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert_eq!(names, ["Администратор", "Только пароль"]);
    h.model.open_credential_editor(&scope);
    let first = h.model.credential_editor().unwrap().selected_record().unwrap().clone();
    assert_eq!(
        (first.login.as_str(), first.password.as_str()),
        ("admin", "p@ss word-1")
    );

    // Набор: логин, Enter, пароль, возврат строки.
    h.model.send_credential(first.id, h.chat_id(), &scope);
    h.pump();
    let steps = h.fakes.typist.requests().pop().unwrap().credential_steps.unwrap();
    assert_eq!(steps.first(), Some(&TypingStep::Text("a".into())));
    assert_eq!(steps.last(), Some(&TypingStep::Return { shift: false }));
    h.finish(TypingOutcome::Finished);
    assert_eq!(h.messages().len(), 1);

    // Чаты сессий с записями (обеих, как в файле 0.1.0) не уходят вместе с окнами.
    h.fakes.windows.open(vec![]);
    h.pump();
    let mut titles: Vec<&str> = h.model.rows().iter().map(|r| r.chat.title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Сервер 1", "Чужой"]);
}

#[test]
fn credentials_are_off_when_the_backend_cannot_keep_a_key_or_confirm_access() {
    for tweak in [
        (|f: &mut typer_platform::fakes::Fakes| f.backend.capabilities.secret_key_store = false) as fn(&mut _),
        |f| f.backend.capabilities.user_auth = false,
    ] {
        let mut store = SettingsStore::open(None);
        assert!(store.update(mac_settings()));
        let mut h = Harness::build(store, vec![session()], tempfile::TempDir::new().unwrap(), tweak);
        let scope = scope(&h);
        let id = h.chat_id();
        assert!(!h.model.credentials_available());
        assert_eq!(h.model.credential_access(), CredentialAccessState::Unavailable);
        assert_eq!(h.model.unlock_credentials(), UnlockStart::Unavailable);
        assert_eq!(h.model.credential_choices(&scope), None);
        h.model.open_credential_editor(&scope);
        assert!(h.model.credential_editor().is_none());
        assert_eq!(h.model.save_credential_selection(), Err(CredentialError::Unavailable));
        h.model.send_credential(uuid::Uuid::new_v4(), id, &scope);
        h.model.lock_credentials(CredentialAuthenticationEvent::SystemUnlock);
        h.model.delete_credentials(id, &scope, 0);
        h.model.tick();
        h.pump();
        assert_eq!(h.model.credential_count(&scope), 0);
        assert_eq!(h.model.chat_menu(id).unwrap().credential_count, 0);
        assert_eq!(h.model.error(), None);
        assert!(h.fakes.user_auth.reasons().is_empty());
        assert!(h.fakes.typist.requests().is_empty());
        assert!(h.model.take_ui_requests().is_empty());
    }
}

#[test]
fn auth_reason_comes_from_the_localizer() {
    let mut h = Harness::new();
    assert_eq!(h.model.unlock_credentials(), UnlockStart::Prompting);
    assert_eq!(h.model.credential_access(), CredentialAccessState::Authenticating);
    assert_eq!(h.model.unlock_credentials(), UnlockStart::Busy);
    assert_eq!(h.fakes.user_auth.reasons(), ["Открыть учётные данные RDP Typer"]);
    h.fakes.user_auth.finish(Ok(AuthOutcome::Granted));
    h.pump();
    assert_eq!(h.model.credential_access(), CredentialAccessState::Unlocked);
    assert!(h.model.take_ui_requests().contains(&UiRequest::CredentialAccessGranted));
}

#[test]
fn lock_during_a_prompt_cancels_it_and_ignores_the_late_answer() {
    let mut h = Harness::new();
    assert_eq!(h.model.unlock_credentials(), UnlockStart::Prompting);
    h.model.lock_credentials(CredentialAuthenticationEvent::SystemUnlock);
    assert_eq!(h.fakes.user_auth.cancel_count(), 1);
    h.fakes.user_auth.finish(Ok(AuthOutcome::Granted));
    h.pump();
    assert_eq!(h.model.credential_access(), CredentialAccessState::Locked);
    assert!(h.model.error().is_none());
}

#[test]
fn auth_and_key_failures_are_reported_as_data() {
    let mut h = Harness::new();
    assert_eq!(h.model.unlock_credentials(), UnlockStart::Prompting);
    h.fakes.user_auth.finish(Err(AuthError::Unavailable));
    h.pump();
    assert_eq!(
        h.model.error(),
        Some(&ModelError::Credential(CredentialError::Auth(AuthError::Unavailable)))
    );
    assert_eq!(h.model.credential_access(), CredentialAccessState::Locked);

    h.model.dismiss_error();
    h.fakes.secret_keys.fail_with(Some(SecretKeyError::Denied));
    assert!(!unlock(&mut h));
    assert_eq!(
        h.model.error(),
        Some(&ModelError::Credential(CredentialError::Key(SecretKeyError::Denied)))
    );
    assert_eq!(h.model.credential_access(), CredentialAccessState::Locked);
}

#[test]
fn tick_locks_after_inactivity_but_not_while_typing_a_credential() {
    let mut h = Harness::with_settings(settings_with(inactivity_only));
    let scope = scope(&h);
    let rec = record("Запись", "x");
    seed(&mut h, std::slice::from_ref(&rec), &scope);
    assert!(unlock(&mut h));
    h.model.take_ui_requests();

    h.model.send_credential(rec.id, h.chat_id(), &scope);
    h.pump();
    h.clock.advance(IDLE * 2);
    h.model.tick();
    assert_eq!(h.model.credential_access(), CredentialAccessState::Unlocked);

    // Набор кончился: простой считается заново.
    h.finish(TypingOutcome::Finished);
    h.clock.advance(IDLE - TimeDelta::seconds(1));
    h.model.tick();
    assert_eq!(h.model.credential_access(), CredentialAccessState::Unlocked);
    h.clock.advance(TimeDelta::seconds(1));
    h.model.tick();
    assert_eq!(h.model.credential_access(), CredentialAccessState::Locked);
    assert!(h.model.take_ui_requests().contains(&UiRequest::CredentialAccessLocked));
}

#[test]
fn locking_stops_credential_typing_and_fails_the_focus_check() {
    let mut h = Harness::new();
    let scope = scope(&h);
    let rec = record("Запись", "x");
    seed(&mut h, std::slice::from_ref(&rec), &scope);
    assert!(unlock(&mut h));
    h.model.send_credential(rec.id, h.chat_id(), &scope);
    h.pump();
    let verify = h.fakes.typist.requests().pop().unwrap().verify_focus.unwrap();
    h.fakes.windows.set_frontmost(Some(session()));
    assert!(verify());
    h.model.lock_credentials(CredentialAuthenticationEvent::SystemUnlock);
    assert_eq!(h.fakes.typist.stop_count(), 1);
    assert!(!verify());
}

#[test]
fn editor_belongs_to_one_session_and_closes_with_its_credentials() {
    let mut h = Harness::new();
    let scope = scope(&h);
    let other = CredentialSession::new(WINDOWS_APP_CLIENT_ID, "Другая");
    let id = h.chat_id();
    seed(&mut h, &[record("Запись", "x")], &scope);
    assert!(unlock(&mut h));
    h.model.open_credential_editor(&scope);
    assert!(h.model.take_ui_requests().contains(&UiRequest::OpenCredentialEditor));
    h.model.open_credential_editor(&other);
    assert_eq!(
        h.model.error(),
        Some(&ModelError::Credential(CredentialError::EditorInUse))
    );

    h.model.delete_credentials(id, &scope, 5);
    assert_eq!(h.model.error(), Some(&ModelError::SessionOrCredentialsChanged));
    assert!(h.model.credential_editor().is_some());
    h.model.delete_credentials(id, &scope, 1);
    assert!(h.model.credential_editor().is_none());
    assert!(h.model.take_ui_requests().contains(&UiRequest::CloseCredentialEditor));
    assert_eq!(h.model.credential_count(&scope), 0);
}

#[test]
fn invalid_record_is_reported_to_the_caller_and_not_saved() {
    let mut h = Harness::new();
    let scope = scope(&h);
    assert!(unlock(&mut h));
    h.model.open_credential_editor(&scope);
    h.model.start_adding_credential();
    assert_eq!(
        h.model.save_credential_selection(),
        Err(CredentialError::Validation(
            typer_core::CredentialValidationError::MissingName
        ))
    );
    assert!(stored(&mut h, &scope).is_empty());
    assert_eq!(h.model.error(), None);
}
