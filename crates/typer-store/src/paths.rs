//! Где приложение хранит свои файлы.
//!
//! macOS — `~/Library/Application Support/RDP Typer/` (как у 0.1.0),
//! Windows — `%APPDATA%\RDP Typer\`, Linux — `$XDG_DATA_HOME/rdp-typer/`.

use std::path::{Path, PathBuf};

use typer_core::Platform;

pub const CHATS_FILE_NAME: &str = "chats.json";
pub const SETTINGS_FILE_NAME: &str = "settings.json";
pub const CREDENTIALS_FILE_NAME: &str = "credentials.json";

/// Папка приложения внутри каталога данных пользователя `base`.
pub fn app_directory_in(base: &Path, platform: Platform) -> PathBuf {
    base.join(match platform {
        Platform::MacOs | Platform::Windows => "RDP Typer",
        Platform::Linux => "rdp-typer",
    })
}

/// Папка по умолчанию для текущей ОС; создаётся при необходимости.
pub fn default_directory() -> PathBuf {
    let base = dirs::data_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join(".local").join("share")))
        .unwrap_or_default();
    let directory = app_directory_in(&base, Platform::current());
    // Ошибку создания увидит первая запись, как и в Swift (`try?`).
    let _ = std::fs::create_dir_all(&directory);
    directory
}

pub fn chats_file(directory: &Path) -> PathBuf {
    directory.join(CHATS_FILE_NAME)
}

pub fn settings_file(directory: &Path) -> PathBuf {
    directory.join(SETTINGS_FILE_NAME)
}

pub fn credentials_file(directory: &Path) -> PathBuf {
    directory.join(CREDENTIALS_FILE_NAME)
}
