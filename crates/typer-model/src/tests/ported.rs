//! Тесты из `AppModelTests.swift` (названия — те же в snake_case).

use std::path::Path;

use typer_core::{
    ChatSettings, ConnectionMethod, DeliveryResult, HotKeyAction, Newline, SessionWindow, TypingStep,
    WINDOWS_APP_CLIENT_ID, WindowRef, typing,
};
use typer_platform::{
    HotKeyError, LaunchError, LoginItem, PermissionState, StopReason, TypingOutcome, TypingProgress, WindowLookupError,
};

use super::{Harness, PID, WINDOW, client, custom_settings, mac_settings, session};
use crate::{BlockReason, ModelError, UiRequest};

fn window_error(error: WindowLookupError) -> ModelError {
    ModelError::Window {
        error,
        title: "Сервер".into(),
    }
}

#[test]
fn start_configures_services() {
    let h = Harness::new();
    assert_eq!(h.fakes.windows.configured(), vec![vec![client()]]);
    assert_eq!(h.fakes.hotkeys.registered(), vec![mac_settings().hot_keys]);
    assert_eq!(h.model.rows().len(), 1);
    assert_eq!(h.model.selected_chat_id(), Some(h.chat_id()));
    // Автозапуск приведён к настройке.
    assert!(h.fakes.login_item.is_enabled());
}

#[test]
fn login_item_error_is_shown_not_thrown() {
    let mut settings = mac_settings();
    settings.launch_at_login = false;
    let mut h = Harness::with_settings(settings);
    assert!(h.model.login_item_error().is_none());
    h.fakes.login_item.set_fails(true);
    let mut settings = h.model.settings().clone();
    settings.launch_at_login = true;
    h.model.save_settings(settings);
    assert!(h.model.login_item_error().is_some());
}

#[test]
fn failed_settings_save_does_not_change_running_configuration() {
    // Файл настроек — каталог: запись невозможна.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::create_dir(&path).unwrap();
    let mut h = Harness::with_store(typer_store::SettingsStore::open(Some(path)), vec![session()]);
    assert!(h.model.settings().launch_at_login);
    let mut settings = h.model.settings().clone();
    settings.launch_at_login = false;
    h.model.save_settings(settings);
    assert!(h.model.settings().launch_at_login);
    assert!(h.fakes.login_item.is_enabled());
    assert!(h.model.banners().settings_storage_issue.is_some());
}

#[test]
fn send_from_chat_raises_types_and_saves() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.send("привет", false);

    assert_eq!(h.fakes.windows.raised(), vec![WINDOW]);
    let request = h.fakes.typist.requests().remove(0);
    assert_eq!(request.text, "привет");
    assert_eq!(request.target_process, Some(PID));
    assert_eq!(request.client, client());
    assert!(request.switch_keyboard_mode);
    assert!(!request.wait_for_modifier_release);
    let verify = request.verify_focus.unwrap();
    h.fakes.windows.set_frontmost(Some(session()));
    assert!(verify());
    h.fakes.windows.set_frontmost(Some(SessionWindow::new(
        WINDOWS_APP_CLIENT_ID,
        "Сервер",
        Some(WindowRef(8)),
    )));
    assert!(!verify());
    assert!(h.model.draft(id).is_empty());
    assert!(h.model.is_typing());
    assert!(!h.model.can_send(id));

    h.finish(TypingOutcome::Finished);
    assert!(!h.model.is_typing());
    let messages = h.messages();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].text.as_deref(), Some("привет"));
    assert_eq!(messages[0].length, 6);
    assert_eq!(messages[0].source, typer_core::MessageSource::Field);
    assert_eq!(messages[0].result, DeliveryResult::Finished);
    assert!(h.fakes.status.idle_count() >= 2);
}

#[test]
fn empty_draft_sends_nothing() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.model.send(id, false);
    h.pump();
    assert!(h.fakes.windows.raised().is_empty());
    assert!(h.fakes.typist.requests().is_empty());
}

#[test]
fn secret_send_keeps_only_mark() {
    let mut h = Harness::new();
    h.send("пароль", true);
    h.finish(TypingOutcome::Finished);
    assert_eq!(h.messages()[0].text, None);
    assert_eq!(h.messages()[0].length, 6);
}

