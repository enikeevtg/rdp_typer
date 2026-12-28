//! Проверки сверх Swift-тестов: новые данные для экранов, `tick`, запуск с диском.

use chrono::{FixedOffset, TimeDelta};
use typer_core::{CredentialSession, SessionWindow, WINDOWS_APP_CLIENT_ID, WindowRef};
use typer_platform::TypingOutcome;

use super::{Harness, mac_settings, session};
use crate::{
    AppModel, EventQueue, ModelError, PinnedPreview, SidebarEmpty, SidebarFilter, StartOptions, StartupIssue,
    TypingBanner, WindowStatus,
};

#[test]
fn connection_wait_expires_on_tick() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.model
        .update_connection_file(Some(std::path::Path::new("/tmp/a.rdp")), id);
    h.fakes.windows.open(vec![]);
    h.pump();
    h.model.open_session(id);
    h.fakes.launcher.finish(Ok(()));
    h.pump();
    assert_eq!(h.model.header(id).unwrap().status, WindowStatus::Connecting);
    h.clock.advance(TimeDelta::seconds(59));
    h.model.tick();
    assert!(h.model.is_connecting(id));
    h.clock.advance(TimeDelta::seconds(2));
    h.model.tick();
    assert!(!h.model.is_connecting(id));
    assert_eq!(
        h.model.error(),
        Some(&ModelError::WindowNotAppeared {
            title: "Сервер".into()
        })
    );
}

#[test]
fn stale_events_are_ignored() {
    let mut h = Harness::new();
    h.send("a", false);
    let stale = crate::ModelEvent::TypingFinished {
        op: crate::OpId(9999),
        outcome: TypingOutcome::Finished,
    };
    h.model.handle(stale);
    assert!(h.model.is_typing());
    h.finish(TypingOutcome::Finished);
    assert!(!h.model.is_typing());
}

#[test]
fn banners_follow_typing_and_permissions() {
    let mut h = Harness::new();
    assert_eq!(h.model.banners().typing, None);
    h.send("абв", false);
    assert_eq!(
        h.model.banners().typing,
        Some(TypingBanner::Progress(typer_platform::TypingProgress {
            typed: 0,
            total: 3
        }))
    );
    h.finish(TypingOutcome::Failed(typer_platform::TypingError::PermissionDenied));
    let banners = h.model.banners();
    assert_eq!(banners.typing, None);
    assert_eq!(
        banners.error,
        Some(ModelError::TypingFailed(typer_platform::TypingError::PermissionDenied))
    );
    assert!(matches!(
        &h.messages()[0].result,
        typer_core::DeliveryResult::Failed(text) if text.contains("Универсальный доступ")
    ));
    h.model.dismiss_error();
    assert_eq!(h.model.banners().error, None);
}

#[test]
fn sidebar_filter_and_selection() {
    let mut h = Harness::new();
    let other = SessionWindow::new(WINDOWS_APP_CLIENT_ID, "Второй", Some(WindowRef(8)));
    h.fakes.windows.open(vec![session(), other.clone()]);
    h.pump();
    send_to(&mut h, "Сервер");
    h.fakes.windows.open(vec![other]);
    h.pump();
    assert_eq!(h.model.sidebar().rows.len(), 2);

    h.model.set_filter(SidebarFilter::Closed);
    let sidebar = h.model.sidebar();
    assert_eq!(
        sidebar.rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["Сервер"]
    );
    assert_eq!(sidebar.rows[0].status, WindowStatus::Closed);
    // Выбранный чат скрыт фильтром — выбран видимый.
    assert_eq!(
        h.model.selected_row().map(|r| r.chat.title.clone()).as_deref(),
        Some("Сервер")
    );

    h.model.set_filter(SidebarFilter::Open);
    assert_eq!(
        h.model.selected_row().map(|r| r.chat.title.clone()).as_deref(),
        Some("Второй")
    );
    h.fakes.windows.open(vec![]);
    h.pump();
    assert_eq!(
        h.model.sidebar().empty,
        Some(SidebarEmpty::NoOpen {
            client_names: vec!["Windows App".into()]
        })
    );
    h.model.set_sidebar_width(1000.0);
    assert_eq!(h.model.ui_prefs().sidebar_width, 400.0);
}

fn send_to(h: &mut Harness, title: &str) {
    let id = h.model.rows().iter().find(|r| r.chat.title == title).unwrap().id();
    h.model.set_draft("x", id);
    h.model.send(id, false);
    h.pump();
    h.fakes.typist.finish(TypingOutcome::Finished);
    h.pump();
}

