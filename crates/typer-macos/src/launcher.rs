//! Запуск файла `.rdp` и сохранённого устройства Windows App (агент C).
//! Перенос `launchConnection` / `launchSavedDevice` из `AXWindowService.swift`;
//! чтение списка устройств (AX) — общий код с `windows.rs` агента A, договориться через `ax.rs`.

use std::path::Path;

use typer_platform::{Callback, ConnectionLauncher, LaunchError};

#[derive(Debug, Default)]
pub struct MacLauncher {}

impl MacLauncher {
    pub fn new() -> Self {
        Self {}
    }
}

impl ConnectionLauncher for MacLauncher {
    fn launch_file(&self, _path: &Path, _client_id: &str, done: Callback<Result<(), LaunchError>>) {
        done(Err(LaunchError::Unsupported));
    }
    fn launch_saved_device(&self, _name: &str, done: Callback<Result<(), LaunchError>>) {
        done(Err(LaunchError::Unsupported));
    }
}