#[test]
fn lock_sends_without_saving_and_turns_off() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.model.set_secret_lock(true, id);
    h.send("токен", false);
    assert!(!h.model.is_secret_locked(id));
    h.finish(TypingOutcome::Finished);
    assert!(h.messages()[0].is_secret());
}

#[test]
fn long_text_needs_confirmation() {
    let mut settings = mac_settings();
    settings.confirm_threshold = 5;
    let mut h = Harness::with_settings(settings);
    let id = h.chat_id();
    h.send("1234567890", false);

    let confirmation = h.model.pending_confirmation().cloned().unwrap();
    assert_eq!(confirmation.characters, 10);
    assert!((confirmation.seconds - 0.012).abs() < 1e-9);
    assert_eq!(confirmation.threshold, 5);
    assert!(h.fakes.windows.raised().is_empty());
    assert_eq!(h.opened_main_window(), 0);

    h.model.confirm(confirmation.id);
    h.pump();
    assert!(h.model.pending_confirmation().is_none());
    assert_eq!(h.fakes.windows.raised(), vec![WINDOW]);
    let texts: Vec<_> = h.fakes.typist.requests().into_iter().map(|r| r.text).collect();
    assert_eq!(texts, ["1234567890"]);
    assert!(h.model.draft(id).is_empty());

    h.finish(TypingOutcome::Finished);
    h.model.confirm(confirmation.id);
    h.pump();
    assert_eq!(h.fakes.typist.requests().len(), 1);
}

#[test]
fn declined_long_text_keeps_draft() {
    let mut settings = mac_settings();
    settings.confirm_threshold = 5;
    let mut h = Harness::with_settings(settings);
    let id = h.chat_id();
    h.send("1234567890", false);
    let confirmation = h.model.pending_confirmation().cloned().unwrap();
    h.model.cancel_pending_confirmation(confirmation.id);
    h.model.confirm(confirmation.id);
    h.pump();
    assert!(h.model.pending_confirmation().is_none());
    assert!(h.fakes.windows.raised().is_empty());
    assert!(h.fakes.typist.requests().is_empty());
    assert_eq!(h.model.draft(id), "1234567890");
}

#[test]
fn stale_actions_and_hot_keys_do_not_change_the_current_confirmation() {
    let mut settings = mac_settings();
    settings.confirm_threshold = 5;
    let mut h = Harness::with_settings(settings);
    h.send("первый текст", false);
    let first = h.model.pending_confirmation().cloned().unwrap();
    h.model.cancel_pending_confirmation(first.id);

    h.send("второй текст", false);
    let second = h.model.pending_confirmation().cloned().unwrap();
    h.fakes.windows.set_frontmost(Some(session()));
    h.fakes.clipboard.set_text(Some("текст из буфера"));
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboard);
    h.pump();
    h.model.confirm(first.id);
    h.model.cancel_pending_confirmation(first.id);
    assert_eq!(h.model.pending_confirmation().map(|c| c.id), Some(second.id));
    assert!(h.fakes.typist.requests().is_empty());

    h.model.confirm(second.id);
    h.pump();
    let texts: Vec<_> = h.fakes.typist.requests().into_iter().map(|r| r.text).collect();
    assert_eq!(texts, ["второй текст"]);
}

#[test]
fn failed_raise_keeps_draft() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.fakes.windows.set_raise_fails(true);
    h.send("текст", false);
    assert_eq!(h.model.error(), Some(&window_error(WindowLookupError::FocusFailed)));
    assert!(h.fakes.typist.requests().is_empty());
    assert_eq!(h.model.draft(id), "текст");
    assert!(!h.model.is_typing());
    assert!(h.messages().is_empty());
}

fn session_without_window() -> SessionWindow {
    SessionWindow::new(WINDOWS_APP_CLIENT_ID, "Сервер", None)
}

