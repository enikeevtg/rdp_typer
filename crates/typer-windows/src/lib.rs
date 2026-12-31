//! Бэкенд Windows (клиент `mstsc`); на других ОС крейт пуст.
//!
//! В объёме 0.2.0 есть: окна сессий, набор через `SendInput`, сочетания через
//! `RegisterHotKey`, значок в трее, автозапуск, буфер обмена, блокировка сессии.
//! Учётные данные и запуск закрытых сессий — 0.3.0 (заглушки из
//! `typer_platform::unsupported`, интерфейс прячет их по `Capabilities`).
//!
//! Модель потоков: у каждой службы с очередью сообщений свой поток с циклом
//! `GetMessage` (хуки ввода, `RegisterHotKey`, трей, уведомления сессии): хуки
//! и сочетания привязаны к потоку, который их поставил, и не должны делить
//! очередь с GPUI.
#![cfg(target_os = "windows")]

use std::sync::Arc;

use typer_platform::unsupported::{
    UnsupportedKeyboardMode, UnsupportedLauncher, UnsupportedPermissions, UnsupportedSecretKeys, UnsupportedUserAuth,
};
use typer_platform::{Backend, Capabilities};

pub mod clipboard;
pub mod elevation;
pub mod hotkeys;
pub mod login_item;
mod msgloop;
pub mod status;
pub mod system_events;
pub mod typist;
mod win;
pub mod windows;

/// Службы Windows в объёме 0.2.0.
pub fn backend() -> Backend {
    Backend {
        capabilities: Capabilities {
            windows: true,
            typing: true,
            // Режимов клавиатуры у `mstsc` нет.
            keyboard_mode: false,
            hotkeys: true,
            clipboard: true,
            // 0.3.0.
            launch_file: false,
            launch_saved_device: false,
            secret_key_store: false,
            user_auth: false,
            // UIPI — не разрешение, которое можно выдать: об этом ошибка набора.
            permissions: false,
            login_item: true,
            status_indicator: true,
        },
        windows: Arc::new(windows::WinWindows::new()),
        typist: Arc::new(typist::WinTypist::new()),
        keyboard_mode: Arc::new(UnsupportedKeyboardMode),
        hotkeys: Arc::new(hotkeys::WinHotKeys::new()),
        clipboard: Arc::new(clipboard::WinClipboard::new()),
        launcher: Arc::new(UnsupportedLauncher),
        secret_keys: Arc::new(UnsupportedSecretKeys),
        user_auth: Arc::new(UnsupportedUserAuth),
        permissions: Arc::new(UnsupportedPermissions),
        login_item: Arc::new(login_item::WinLoginItem::new()),
        status: Arc::new(status::WinStatus::new()),
    }
}

/// Блокировка сессии и смена пользователя. Не входит в [`Backend`]: нужна только приложению.
pub fn system_events() -> Arc<dyn typer_platform::SystemEvents> {
    Arc::new(system_events::WinSystemEvents::new())
}
