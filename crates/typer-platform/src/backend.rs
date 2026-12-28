//! Набор служб ОС и список возможностей.

use std::sync::Arc;

use crate::services::{
    Clipboard, ConnectionLauncher, HotKeys, KeyboardMode, LoginItem, Permissions, SecretKeyStore, StatusIndicator,
    UserAuth, WindowService,
};
use crate::typing::Typist;

/// Что бэкенд умеет на самом деле. Неподдерживаемую службу интерфейс прячет.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    /// Список окон сессий и подъём окна.
    pub windows: bool,
    pub typing: bool,
    /// Режимы клавиатуры клиента (Windows App на macOS).
    pub keyboard_mode: bool,
    pub hotkeys: bool,
    pub clipboard: bool,
    /// Запуск файла подключения.
    pub launch_file: bool,
    /// Запуск сохранённого устройства клиента.
    pub launch_saved_device: bool,
    /// Ключ шифрования в системном хранилище.
    pub secret_key_store: bool,
    /// Подтверждение доступа к учётным данным.
    pub user_auth: bool,
    /// ОС требует разрешений (macOS); иначе `Permissions` всегда «выданы».
    pub permissions: bool,
    pub login_item: bool,
    pub status_indicator: bool,
}

impl Capabilities {
    pub const NONE: Self = Self {
        windows: false,
        typing: false,
        keyboard_mode: false,
        hotkeys: false,
        clipboard: false,
        launch_file: false,
        launch_saved_device: false,
        secret_key_store: false,
        user_auth: false,
        permissions: false,
        login_item: false,
        status_indicator: false,
    };
}

/// Все службы одной ОС. Собирает `typer_macos::backend()` и аналоги.
#[derive(Clone)]
pub struct Backend {
    pub capabilities: Capabilities,
    pub windows: Arc<dyn WindowService>,
    pub typist: Arc<dyn Typist>,
    pub keyboard_mode: Arc<dyn KeyboardMode>,
    pub hotkeys: Arc<dyn HotKeys>,
    pub clipboard: Arc<dyn Clipboard>,
    pub launcher: Arc<dyn ConnectionLauncher>,
    pub secret_keys: Arc<dyn SecretKeyStore>,
    pub user_auth: Arc<dyn UserAuth>,
    pub permissions: Arc<dyn Permissions>,
    pub login_item: Arc<dyn LoginItem>,
    pub status: Arc<dyn StatusIndicator>,
}