#[test]
fn first_send_finds_window_after_long_text_confirmation() {
    let mut settings = mac_settings();
    settings.confirm_threshold = 5;
    let mut h = Harness::with(settings, vec![session_without_window()]);
    let id = h.chat_id();
    h.model.set_draft("секрет", id);
    assert!(h.model.can_send(id));
    h.model.send(id, true);
    h.pump();
    assert!(h.fakes.windows.title_requests().is_empty());
    let confirmation = h.model.pending_confirmation().cloned().unwrap();
    h.model.confirm(confirmation.id);
    h.pump();
    assert_eq!(h.fakes.windows.title_requests(), vec![session_without_window()]);
    assert!(h.fakes.typist.requests().is_empty());
    assert_eq!(h.model.draft(id), "секрет");

    h.fakes.windows.open(vec![session()]);
    h.pump();
    h.fakes.windows.finish_title_lookup(Ok(WINDOW));
    h.pump();
    let requests = h.fakes.typist.requests();
    assert_eq!(
        requests.iter().map(|r| r.target_process).collect::<Vec<_>>(),
        [Some(PID)]
    );
    assert_eq!(requests[0].text, "секрет");
    assert!(h.model.draft(id).is_empty());
    h.finish(TypingOutcome::Finished);
    assert_eq!(h.messages().len(), 1);
    assert!(h.messages()[0].is_secret());

    h.fakes.windows.open(vec![]);
    h.pump();
    h.model.set_draft("текст", id);
    h.model.send(id, false);
    h.pump();
    assert!(!h.model.can_send(id));
    assert_eq!(h.model.error(), Some(&ModelError::NotSent(BlockReason::SessionClosed)));
    assert_eq!(h.fakes.windows.title_requests().len(), 1);
}

#[test]
fn failed_first_send_preserves_draft_and_secret_lock() {
    let mut h = Harness::with(mac_settings(), vec![session_without_window()]);
    let id = h.chat_id();
    h.model.set_secret_lock(true, id);
    h.model.set_draft("пароль", id);
    for error in [
        WindowLookupError::Ambiguous,
        WindowLookupError::Unavailable,
        WindowLookupError::FocusFailed,
    ] {
        h.model.send(id, false);
        h.pump();
        h.fakes.windows.finish_title_lookup(Err(error.clone()));
        h.pump();
        assert_eq!(h.model.error(), Some(&window_error(error)));
        assert!(!h.model.is_typing());
        assert_eq!(h.model.draft(id), "пароль");
        assert!(h.model.is_secret_locked(id));
        assert!(h.messages().is_empty());
        assert!(h.fakes.typist.requests().is_empty());
    }
}

#[test]
fn stop_during_first_window_lookup_prevents_typing() {
    let mut h = Harness::with(mac_settings(), vec![session_without_window()]);
    let id = h.chat_id();
    h.send("текст", false);
    h.model.stop();
    h.fakes.windows.open(vec![session()]);
    h.pump();
    h.fakes.windows.finish_title_lookup(Ok(WINDOW));
    h.pump();
    assert!(h.fakes.typist.requests().is_empty());
    assert!(!h.model.is_typing());
    assert_eq!(h.model.draft(id), "текст");
}

#[test]
fn first_send_rejects_a_window_bound_to_another_chat() {
    let mut h = Harness::with(mac_settings(), vec![session_without_window()]);
    let id = h.chat_id();
    h.send("текст", false);
    let other_window = WindowRef(8);
    let other = SessionWindow::new(WINDOWS_APP_CLIENT_ID, "Другая", Some(other_window));
    h.fakes.windows.open(vec![session(), other]);
    h.pump();
    h.fakes.windows.finish_title_lookup(Ok(other_window));
    h.pump();
    assert!(h.fakes.typist.requests().is_empty());
    assert!(h.model.error().is_some());
    assert_eq!(h.model.draft(id), "текст");
}

#[test]
fn navigate_by_title_blocks_overlapping_requests_and_preserves_draft() {
    let mut h = Harness::with(mac_settings(), vec![session_without_window()]);
    let id = h.chat_id();
    h.model.set_draft("черновик", id);
    h.model.show_session_window(id);
    h.model.show_session_window(id);
    h.fakes.clipboard.set_text(Some("буфер"));
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboard);
    h.pump();
    assert_eq!(h.fakes.windows.title_requests(), vec![session_without_window()]);
    assert!(h.fakes.typist.requests().is_empty());
    h.fakes.windows.finish_title_lookup(Err(WindowLookupError::Ambiguous));
    h.pump();
    assert_eq!(h.model.error(), Some(&window_error(WindowLookupError::Ambiguous)));
    assert!(h.model.can_show_session_window(id));

    h.model.show_session_window(id);
    h.fakes.windows.open(vec![session()]);
    h.pump();
    assert!(!h.model.can_send(id));
    h.fakes.windows.finish_title_lookup(Ok(WINDOW));
    h.pump();
    assert!(h.model.can_send(id));
    assert_eq!(h.model.error(), None);
    assert_eq!(h.model.draft(id), "черновик");
    assert!(h.messages().is_empty());
    assert!(h.fakes.typist.requests().is_empty());
}

