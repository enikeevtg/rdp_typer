//! События из потоков бэкенда в модель и запросы модели к приложению.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use typer_core::{HotKeyAction, WindowRef};
use typer_platform::{AuthError, AuthOutcome, LaunchError, TypingOutcome, TypingProgress, WindowLookupError};

/// Номер долгой операции. Событие с чужим номером устарело и игнорируется.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OpId(pub u64);

/// Всё, что бэкенд сообщает модели. Колбэки бэкенда только создают события и
/// отдают их в [`EventSink`]; менять модель из них нельзя.
#[derive(Debug, Clone)]
pub enum ModelEvent {
    /// Список окон сессий изменился.
    SessionsChanged,
    PermissionsChanged,
    /// Нажато глобальное сочетание.
    HotKey(HotKeyAction),
    /// Пункты меню значка в трее.
    StatusOpenWindow,
    StatusOpenSettings,
    StatusStop,
    TypingProgress {
        op: OpId,
        progress: TypingProgress,
    },
    TypingFinished {
        op: OpId,
        outcome: TypingOutcome,
    },
    /// Окно поднято (или нет): итог `WindowService::raise_session`.
    WindowRaised {
        op: OpId,
        result: Result<WindowRef, WindowLookupError>,
    },
    /// Итог запуска подключения.
    LaunchFinished {
        op: OpId,
        result: Result<(), LaunchError>,
    },
    /// Итог запроса подтверждения доступа к учётным данным.
    CredentialAuthFinished {
        op: OpId,
        result: Result<AuthOutcome, AuthError>,
    },
}

/// Куда колбэки бэкенда кладут события. Вызывается на любом потоке.
pub type EventSink = Arc<dyn Fn(ModelEvent) + Send + Sync + 'static>;

/// Очередь событий: готовый приёмник для приложения и тестов.
/// `sink()` отдаётся модели, `drain()` забирает накопленное на главном потоке.
#[derive(Clone, Default)]
pub struct EventQueue(Arc<Mutex<VecDeque<ModelEvent>>>);

impl EventQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sink(&self) -> EventSink {
        let queue = self.0.clone();
        Arc::new(move |event| {
            queue
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push_back(event);
        })
    }

    /// Забирает все события по порядку. Пусто — `None`.
    pub fn pop(&self) -> Option<ModelEvent> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop_front()
    }

    pub fn is_empty(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
    }
}

/// Что модель просит сделать приложение. Забирается `AppModel::take_ui_requests`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum UiRequest {
    OpenMainWindow,
    OpenSettings,
    /// Положить текст в буфер обмена (трейт `Clipboard` только читает).
    CopyToClipboard(String),
    /// Доступ к учётным данным открыт после запроса подтверждения: показать меню записей.
    CredentialAccessGranted,
    /// Доступ закрыт (кнопка, экран, простой): спрятать меню, сбросить отмену правок.
    CredentialAccessLocked,
    /// Показать окно редактора (`AppModel::credential_editor`).
    OpenCredentialEditor,
    /// Закрыть окно редактора: его сессия удалена.
    CloseCredentialEditor,
}
