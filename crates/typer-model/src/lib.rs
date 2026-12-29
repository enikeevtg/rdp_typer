//! Состояние приложения поверх трейтов бэкенда, без GPUI и кода ОС
//! (аналог `AppModel` из Swift-версии).
//!
//! # Контракт потоков
//!
//! [`AppModel`] живёт на одном потоке (главном потоке интерфейса) и меняется
//! только там. Бэкенд вызывает колбэки на любых потоках, в том числе до
//! возврата из самого вызова, поэтому каждый колбэк, который модель отдаёт
//! бэкенду, лишь создаёт [`ModelEvent`] и передаёт его в [`EventSink`]. Приёмник
//! задаёт приложение при запуске: он кладёт событие в канал и будит задачу на
//! главном потоке, а та вызывает [`AppModel::handle`]. В тестах приёмник —
//! [`EventQueue`].
//!
//! # Как приложению вести модель
//!
//! 1. Создать [`EventQueue`] (или свой канал) и [`StartOptions`] (надписи меню
//!    значка, [`Localizer`] причин остановки, часы, прежние [`UiPrefs`]).
//! 2. `AppModel::start(directory, backend, sink, options)`: миграция данных
//!    0.1.0, открытие хранилищ, настройка окон, сочетаний, значка, автозапуска.
//!    Ошибки миграции и хранилищ не паникуют, а видны в [`AppModel::banners`].
//! 3. После каждого события (`handle`), действия пользователя или `tick`
//!    перерисовать интерфейс из читающих методов (`sidebar`, `header`,
//!    `history`, `input`, `banners`, `pending_confirmation`, `settings`…) и
//!    выполнить [`AppModel::take_ui_requests`] (показать окно, настройки,
//!    положить текст в буфер обмена).
//! 4. Раз в [`TICK_INTERVAL`] вызывать [`AppModel::tick`].
//!
//! # Время и тексты
//!
//! Время даёт [`Clock`] (в тестах [`ManualClock`]). В модели нет текстов для
//! пользователя: ошибки, причины и баннеры — перечисления с данными.
//! Единственное исключение — строки причин в сохраняемом `DeliveryResult`; их
//! пишет [`Localizer`], заданный при запуске.
//!
//! # Учётные данные
//!
//! Модуль [`credentials`]: замок доступа (подтверждение, блокировка, простой),
//! редактор записей сессии, набор записи тем же конвейером отправки
//! (`Delivery::credential`); сессии с записями попадают в `ChatStore::sync`
//! как `retaining`. Описание API для интерфейса — в документации модуля.

mod clock;
pub mod credentials;
mod delivery;
mod error;
mod event;
mod history;
mod localizer;
mod model;
mod send;
mod session;
mod settings_edit;
mod ui_store;
mod views;

#[cfg(test)]
mod tests;

pub use clock::{Clock, ManualClock, SystemClock};
pub use credentials::{
    CredentialAccessState, CredentialChoice, CredentialEditor, CredentialError, CredentialField, UnlockStart,
};
pub use delivery::{LongTextConfirmation, ResumeReview};
pub use error::{BlockReason, ModelError, StartupIssue, StorageIssue};
pub use event::{EventQueue, EventSink, ModelEvent, OpId, UiRequest};
pub use localizer::{Localizer, RussianReasons};
pub use model::{AppModel, CONNECT_TIMEOUT, StartOptions, TICK_INTERVAL};
pub use settings_edit::{
    CONFIRM_THRESHOLD_RANGE, CONFIRM_THRESHOLD_STEP, DELAY_LIMIT_MS, EditableClient, HISTORY_LIMIT_RANGE,
    HOLD_LIMIT_MS, HotKeyRecordError, INACTIVE_DAYS_RANGE, SettingsProblem, has_invalid_clients, settings_problems,
    step_in_range, step_pause, validate_recorded_hot_key,
};
pub use views::{
    Banners, ChatHeader, ChatMenu, HistoryItem, HistoryView, InputView, MessageActions, PinnedItem, PinnedPanel,
    PinnedPreview, SidebarEmpty, SidebarFilter, SidebarRow, SidebarView, TypingBanner, UiPrefs, WindowStatus,
};