#[test]
fn blocked_send_explains_why() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.fakes.permissions.set_state(PermissionState {
        accessibility: false,
        input_monitoring: true,
    });
    h.model.request_permissions();
    h.send("текст", false);
    assert!(h.fakes.windows.raised().is_empty());
    assert_eq!(
        h.model.error(),
        Some(&ModelError::NotSent(BlockReason::NoAccessibility))
    );
    assert_eq!(h.model.draft(id), "текст");
}

#[test]
fn show_session_window_raises_without_typing() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.model.show_session_window(id);
    h.pump();
    assert_eq!(h.fakes.windows.raised(), vec![WINDOW]);
    assert!(h.fakes.typist.requests().is_empty());
    assert_eq!(h.model.error(), None);
    h.fakes.windows.set_raise_fails(true);
    h.model.show_session_window(id);
    h.pump();
    assert_eq!(h.model.error(), Some(&window_error(WindowLookupError::FocusFailed)));
}

fn reopened() -> SessionWindow {
    SessionWindow::new(WINDOWS_APP_CLIENT_ID, "Сервер", Some(WindowRef(9)))
}

#[test]
fn opens_closed_chat_from_its_file_and_raises_it_after_connection() {
    let mut h = Harness::new();
    let id = h.chat_id();
    let file = Path::new("/tmp/Test server.RDP");
    h.model.update_connection_file(Some(file), id);
    h.model.set_draft("черновик", id);
    h.fakes.windows.open(vec![]);
    h.pump();
    assert!(!h.model.row(id).unwrap().is_active());
    assert!(h.model.can_open_session(id));

    h.model.open_session(id);
    h.model.open_session(id);
    h.pump();
    assert_eq!(
        h.fakes.launcher.files(),
        vec![(file.to_owned(), WINDOWS_APP_CLIENT_ID.to_owned())]
    );
    assert!(h.model.is_connecting(id));
    h.fakes.launcher.finish(Ok(()));
    h.pump();
    assert!(h.model.is_connecting(id));
    assert!(!h.model.can_send(id));

    h.fakes.windows.open(vec![reopened()]);
    h.pump();
    assert_eq!(h.model.row(id).unwrap().session, Some(reopened()));
    assert!(!h.model.is_connecting(id));
    h.model.open_session(id);
    h.pump();
    assert_eq!(h.fakes.windows.raised(), vec![WindowRef(9)]);
    assert_eq!(h.fakes.launcher.files().len(), 1);
    assert!(h.fakes.typist.requests().is_empty());
    assert_eq!(h.model.draft(id), "черновик");
}

#[test]
fn launches_saved_windows_device_and_protects_against_duplicate_requests() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.model
        .update_connection_method(ConnectionMethod::SavedDevice, Some("Избранный сервер"), id);
    h.fakes.windows.open(vec![]);
    h.pump();
    assert!(!h.model.row(id).unwrap().is_active());
    assert!(h.model.can_open_session(id));
    h.model.open_session(id);
    h.model.open_session(id);
    h.pump();
    assert_eq!(h.fakes.launcher.devices(), ["Избранный сервер"]);
    assert!(h.fakes.launcher.files().is_empty());
    h.fakes.launcher.finish(Ok(()));
    h.pump();
    assert!(h.model.is_connecting(id));
    h.fakes.windows.open(vec![reopened()]);
    h.pump();
    assert!(!h.model.is_connecting(id));
    h.model.open_session(id);
    h.pump();
    assert_eq!(h.fakes.windows.raised(), vec![WindowRef(9)]);
    assert_eq!(h.fakes.launcher.devices().len(), 1);
    assert!(h.fakes.typist.requests().is_empty());
}

#[test]
fn saved_device_can_be_launched_by_title_and_requires_accessibility() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.send("text", false);
    h.finish(TypingOutcome::Finished);
    h.fakes.windows.open(vec![]);
    h.pump();
    h.fakes.permissions.set_state(PermissionState {
        accessibility: false,
        input_monitoring: true,
    });
    h.pump();
    assert!(!h.model.can_open_session(id));
    h.model.open_session(id);
    h.pump();
    assert!(h.fakes.launcher.devices().is_empty());
    assert_eq!(h.model.error(), Some(&ModelError::SavedDeviceNeedsAccessibility));
    h.fakes.permissions.set_state(PermissionState::ALL_GRANTED);
    h.pump();
    h.model.open_session(id);
    h.pump();
    assert_eq!(h.fakes.launcher.devices(), ["Сервер"]);
}