#[test]
fn pinned_panel_shows_newest_first_and_cycles() {
    let mut settings = mac_settings();
    settings.history_limit = 10;
    let mut h = Harness::with_settings(settings);
    let id = h.chat_id();
    for text in ["один", "два  \n три", "три"] {
        h.send(text, false);
        h.finish(TypingOutcome::Finished);
        h.clock.advance(TimeDelta::seconds(1));
    }
    let ids: Vec<_> = h.messages().iter().map(|m| m.id).collect();
    h.model.set_message_pinned(true, ids[0], id);
    h.model.set_message_pinned(true, ids[1], id);
    let panel = h.model.pinned_panel(id).unwrap();
    // Новые первыми: сначала второе сообщение, затем первое.
    assert_eq!(
        panel.items.iter().map(|i| i.message_id).collect::<Vec<_>>(),
        [ids[1], ids[0]]
    );
    assert_eq!(panel.items[0].preview, PinnedPreview::Text("два три".into()));
    assert_eq!(panel.shown, 0);
    assert_eq!(h.model.jump_to_shown_pinned(id), Some(ids[1]));
    assert_eq!(h.model.pinned_panel(id).unwrap().shown, 1);
    assert_eq!(h.model.jump_to_shown_pinned(id), Some(ids[0]));
    assert_eq!(h.model.pinned_panel(id).unwrap().shown, 0);
}

#[test]
fn history_view_marks_days_and_actions() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.send("a", false);
    h.finish(TypingOutcome::Finished);
    h.clock.advance(TimeDelta::hours(1));
    h.send("b", true);
    h.finish(TypingOutcome::Stopped {
        typed: 0,
        reason: typer_platform::StopReason::StopRequested,
    });
    h.clock.advance(TimeDelta::days(1));
    h.send("c", false);
    h.finish(TypingOutcome::Stopped {
        typed: 0,
        reason: typer_platform::StopReason::StopRequested,
    });
    let view = h.model.history(id, FixedOffset::east_opt(0).unwrap()).unwrap();
    let days: Vec<_> = view.items.iter().map(|i| i.starts_day).collect();
    assert_eq!(days, [true, false, true]);
    assert!(view.items[0].actions.reusable && !view.items[0].actions.resumable);
    // Без сохранения: нет текста, нечего повторять и продолжать.
    assert!(!view.items[1].actions.reusable && !view.items[1].actions.resumable);
    assert!(view.items[2].actions.resumable && view.items[2].actions.can_send);
    assert!(view.pinned.is_none());
}

#[test]
fn delete_chat_checks_expected_session_and_forgets_draft() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.send("a", false);
    h.finish(TypingOutcome::Finished);
    h.model.set_draft("черновик", id);
    let wrong = CredentialSession::new(WINDOWS_APP_CLIENT_ID, "Другой");
    h.model.delete_chat(id, Some(&wrong), None);
    assert_eq!(h.model.error(), Some(&ModelError::SessionOrCredentialsChanged));
    assert_eq!(h.model.draft(id), "черновик");

    h.model.clear_history(id, &wrong);
    assert_eq!(h.model.error(), Some(&ModelError::SessionChanged));
    let right = CredentialSession::new(WINDOWS_APP_CLIENT_ID, "Сервер");
    h.model.clear_history(id, &right);
    assert!(h.messages().is_empty());

    h.fakes.windows.open(vec![]);
    h.pump();
    // Пустой неактивный чат после очистки остаётся до срока хранения, удаление убирает его.
    h.model.delete_chat(id, Some(&right), Some(0));
    assert!(h.model.row(id).is_none());
    assert!(h.model.draft(id).is_empty());
}

#[test]
fn indent_toggle_and_input_view() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.model.set_draft("👩‍💻a", id);
    let input = h.model.input(id).unwrap();
    assert_eq!(input.characters, 2);
    assert!(input.indent_enabled && input.block.is_none() && !input.sending_locked);
    h.model.toggle_indent(id);
    assert!(!h.model.input(id).unwrap().indent_enabled);
}

