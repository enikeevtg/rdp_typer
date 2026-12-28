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
pub mod hotkeys;
pub mod launcher;
pub mod login_item;
pub mod permissions;
pub mod secrets;
pub mod status;
pub mod typist;
pub mod windows;

/// Службы macOS. Каркас: пока всё «не поддерживается», `capabilities` включают
/// агенты по мере готовности своих модулей.
pub fn backend() -> Backend {
    Backend {
        // Агенты ставят `true` у того, что реализовали.
        capabilities: Capabilities::NONE,
        // Агент A.
        windows: Arc::new(windows::MacWindows::new()),
        keyboard_mode: Arc::new(windows::MacKeyboardMode::new()),
        // Агент B.
        typist: Arc::new(typist::MacTypist::new()),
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