#[test]
fn connection_failure_can_be_retried_and_bindings_are_per_chat() {
    let other = SessionWindow::new(WINDOWS_APP_CLIENT_ID, "Другой сервер", Some(WindowRef(8)));
    let mut h = Harness::with(mac_settings(), vec![session(), other]);
    let id = h.model.rows().iter().find(|r| r.chat.title == "Сервер").unwrap().id();
    let other_id = h
        .model
        .rows()
        .iter()
        .find(|r| r.chat.title == "Другой сервер")
        .unwrap()
        .id();
    h.model.update_connection_file(Some(Path::new("/tmp/example.rdp")), id);
    h.model
        .update_connection_file(Some(Path::new("/tmp/example.txt")), other_id);
    assert_eq!(h.model.error(), Some(&ModelError::NotRdpFile));
    assert_eq!(h.model.row(other_id).unwrap().chat.connection_file_path, None);
    h.fakes.windows.open(vec![]);
    h.pump();
    h.model.open_session(id);
    h.pump();
    let failure = LaunchError::Failed("Файл недоступен".into());
    h.fakes.launcher.finish(Err(failure.clone()));
    h.pump();
    assert_eq!(
        h.model.error(),
        Some(&ModelError::ConnectionFailed {
            title: "Сервер".into(),
            error: failure
        })
    );
    assert!(!h.model.is_connecting(id));
    h.model.open_session(id);
    h.pump();
    assert_eq!(h.fakes.launcher.files().len(), 2);
    h.fakes.launcher.finish(Ok(()));
    h.pump();
    h.model.update_connection_file(None, id);
    assert!(!h.model.is_connecting(id));
    assert!(!h.model.can_open_session(id));
}

#[test]
fn hot_key_in_session_types_with_chat_settings_and_saves() {
    let mut h = Harness::new();
    let id = h.chat_id();
    let custom = custom_settings();
    h.model.update_chat_settings(custom, id);
    h.fakes.windows.set_frontmost(Some(session()));
    h.fakes.clipboard.set_text(Some("из буфера"));
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboard);
    h.pump();

    assert!(h.fakes.windows.raised().is_empty());
    let request = h.fakes.typist.requests().remove(0);
    assert_eq!(request.settings, custom);
    assert_eq!(request.target_process, Some(PID));
    assert!(request.wait_for_modifier_release);
    assert!(request.switch_keyboard_mode);
    let verify = request.verify_focus.unwrap();
    assert!(verify());
    h.fakes.windows.set_frontmost(None);
    assert!(!verify());
    h.finish(TypingOutcome::Finished);
    assert_eq!(h.messages()[0].text.as_deref(), Some("из буфера"));
    assert_eq!(h.messages()[0].source, typer_core::MessageSource::Clipboard);
}

#[test]
fn secret_hot_key_in_session_saves_mark() {
    let mut h = Harness::new();
    h.fakes.windows.set_frontmost(Some(session()));
    h.fakes.clipboard.set_text(Some("секрет"));
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboardSecret);
    h.pump();
    h.finish(TypingOutcome::Finished);
    assert!(h.messages()[0].is_secret());
    assert_eq!(h.messages()[0].source, typer_core::MessageSource::Clipboard);
}

#[test]
fn hot_key_outside_session_uses_defaults() {
    let defaults = ChatSettings {
        delay_ms: 10,
        hold_ms: 5,
        ..ChatSettings::default()
    };
    let mut settings = mac_settings();
    settings.default_chat_settings = defaults;
    let mut h = Harness::with_settings(settings);
    h.fakes.windows.set_frontmost(None);
    h.fakes.clipboard.set_text(Some("куда угодно"));
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboard);
    h.pump();

    let request = h.fakes.typist.requests().remove(0);
    assert_eq!(request.settings, defaults);
    // Как в Swift: без проверки фокуса нажатия идут в общий поток ввода.
    assert_eq!(request.target_process, None);
    assert_eq!(request.client.client_id, "com.apple.TextEdit");
    assert_eq!(request.client.name, "TextEdit");
    assert!(!request.switch_keyboard_mode);
    assert!(request.wait_for_modifier_release);
    assert!(request.verify_focus.is_none());
    h.finish(TypingOutcome::Finished);
    assert!(h.messages().is_empty());
}

