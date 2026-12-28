//! «Универсальный доступ» и «Мониторинг ввода» (агент B).

use typer_platform::{Notify, PermissionState, Permissions};

#[derive(Debug, Default)]
pub struct MacPermissions {}

impl MacPermissions {
    pub fn new() -> Self {
        Self {}
    }
}

impl Permissions for MacPermissions {
    fn state(&self) -> PermissionState {
        PermissionState::ALL_GRANTED
    }
    fn set_on_change(&self, _on_change: Notify) {}
    fn request(&self) {}
    fn open_system_settings(&self) {}
}