#[test]
fn start_reports_failed_migration_and_works_in_memory() {
    let dir = tempfile::tempdir().unwrap();
    // Файл 0.1.0 (массив), который не разобрать: перенос не удаётся.
    std::fs::write(dir.path().join("chats.json"), "[1]").unwrap();
    let fakes = typer_platform::fakes::Fakes::new();
    let queue = EventQueue::new();
    let model = AppModel::start(dir.path(), fakes.backend.clone(), queue.sink(), StartOptions::default());
    assert!(matches!(model.startup_issues(), [StartupIssue::MigrationFailed { .. }]));
    assert_eq!(model.banners().startup.len(), 1);
    // Файл не тронут.
    assert_eq!(std::fs::read_to_string(dir.path().join("chats.json")).unwrap(), "[1]");
}

#[test]
fn start_opens_stores_in_the_directory() {
    let dir = tempfile::tempdir().unwrap();
    let fakes = typer_platform::fakes::Fakes::new();
    let queue = EventQueue::new();
    let mut model = AppModel::start(dir.path(), fakes.backend.clone(), queue.sink(), StartOptions::default());
    assert!(model.startup_issues().is_empty());
    let mut settings = model.settings().clone();
    settings.history_limit = 5;
    model.save_settings(settings);
    assert!(dir.path().join("settings.json").exists());
}

#[test]
fn apply_settings_edit_keeps_invalid_parts() {
    let mut h = Harness::new();
    let mut draft = h.model.settings().clone();
    draft.history_limit = 3;
    draft.hot_keys.type_clipboard_secret = draft.hot_keys.type_clipboard.clone();
    draft.clients[0].client_id.clear();
    h.model.apply_settings_edit(draft, true);
    assert_eq!(h.model.settings().history_limit, 3);
    assert_ne!(
        h.model.settings().hot_keys.type_clipboard_secret,
        h.model.settings().hot_keys.type_clipboard
    );
    assert_eq!(h.model.settings().clients, vec![crate::tests::client()]);
}

#[test]
fn hot_key_outside_session_without_frontmost_application_is_an_error() {
    let mut h = Harness::new();
    h.fakes.windows.set_frontmost_application(None);
    h.fakes.clipboard.set_text(Some("текст"));
    h.fakes.hotkeys.press(typer_core::HotKeyAction::TypeClipboard);
    h.pump();
    assert!(h.fakes.typist.requests().is_empty());
    assert_eq!(h.model.error(), Some(&ModelError::NoFrontApplication));
}

#[test]
fn window_error_opens_main_window_only_when_the_client_is_in_front() {
    let mut h = Harness::new();
    let id = h.chat_id();
    h.fakes.windows.set_raise_fails(true);
    h.model.show_session_window(id);
    h.pump();
    assert_eq!(h.opened_main_window(), 0);
    h.fakes.windows.set_frontmost_application(Some(typer_platform::AppInfo {
        process: 5,
        client_id: WINDOWS_APP_CLIENT_ID.into(),
        name: "Windows App".into(),
    }));
    h.model.show_session_window(id);
    h.pump();
    assert_eq!(h.opened_main_window(), 1);
}

#[test]
fn running_applications_exclude_configured_clients() {
    let h = Harness::new();
    let app = |id: &str| typer_platform::AppInfo {
        process: 1,
        client_id: id.into(),
        name: id.into(),
    };
    h.fakes
        .windows
        .set_running_applications(vec![app(WINDOWS_APP_CLIENT_ID), app("a.b"), app("c.d")]);
    let ids: Vec<_> = h
        .model
        .running_applications()
        .into_iter()
        .map(|a| a.client_id)
        .collect();
    assert_eq!(ids, ["a.b", "c.d"]);
}

#[test]
fn ui_prefs_persist_in_ui_json() {
    let dir = tempfile::tempdir().unwrap();
    let start = |dir: &std::path::Path| {
        let fakes = typer_platform::fakes::Fakes::new();
        AppModel::start(
            dir,
            fakes.backend.clone(),
            EventQueue::new().sink(),
            StartOptions::default(),
        )
    };
    let mut model = start(dir.path());
    assert_eq!(model.ui_prefs().filter, SidebarFilter::All);
    model.set_filter(SidebarFilter::Closed);
    model.set_sidebar_collapsed(true);
    model.set_sidebar_width(300.0);
    drop(model);
    let model = start(dir.path());
    let prefs = model.ui_prefs();
    assert_eq!(prefs.filter, SidebarFilter::Closed);
    assert!(prefs.sidebar_collapsed);
    assert_eq!(prefs.sidebar_width, 300.0);

    // Битый файл не мешает запуску.
    std::fs::write(dir.path().join("ui.json"), "не json").unwrap();
    assert_eq!(start(dir.path()).ui_prefs(), crate::UiPrefs::default());
}