#[test]
fn empty_clipboard_types_nothing() {
    let mut h = Harness::new();
    h.fakes.clipboard.set_text(Some(""));
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboard);
    h.pump();
    assert!(h.fakes.typist.requests().is_empty());
}

#[test]
fn long_hot_key_text_asks_in_app_then_raises_session() {
    let mut settings = mac_settings();
    settings.confirm_threshold = 3;
    let mut h = Harness::with_settings(settings);
    h.fakes.windows.set_frontmost(Some(session()));
    h.fakes.clipboard.set_text(Some("длинный"));
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboard);
    h.pump();
    assert_eq!(h.opened_main_window(), 1);
    assert!(h.fakes.typist.requests().is_empty());

    let id = h.model.pending_confirmation().unwrap().id;
    h.model.confirm(id);
    h.pump();
    assert_eq!(h.fakes.windows.raised(), vec![WINDOW]);
    assert_eq!(h.fakes.typist.requests()[0].target_process, Some(PID));
    h.finish(TypingOutcome::Finished);
    assert_eq!(h.messages()[0].text.as_deref(), Some("длинный"));
}

#[test]
fn long_hot_key_text_outside_session_is_not_typed() {
    let mut settings = mac_settings();
    settings.confirm_threshold = 3;
    let mut h = Harness::with_settings(settings);
    h.fakes.clipboard.set_text(Some("длинный"));
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboard);
    h.pump();
    // Вернуть окно после подтверждения нечем — отказ сразу, без вопроса.
    assert!(h.model.pending_confirmation().is_none());
    assert!(h.fakes.typist.requests().is_empty());
    assert_eq!(h.model.error(), Some(&ModelError::NoTargetWindow));
}

#[test]
fn hot_key_ignored_while_typing_or_recording() {
    let mut h = Harness::new();
    h.fakes.clipboard.set_text(Some("раз"));
    h.model.set_recording_hot_key(true);
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboard);
    h.pump();
    assert!(h.fakes.typist.requests().is_empty());
    h.model.set_recording_hot_key(false);
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboard);
    h.pump();
    h.fakes.hotkeys.press(HotKeyAction::TypeClipboard);
    h.pump();
    assert_eq!(h.fakes.typist.requests().len(), 1);
}

#[test]
fn resend_updates_original_message() {
    let mut settings = mac_settings();
    settings.history_limit = 1;
    let mut h = Harness::with_settings(settings);
    let id = h.chat_id();
    h.send("ещё раз", false);
    h.finish(TypingOutcome::Finished);
    let original = h.messages().remove(0);
    assert_eq!(original.send_count(), 1);
    h.model.set_draft("черновик", id);

    h.model.resend(original.id, id);
    h.pump();
    assert_eq!(h.fakes.windows.raised().len(), 2);
    let texts: Vec<_> = h.fakes.typist.requests().into_iter().map(|r| r.text).collect();
    assert_eq!(texts, ["ещё раз", "ещё раз"]);
    h.finish(TypingOutcome::Finished);
    assert_eq!(h.messages().iter().map(|m| m.id).collect::<Vec<_>>(), [original.id]);
    assert_eq!(h.messages()[0].send_count(), 2);

    h.model.resend(original.id, id);
    h.pump();
    h.finish(TypingOutcome::Stopped {
        typed: 2,
        reason: StopReason::UserKey,
    });
    assert_eq!(h.messages().iter().map(|m| m.id).collect::<Vec<_>>(), [original.id]);
    assert_eq!(h.messages()[0].send_count(), 2);
    assert_eq!(
        h.messages()[0].result,
        DeliveryResult::Stopped {
            typed: 2,
            reason: "нажата клавиша".into()
        }
    );
    // Повтор не трогает поле.
    assert_eq!(h.model.draft(id), "черновик");
}

