//! Модель со службами-фейками: порт `AppModelTests.swift` и проверки сверх него.
//!
//! Фейки завершают колбэки сразу, а модель получает их результат событием, поэтому
//! после каждого действия тест зовёт `pump()`.
#![allow(clippy::assert_is_empty)]

mod credentials;
mod extra;
mod ported;

use std::sync::Arc;

use chrono::{TimeZone, Utc};
use typer_core::{
    ChatSettings, GlobalSettings, Message, Platform, RdpClient, SessionWindow, WINDOWS_APP_CLIENT_ID, WindowRef,
};
use typer_platform::fakes::Fakes;
use typer_store::{ChatStore, SettingsStore};
use uuid::Uuid;

use crate::{AppModel, EventQueue, ManualClock, StartOptions, UiRequest};

pub const WINDOW: WindowRef = WindowRef(7);
pub const PID: u32 = 42;

pub fn client() -> RdpClient {
    RdpClient::windows_app()
}

pub fn session() -> SessionWindow {
    SessionWindow::new(WINDOWS_APP_CLIENT_ID, "Сервер", Some(WINDOW))
}

/// Настройки, не зависящие от ОС, на которой идут тесты.
pub fn mac_settings() -> GlobalSettings {
    GlobalSettings::defaults_for(Platform::MacOs)
}

pub struct Harness {
    pub fakes: Fakes,
    pub queue: EventQueue,
    pub clock: Arc<ManualClock>,
    pub model: AppModel,
    /// Папка данных живёт, пока живёт модель: в ней файл учётных данных.
    _dir: tempfile::TempDir,
    opened_main: usize,
}

impl Harness {
    pub fn new() -> Self {
        Self::with(mac_settings(), vec![session()])
    }

    pub fn with_settings(settings: GlobalSettings) -> Self {
        Self::with(settings, vec![session()])
    }

    pub fn with(settings: GlobalSettings, sessions: Vec<SessionWindow>) -> Self {
        let mut store = SettingsStore::open(None);
        assert!(store.update(settings));
        Self::with_store(store, sessions)
    }

    pub fn with_store(settings: SettingsStore, sessions: Vec<SessionWindow>) -> Self {
        Self::build(settings, sessions, tempfile::TempDir::new().unwrap(), |_| {})
    }

    /// `tweak` меняет фейки до запуска модели (например, выключает возможности).
    /// `dir` — папка данных (в ней может лежать готовый `credentials.json`).
    pub fn build(
        settings: SettingsStore,
        sessions: Vec<SessionWindow>,
        dir: tempfile::TempDir,
        tweak: impl FnOnce(&mut Fakes),
    ) -> Self {
        let mut fakes = Fakes::new();
        tweak(&mut fakes);
        fakes.windows.open(sessions);
        fakes.windows.set_process(WINDOW, PID);
        fakes.windows.set_frontmost_application(Some(typer_platform::AppInfo {
            process: 99,
            client_id: "com.apple.TextEdit".into(),
            name: "TextEdit".into(),
        }));
        let queue = EventQueue::new();
        let clock = Arc::new(ManualClock::new(Utc.timestamp_opt(1_800_000_000, 0).unwrap()));
        let options = StartOptions {
            clock: clock.clone(),
            credentials_file: Some(dir.path().join("credentials.json")),
            ..StartOptions::default()
        };
        let model = AppModel::with_stores(
            ChatStore::open(None),
            settings,
            fakes.backend.clone(),
            queue.sink(),
            options,
        );
        let mut harness = Self {
            fakes,
            queue,
            clock,
            model,
            _dir: dir,
            opened_main: 0,
        };
        harness.pump();
        harness
    }

    /// Применяет накопленные события бэкенда.
    pub fn pump(&mut self) {
        while let Some(event) = self.queue.pop() {
            self.model.handle(event);
        }
    }

    pub fn chat_id(&self) -> Uuid {
        self.model.rows()[0].id()
    }

    pub fn messages(&self) -> Vec<Message> {
        self.model
            .row(self.chat_id())
            .map_or_default(|r| r.chat.messages.clone())
    }

    /// Сколько раз модель просила показать главное окно (накопительно).
    pub fn opened_main_window(&mut self) -> usize {
        self.opened_main += self
            .model
            .take_ui_requests()
            .iter()
            .filter(|r| **r == UiRequest::OpenMainWindow)
            .count();
        self.opened_main
    }

    /// Ввод текста в чат и отправка.
    pub fn send(&mut self, text: &str, secret: bool) {
        let id = self.chat_id();
        self.model.set_draft(text, id);
        self.model.send(id, secret);
        self.pump();
    }

    pub fn finish(&mut self, outcome: typer_platform::TypingOutcome) {
        self.fakes.typist.finish(outcome);
        self.pump();
    }
}

pub fn custom_settings() -> ChatSettings {
    ChatSettings {
        newline: typer_core::Newline::ShiftEnter,
        strip_indent: true,
        delay_ms: 3,
        hold_ms: 2,
    }
}

impl Harness {
    pub fn clock_now(&self) -> typer_core::Date {
        use crate::Clock;
        self.clock.now()
    }
}
