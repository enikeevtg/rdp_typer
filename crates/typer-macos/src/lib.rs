//! Бэкенд macOS; на других ОС крейт пуст.
//!
//! Владение модулями (этап 3, три агента параллельно):
//!
//! * A: `ax.rs`, `windows.rs` — окна, меню «Окно», режим клавиатуры, сохранённые
//!   устройства Windows App;
//! * B: `typist.rs`, `hotkeys.rs`, `clipboard.rs`, `permissions.rs`;
//! * C: `secrets.rs`, `login_item.rs`, `status.rs`, `launcher.rs`.
//!
//! Каждый агент правит только свои файлы и свой блок в [`backend`]
//! (конструктор своей структуры) и свой раздел `Cargo.toml`.
#![cfg(target_os = "macos")]

use std::sync::Arc;

use typer_platform::{Backend, Capabilities};

pub mod ax;
pub mod clipboard;
pub mod devices;
pub mod hotkeys;
pub mod launcher;
pub mod login_item;
pub mod permissions;
pub mod secrets;
pub mod status;
pub mod system_events;
pub mod typist;
pub mod windows;

/// Службы macOS: на этой ОС поддерживается всё.
pub fn backend() -> Backend {
    let keyboard_mode: Arc<dyn typer_platform::KeyboardMode> = Arc::new(windows::MacKeyboardMode::new());
    Backend {
        capabilities: Capabilities {
            windows: true,
            typing: true,
            keyboard_mode: true,
            hotkeys: true,
            clipboard: true,
            launch_file: true,
            launch_saved_device: true,
            secret_key_store: true,
            user_auth: true,
            permissions: true,
            login_item: true,
            status_indicator: true,
        },
        // Агент A.
        windows: Arc::new(windows::MacWindows::new()),
        keyboard_mode: Arc::clone(&keyboard_mode),
        // Агент B.
        typist: Arc::new(typist::MacTypist::new(keyboard_mode)),
        hotkeys: Arc::new(hotkeys::MacHotKeys::new()),
        clipboard: Arc::new(clipboard::MacClipboard::new()),
        permissions: Arc::new(permissions::MacPermissions::new()),
        // Агент C.
        secret_keys: Arc::new(secrets::KeychainSecretKeys::new()),
        user_auth: Arc::new(secrets::MacUserAuth::new()),
        login_item: Arc::new(login_item::MacLoginItem::new()),
        status: Arc::new(status::MacStatus::new()),
        launcher: Arc::new(launcher::MacLauncher::new()),
    }
}

/// Блокировка экрана и смена пользователя. Не входит в [`Backend`]: нужна только приложению.
pub fn system_events() -> Arc<dyn typer_platform::SystemEvents> {
    Arc::new(system_events::MacSystemEvents::new())
}