#[test]
fn resume_uses_original_prepared_text_and_allows_another_interruption() {
    let mut h = Harness::new();
    let id = h.chat_id();
    let original_settings = ChatSettings {
        newline: Newline::ShiftEnter,
        strip_indent: true,
        ..ChatSettings::default()
    };
    h.model.update_chat_settings(original_settings, id);
    h.send("  A  B\r\n\tC👩‍💻", false);
    assert_eq!(h.model.progress().map(|p| p.total), Some(7));
    h.finish(TypingOutcome::Stopped {
        typed: 2,
        reason: StopReason::StopRequested,
    });
    let original = h.messages().remove(0);
    assert_eq!(original.stopped_settings, Some(original_settings));
    assert_eq!(original.stopped_length(), 7);

    h.model.update_chat_settings(ChatSettings::default(), id);
    h.model.set_draft("другой черновик", id);
    let review = h.model.resume_review(original.id, id).unwrap();
    assert_eq!(review.text, " B\nC👩‍💻");
    assert_eq!(h.fakes.typist.requests().len(), 1);
    h.model.resume(&review, &review.text);
    h.pump();
    let request = h.fakes.typist.requests().pop().unwrap();
    assert_eq!(request.settings.newline, Newline::ShiftEnter);
    assert!(!request.settings.strip_indent);
    assert_eq!(
        typing::make(&request.text, &request.settings),
        [
            TypingStep::Text(" ".into()),
            TypingStep::Text("B".into()),
            TypingStep::Return { shift: true },
            TypingStep::Text("C".into()),
            TypingStep::Text("👩‍💻".into()),
        ]
    );
    assert_eq!(h.model.draft(id), "другой черновик");
    h.finish(TypingOutcome::Stopped {
        typed: 1,
        reason: StopReason::StopRequested,
    });
    let continuation = h.messages().pop().unwrap();
    assert_ne!(continuation.id, original.id);
    assert_eq!(h.model.resume_review(continuation.id, id).unwrap().text, "B\nC👩‍💻");
}

#[test]
fn resume_rejects_stale_window_and_secret_messages() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.send("abc", false);
    h.finish(TypingOutcome::Stopped {
        typed: 1,
        reason: StopReason::StopRequested,
    });
    let review = h.model.resume_review(h.messages()[0].id, id).unwrap();
    h.fakes.windows.open(vec![reopened()]);
    h.pump();
    h.model.resume(&review, &review.text);
    h.pump();
    assert_eq!(h.fakes.typist.requests().len(), 1);
    assert_eq!(h.model.error(), Some(&ModelError::ResumeStale));

    h.send("secret", true);
    h.finish(TypingOutcome::Stopped {
        typed: 1,
        reason: StopReason::StopRequested,
    });
    let mark = h.messages().pop().unwrap();
    assert_eq!(mark.text, None);
    assert_eq!(mark.stopped_settings, None);
    assert!(h.model.resume_review(mark.id, id).is_none());
}

#[test]
fn older_interrupted_message_allows_manual_review() {
    let mut h = Harness::new();
    let id = h.chat_id();
    let date = h.clock_now();
    let old = typer_core::Message::new(
        date,
        Some("  a".into()),
        3,
        typer_core::MessageSource::Field,
        DeliveryResult::Stopped {
            typed: 2,
            reason: "стоп".into(),
        },
    );
    assert!(h.model.chats.append(old.clone(), id, 3, date));
    h.model.update_chat_settings(
        ChatSettings {
            strip_indent: true,
            ..ChatSettings::default()
        },
        id,
    );
    let review = h.model.resume_review(old.id, id).unwrap();
    assert_eq!(review.message.stopped_settings, None);
    assert!(review.text.is_empty());
    assert!(h.fakes.typist.requests().is_empty());
    h.model.resume(&review, "a");
    h.pump();
    assert_eq!(h.fakes.typist.requests().last().unwrap().text, "a");
}

#[test]
fn history_actions() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.send("в поле", false);
    h.finish(TypingOutcome::Finished);
    let message_id = h.messages()[0].id;
    h.model.insert_into_field(message_id, id);
    assert_eq!(h.model.draft(id), "в поле");
    h.model.copy(message_id, id);
    assert!(
        h.model
            .take_ui_requests()
            .contains(&UiRequest::CopyToClipboard("в поле".into()))
    );
    h.model.delete_message(message_id, id);
    assert!(h.messages().is_empty());
}

fn send_texts(h: &mut Harness, texts: &[&str]) {
    for text in texts {
        h.send(text, false);
        h.finish(TypingOutcome::Finished);
    }
}

