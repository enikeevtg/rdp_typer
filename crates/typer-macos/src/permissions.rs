//! «Универсальный доступ» и «Мониторинг ввода» (агент B).
//! Перенос `SystemPermissions.swift`. Системные настройки об изменении не
//! сообщают, поэтому состояние опрашивается раз в 2 с.

use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread;
use std::time::Duration;

use objc2_app_kit::NSWorkspace;
use objc2_application_services::{AXIsProcessTrusted, AXIsProcessTrustedWithOptions, kAXTrustedCheckOptionPrompt};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString};
use objc2_core_graphics::{
    CGPreflightListenEventAccess, CGPreflightPostEventAccess, CGRequestListenEventAccess, CGRequestPostEventAccess,
};
use objc2_foundation::{NSString, NSURL};
use typer_platform::{Notify, PermissionState, Permissions};

/// Период опроса.
const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Раздел настроек: если «Универсальный доступ» выдан, а нет только
/// «Мониторинга ввода» — сразу он.
fn settings_pane(state: PermissionState) -> &'static str {
    if state.accessibility && !state.input_monitoring {
        "Privacy_ListenEvent"
    } else {
        "Privacy_Accessibility"
    }
}

fn settings_url(pane: &str) -> String {
    format!("x-apple.systempreferences:com.apple.preference.security?{pane}")
}

fn current() -> PermissionState {
    // SAFETY: простой вызов C-функции без аргументов.
    let trusted = unsafe { AXIsProcessTrusted() };
    PermissionState {
        accessibility: trusted && CGPreflightPostEventAccess(),
        input_monitoring: CGPreflightListenEventAccess(),
    }
}

struct Inner {
    last: Mutex<PermissionState>,
    on_change: Mutex<Option<Notify>>,
    polling: Mutex<bool>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Inner {
    /// Сверяет состояние с прежним и сообщает об изменении.
    fn update(&self) {
        let now = current();
        {
            let mut last = lock(&self.last);
            if *last == now {
                return;
            }
            *last = now;
        }
        let callback = lock(&self.on_change).clone();
        if let Some(callback) = callback {
            callback();
        }
    }
}

pub struct MacPermissions {
    inner: Arc<Inner>,
}

impl MacPermissions {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                last: Mutex::new(current()),
                on_change: Mutex::new(None),
                polling: Mutex::new(false),
            }),
        }
    }

    /// Опрос стартует при первой подписке; поток завершается вместе со службой.
    fn start_polling(&self) {
        let mut polling = lock(&self.inner.polling);
        if *polling {
            return;
        }
        *polling = true;
        let weak: Weak<Inner> = Arc::downgrade(&self.inner);
        thread::Builder::new()
            .name("typer-permissions".into())
            .spawn(move || {
                loop {
                    thread::sleep(POLL_INTERVAL);
                    let Some(inner) = weak.upgrade() else { break };
                    inner.update();
                }
            })
            .ok();
    }
}

impl Default for MacPermissions {
    fn default() -> Self {
        Self::new()
    }
}

impl Permissions for MacPermissions {
    fn state(&self) -> PermissionState {
        current()
    }

    fn set_on_change(&self, on_change: Notify) {
        *lock(&self.inner.on_change) = Some(on_change);
        self.start_polling();
    }

    fn request(&self) {
        let _ = CGRequestPostEventAccess();
        let _ = CGRequestListenEventAccess();
        // SAFETY: ключ — константа HIServices; словарь {ключ: true} нужного типа.
        unsafe {
            let key: &CFString = kAXTrustedCheckOptionPrompt;
            if let Some(yes) = objc2_core_foundation::kCFBooleanTrue {
                let options: objc2_core_foundation::CFRetained<CFDictionary<CFString, CFBoolean>> =
                    CFDictionary::from_slices(&[key], &[yes]);
                let _ = AXIsProcessTrustedWithOptions(Some(options.as_opaque()));
            }
        }
        self.inner.update();
    }

    fn open_system_settings(&self) {
        let url = settings_url(settings_pane(current()));
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(&url)) {
            NSWorkspace::sharedWorkspace().openURL(&url);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(accessibility: bool, input_monitoring: bool) -> PermissionState {
        PermissionState {
            accessibility,
            input_monitoring,
        }
    }

    #[test]
    fn pane_depends_on_missing_permission() {
        assert_eq!(settings_pane(state(true, false)), "Privacy_ListenEvent");
        assert_eq!(settings_pane(state(false, false)), "Privacy_Accessibility");
        assert_eq!(settings_pane(state(false, true)), "Privacy_Accessibility");
        assert_eq!(settings_pane(state(true, true)), "Privacy_Accessibility");
    }

    #[test]
    fn url_has_pane() {
        assert_eq!(
            settings_url("Privacy_ListenEvent"),
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"
        );
    }
}
