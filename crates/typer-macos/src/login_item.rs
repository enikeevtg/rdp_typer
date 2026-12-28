//! Автозапуск через `SMAppService` (агент C). Перенос `LoginItem.swift`.

use objc2_service_management::{SMAppService, SMAppServiceStatus};
use typer_platform::{LoginItem, LoginItemError};

#[derive(Debug, Default)]
pub struct MacLoginItem {}

impl MacLoginItem {
    pub fn new() -> Self {
        Self {}
    }
}

/// Что делать при переключении: `Some(true)` — register, `Some(false)` — unregister.
fn action(enabled: bool, status: SMAppServiceStatus) -> Option<bool> {
    if enabled {
        (status != SMAppServiceStatus::Enabled).then_some(true)
    } else {
        (status == SMAppServiceStatus::Enabled || status == SMAppServiceStatus::RequiresApproval).then_some(false)
    }
}

impl LoginItem for MacLoginItem {
    /// `RequiresApproval` (выключено в «Объектах входа») — не включён.
    fn is_enabled(&self) -> bool {
        // SAFETY: mainAppService и status можно вызывать с любого потока.
        unsafe { SMAppService::mainAppService().status() == SMAppServiceStatus::Enabled }
    }

    fn set_enabled(&self, enabled: bool) -> Result<(), LoginItemError> {
        // SAFETY: см. выше.
        let service = unsafe { SMAppService::mainAppService() };
        let status = unsafe { service.status() };
        let Some(register) = action(enabled, status) else {
            return Ok(());
        };
        // SAFETY: вызовы без требований к потоку.
        let result = unsafe {
            if register {
                service.registerAndReturnError()
            } else {
                service.unregisterAndReturnError()
            }
        };
        match result {
            Ok(()) => {
                // Регистрация могла потребовать подтверждения в настройках.
                if register && unsafe { service.status() } == SMAppServiceStatus::RequiresApproval {
                    Err(LoginItemError::RequiresApproval)
                } else {
                    Ok(())
                }
            }
            Err(error) => {
                if register && unsafe { service.status() } == SMAppServiceStatus::RequiresApproval {
                    Err(LoginItemError::RequiresApproval)
                } else {
                    Err(LoginItemError::Failed(error.localizedDescription().to_string()))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_only_when_not_enabled() {
        assert_eq!(action(true, SMAppServiceStatus::NotRegistered), Some(true));
        assert_eq!(action(true, SMAppServiceStatus::RequiresApproval), Some(true));
        assert_eq!(action(true, SMAppServiceStatus::Enabled), None);
    }

    #[test]
    fn unregister_only_when_registered() {
        assert_eq!(action(false, SMAppServiceStatus::Enabled), Some(false));
        assert_eq!(action(false, SMAppServiceStatus::RequiresApproval), Some(false));
        assert_eq!(action(false, SMAppServiceStatus::NotRegistered), None);
        assert_eq!(action(false, SMAppServiceStatus::NotFound), None);
    }
}
