//! `ModelHost`: сущность GPUI, которой принадлежат `AppModel` и язык интерфейса.
//!
//! Экраны держат `Entity<ModelHost>` и работают с ней так:
//!
//! - читают: `host.read(cx).model().sidebar()`, `host.read(cx).i18n().tr("key")`;
//! - меняют: `host.update(cx, |h, cx| h.act(cx, |m| m.select(Some(id))))`.
//!   `act` после действия забирает запросы модели (окна, буфер обмена) и
//!   зовёт `cx.notify()`, так что экраны, подписанные через
//!   [`crate::ui::observe_host`], перерисуются сами.
//!
//! События бэкенда и такт модели идут внутри: сюда их не нужно вызывать.

use std::sync::Arc;

use gpui::{App, AppContext as _, ClipboardItem, Context, Entity, WeakEntity};
use tempfile::TempDir;
use typer_core::CredentialAuthenticationEvent;
use typer_model::{AppModel, EventSink, ModelEvent, StartOptions, TICK_INTERVAL, UiRequest};
use uuid::Uuid;

use crate::i18n::{FluentLocalizer, I18n};
use crate::launch::Launch;
use crate::windows;

/// Кнопка с ключом: чат и место (строка колонки или шапка чата).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeySlot {
    pub chat_id: Uuid,
    pub place: KeyPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyPlace {
    Sidebar,
    Header,
}

/// Что приходит в задачу на главном потоке из колбэков ОС.
enum Incoming {
    Event(ModelEvent),
    /// Экран заблокирован или сменился пользователь.
    SessionLocked,
}

pub struct ModelHost {
    model: AppModel,
    i18n: I18n,
    /// Кнопка, ждущая ответа на запрос подтверждения: после него ей показать меню.
    menu_wanted: Option<KeySlot>,
    /// Подтверждение пришло: кнопке показать меню (забирает сама кнопка).
    menu_grant: Option<KeySlot>,
    /// Временная папка демо живёт, пока живёт хозяин.
    _temp: Option<TempDir>,
}

impl ModelHost {
    /// Запускает модель и фоновые задачи (события бэкенда, такт).
    pub fn new(launch: Launch, i18n: I18n, cx: &mut App) -> Entity<Self> {
        // Колбэки бэкенда зовутся на любых потоках, в том числе во время `start`:
        // событие ложится в канал, а задача на главном потоке его разбирает.
        let (tx, rx) = async_channel::unbounded::<Incoming>();
        let lock_tx = tx.clone();
        let sink: EventSink = Arc::new(move |event| {
            // Канал не ограничен, ошибка только после закрытия приёмника.
            let _ = tx.try_send(Incoming::Event(event));
        });
        let options = StartOptions {
            status_labels: i18n.status_labels(),
            localizer: Arc::new(FluentLocalizer(i18n.clone())),
            ..StartOptions::default()
        };
        let Launch {
            backend,
            directory,
            temp,
            system_events,
        } = launch;
        system_events.set_on_session_lock(Arc::new(move || {
            let _ = lock_tx.try_send(Incoming::SessionLocked);
        }));
        let model = AppModel::start(&directory, backend, sink, options);
        cx.new(|cx| {
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                while let Ok(first) = rx.recv().await {
                    let mut batch = vec![first];
                    while let Ok(next) = rx.try_recv() {
                        batch.push(next);
                    }
                    let applied = this.update(cx, |host, cx| {
                        host.act(cx, |model| {
                            for incoming in batch {
                                match incoming {
                                    Incoming::Event(event) => model.handle(event),
                                    // Как `lockCredentials()` в Swift: по умолчанию `.systemUnlock`.
                                    Incoming::SessionLocked => {
                                        model.lock_credentials(CredentialAuthenticationEvent::SystemUnlock);
                                    }
                                }
                            }
                        });
                    });
                    if applied.is_err() {
                        break;
                    }
                }
            })
            .detach();
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                loop {
                    cx.background_executor().timer(TICK_INTERVAL).await;
                    if this.update(cx, |host, cx| host.act(cx, AppModel::tick)).is_err() {
                        break;
                    }
                }
            })
            .detach();
            let mut host = Self {
                model,
                i18n,
                menu_wanted: None,
                menu_grant: None,
                _temp: temp,
            };
            // Модель могла попросить окно ещё при запуске.
            host.flush(cx);
            host
        })
    }

    pub fn model(&self) -> &AppModel {
        &self.model
    }

    pub fn i18n(&self) -> &I18n {
        &self.i18n
    }

    /// Кнопка ждёт подтверждения доступа, чтобы потом показать меню.
    pub fn wait_for_menu(&mut self, slot: KeySlot) {
        self.menu_wanted = Some(slot);
    }

    /// Забирает разрешение показать меню, если оно выдано этой кнопке.
    pub fn take_menu_grant(&mut self, slot: KeySlot) -> bool {
        if self.menu_grant == Some(slot) {
            self.menu_grant = None;
            true
        } else {
            false
        }
    }

    /// Действие над моделью: выполняет `f`, затем забирает запросы модели и
    /// уведомляет подписчиков. Все изменения модели из экранов идут через него.
    pub fn act<R>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut AppModel) -> R) -> R {
        let result = f(&mut self.model);
        self.flush(cx);
        result
    }

    /// Выполняет запросы модели к приложению и перерисовывает экраны.
    fn flush(&mut self, cx: &mut Context<Self>) {
        for request in self.model.take_ui_requests() {
            match request {
                UiRequest::CopyToClipboard(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                UiRequest::OpenMainWindow => {
                    let host = cx.entity();
                    // Окно открывается вне обновления хозяина: его экраны читают модель.
                    cx.defer(move |cx| windows::open_main(&host, cx).detach());
                }
                UiRequest::OpenSettings => {
                    let host = cx.entity();
                    cx.defer(move |cx| windows::open_settings(&host, cx).detach());
                }
                UiRequest::CredentialAccessGranted => self.menu_grant = self.menu_wanted.take(),
                UiRequest::CredentialAccessLocked => {
                    self.menu_wanted = None;
                    self.menu_grant = None;
                }
                UiRequest::OpenCredentialEditor => {
                    let host = cx.entity();
                    cx.defer(move |cx| windows::open_credentials(&host, cx).detach());
                }
                UiRequest::CloseCredentialEditor => cx.defer(windows::close_credentials),
                _ => {}
            }
        }
        cx.notify();
    }
}