fn message_texts(h: &Harness) -> Vec<String> {
    h.messages().into_iter().filter_map(|m| m.text).collect()
}

#[test]
fn history_is_trimmed_to_limit() {
    let mut settings = mac_settings();
    settings.history_limit = 2;
    let mut h = Harness::with_settings(settings);
    send_texts(&mut h, &["1", "2", "3"]);
    assert_eq!(message_texts(&h), ["2", "3"]);
}

#[test]
fn pinning_changes_visible_history_and_unpinning_restores_limit() {
    let mut settings = mac_settings();
    settings.history_limit = 1;
    let mut h = Harness::with_settings(settings);
    let id = h.chat_id();
    send_texts(&mut h, &["закрепить"]);
    let pinned_id = h.messages()[0].id;
    h.model.set_message_pinned(true, pinned_id, id);
    assert!(h.messages()[0].is_pinned());

    send_texts(&mut h, &["2", "3"]);
    assert_eq!(message_texts(&h), ["закрепить", "3"]);
    h.model.set_message_pinned(false, pinned_id, id);
    assert_eq!(message_texts(&h), ["3"]);
}

#[test]
fn rows_follow_window_changes() {
    let mut h = Harness::new();
    let second = SessionWindow::new(WINDOWS_APP_CLIENT_ID, "Второй", Some(WindowRef(8)));
    h.fakes.windows.open(vec![session(), second.clone()]);
    h.pump();
    let titles: std::collections::HashSet<_> = h.model.rows().iter().map(|r| r.chat.title.clone()).collect();
    assert_eq!(titles, ["Сервер".to_owned(), "Второй".to_owned()].into_iter().collect());

    let second_id = h
        .model
        .rows()
        .iter()
        .find(|r| r.session.as_ref() == Some(&second))
        .unwrap()
        .id();
    h.model.select(Some(second_id));
    h.fakes.windows.open(vec![session()]);
    h.pump();
    // Чат закрытого окна без истории удалён, выбор перешёл на оставшийся.
    let titles: Vec<_> = h.model.rows().iter().map(|r| r.chat.title.clone()).collect();
    assert_eq!(titles, ["Сервер"]);
    assert_eq!(h.model.selected_chat_id(), Some(h.model.rows()[0].id()));
}

#[test]
fn stop_from_status_bar() {
    let mut h = Harness::new();
    h.fakes.status.press_stop();
    h.pump();
    assert_eq!(h.fakes.typist.stop_count(), 1);
}

#[test]
fn progress_is_shown() {
    let mut h = Harness::new();
    h.send("абв", false);
    h.fakes.typist.report(2, 3);
    h.pump();
    assert_eq!(h.model.progress(), Some(TypingProgress { typed: 2, total: 3 }));
    assert_eq!(h.fakes.status.progress().last(), Some(&(2, 3)));
    h.finish(TypingOutcome::Finished);
    assert_eq!(h.model.progress(), None);
}

#[test]
fn save_settings_reconfigures() {
    let mut h = Harness::new();
    let mut settings = h.model.settings().clone();
    settings.clients.push(typer_core::RdpClient {
        client_id: "x.y".into(),
        name: "Другой".into(),
        service_window_titles: vec![],
        has_keyboard_modes: false,
    });
    settings.hot_keys.type_clipboard.key = "X".into();
    h.fakes
        .hotkeys
        .set_errors(vec![(HotKeyAction::TypeClipboard, HotKeyError::Occupied)]);
    h.model.save_settings(settings.clone());
    assert_eq!(h.model.settings(), &settings);
    assert_eq!(h.fakes.windows.configured().last(), Some(&settings.clients));
    assert_eq!(h.fakes.hotkeys.registered().len(), 2);
    assert_eq!(
        h.model.hot_key_errors(),
        [(HotKeyAction::TypeClipboard, HotKeyError::Occupied)]
    );
}

#[test]
fn cleared_chat_stays_unselected_when_sessions_refresh() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.model.set_draft("черновик", id);
    h.model.clear_chat_selection();
    h.fakes.windows.open(vec![session()]);
    h.pump();
    assert!(h.model.selected_row().is_none());
    assert_eq!(h.model.draft(id), "черновик");

    h.model.select(Some(id));
    assert_eq!(h.model.selected_row().map(typer_core::ChatRow::id), Some(id));
}
