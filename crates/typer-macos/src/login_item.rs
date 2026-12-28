//! Автозапуск через `SMAppService` (агент C).

use typer_platform::{LoginItem, LoginItemError};

#[derive(Debug, Default)]
pub struct MacLoginItem {}

impl MacLoginItem {
    pub fn new() -> Self {
        Self {}
    }
}

impl LoginItem for MacLoginItem {
    fn is_enabled(&self) -> bool {
        false
    }
    fn set_enabled(&self, _enabled: bool) -> Result<(), LoginItemError> {
        Err(LoginItemError::Unsupported)
    }
}
