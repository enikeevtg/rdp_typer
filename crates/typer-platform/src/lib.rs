//! Трейты бэкендов ОС и общие типы окон, клавиш и ошибок.
//!
//! Аналог `Contracts.swift`: модель приложения знает только эти трейты, а
//! `typer-macos`, `typer-windows` и `typer-linux` дают реализации и собирают
//! их в [`Backend`] функцией `backend()`.
//!
//! # Асинхронность
//!
//! В Swift всё шло на главном акторе с `completion`. Здесь одна модель:
//!
//! * Все трейты `Send + Sync`, методы берут `&self` (внутри — своя
//!   синхронизация), трейты объектно-безопасны: `Arc<dyn Trait>`.
//! * Долгие операции (подъём окна, набор, запуск, подтверждение доступа)
//!   принимают [`Callback`] — `Box<dyn FnOnce(T) + Send>`. Бэкенд вызывает его
//!   **ровно один раз** и **на любом потоке**, в том числе до возврата из
//!   самого метода. Перенос на главный поток GPUI — дело приложения.
//! * Уведомления без результата (`set_on_change`, прогресс) — [`Notify`]
//!   (`Arc<dyn Fn() + Send + Sync>`) или `Arc<dyn Fn(T)>`; вызываются многократно
//!   на любом потоке.
//! * Набор возвращает [`TypingHandle`]: `stop()` прерывает набор, после чего
//!   `done` получает `TypingOutcome::Stopped`.
//! * Быстрые вызовы (чтение состояния, ключ в Связке ключей) синхронны.
//!
//! # Возможности
//!
//! Каждая служба в [`Backend`] есть всегда; чего ОС не умеет, показывает
//! [`Capabilities`]. Неподдерживаемая служба возвращает `Unsupported` и не
//! паникует, приложение прячет соответствующие кнопки.
//!
//! # Ошибки
//!
//! Ошибки — типизированные перечисления с данными, без текстов для
//! пользователя: переводы живут в приложении.

pub mod backend;
pub mod error;
pub mod services;
pub mod typing;
pub mod unsupported;

#[cfg(any(test, feature = "fakes"))]
pub mod fakes;

pub use backend::{Backend, Capabilities};
pub use error::{
    AuthError, HotKeyError, KeyboardModeError, LaunchError, LoginItemError, SecretKeyError, WindowLookupError,
};
pub use services::{
    AppInfo, AuthOutcome, Callback, Clipboard, ConnectionLauncher, HotKeys, KeyboardMode, KeyboardModeKind, LoginItem,
    Notify, PermissionState, Permissions, SecretKeyStore, StatusIndicator, StatusLabels, SystemEvents, UserAuth,
    WindowService,
};
pub use typing::{
    FocusCheck, StopReason, TypingError, TypingHandle, TypingOutcome, TypingProgress, TypingRequest, Typist,
};

// Типы ядра, которыми пользуются трейты.
pub use typer_core::{
    ChatSettings, CredentialSession, DeliveryResult, HotKeyAction, HotKeyBindings, Platform, RdpClient, SessionWindow,
    TypingStep, WindowRef,
};
