//! Службы-заглушки: ничего не делают и сообщают «не поддерживается».
//! Из них собран `unsupported()` для ОС без реализации и `Default` модулей-каркасов.

use std::path::Path;
use std::sync::Arc;

use crate::backend::{Backend, Capabilities};
use crate::error::{
    AuthError, HotKeyError, KeyboardModeError, LaunchError, LoginItemError, SecretKeyError, WindowLookupError,
};
use crate::services::{
    AuthOutcome, Callback, Clipboard, ConnectionLauncher, HotKeys, KeyboardMode, KeyboardModeKind, LoginItem, Notify,
    PermissionState, Permissions, SecretKeyStore, StatusIndicator, StatusLabels, SystemEvents, UserAuth, WindowService,
};
use crate::typing::{TypingError, TypingHandle, TypingOutcome, TypingProgress, TypingRequest, Typist};
use typer_core::{HotKeyAction, HotKeyBindings, RdpClient, SessionWindow, WindowRef};

/// Бэкенд, в котором все службы — заглушки, а `capabilities` пусты.
pub fn backend() -> Backend {
    Backend {
        capabilities: Capabilities::NONE,
        windows: Arc::new(UnsupportedWindows),
        typist: Arc::new(UnsupportedTypist),
        keyboard_mode: Arc::new(UnsupportedKeyboardMode),
        hotkeys: Arc::new(UnsupportedHotKeys),
        clipboard: Arc::new(UnsupportedClipboard),
        launcher: Arc::new(UnsupportedLauncher),
        secret_keys: Arc::new(UnsupportedSecretKeys),
        user_auth: Arc::new(UnsupportedUserAuth),
        permissions: Arc::new(UnsupportedPermissions),
        login_item: Arc::new(UnsupportedLoginItem),
        status: Arc::new(UnsupportedStatus),
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedWindows;
impl WindowService for UnsupportedWindows {
    fn configure(&self, _clients: Vec<RdpClient>) {}
    fn sessions(&self) -> Vec<SessionWindow> {
        Vec::new()
    }
    fn set_on_change(&self, _on_change: Notify) {}
    fn frontmost_session(&self) -> Option<SessionWindow> {
        None
    }
    fn raise(&self, _window: WindowRef, done: Callback<Result<(), WindowLookupError>>) {
        done(Err(WindowLookupError::Unavailable));
    }
    fn raise_window_titled(
        &self,
        _title: &str,
        _client_id: &str,
        done: Callback<Result<WindowRef, WindowLookupError>>,
    ) {
        done(Err(WindowLookupError::Unavailable));
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedTypist;
impl Typist for UnsupportedTypist {
    fn is_typing(&self) -> bool {
        false
    }
    fn start(
        &self,
        _request: TypingRequest,
        _progress: Arc<dyn Fn(TypingProgress) + Send + Sync>,
        done: Callback<TypingOutcome>,
    ) -> TypingHandle {
        done(TypingOutcome::Failed(TypingError::Unsupported));
        TypingHandle::inert()
    }
    fn stop(&self) {}
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedKeyboardMode;
impl KeyboardMode for UnsupportedKeyboardMode {
    fn current(&self, _client: &RdpClient) -> Option<KeyboardModeKind> {
        None
    }
    fn set(&self, _client: &RdpClient, _mode: KeyboardModeKind) -> Result<(), KeyboardModeError> {
        Err(KeyboardModeError::Unsupported)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedHotKeys;
impl HotKeys for UnsupportedHotKeys {
    fn register(
        &self,
        _bindings: &HotKeyBindings,
        _handler: Arc<dyn Fn(HotKeyAction) + Send + Sync>,
    ) -> Vec<(HotKeyAction, HotKeyError)> {
        HotKeyAction::ALL
            .into_iter()
            .map(|a| (a, HotKeyError::Unsupported))
            .collect()
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedClipboard;
impl Clipboard for UnsupportedClipboard {
    fn read_string(&self) -> Option<String> {
        None
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedLauncher;
impl ConnectionLauncher for UnsupportedLauncher {
    fn launch_file(&self, _path: &Path, _client_id: &str, done: Callback<Result<(), LaunchError>>) {
        done(Err(LaunchError::Unsupported));
    }
    fn launch_saved_device(&self, _name: &str, done: Callback<Result<(), LaunchError>>) {
        done(Err(LaunchError::Unsupported));
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedSecretKeys;
impl SecretKeyStore for UnsupportedSecretKeys {
    fn key(&self, _create: bool) -> Result<[u8; 32], SecretKeyError> {
        Err(SecretKeyError::Unsupported)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedUserAuth;
impl UserAuth for UnsupportedUserAuth {
    fn authenticate(&self, _reason: &str, done: Callback<Result<AuthOutcome, AuthError>>) {
        done(Err(AuthError::Unsupported));
    }
    fn cancel(&self) {}
}

/// Разрешения не требуются: всё считается выданным.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedPermissions;
impl Permissions for UnsupportedPermissions {
    fn state(&self) -> PermissionState {
        PermissionState::ALL_GRANTED
    }
    fn set_on_change(&self, _on_change: Notify) {}
    fn request(&self) {}
    fn open_system_settings(&self) {}
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedLoginItem;
impl LoginItem for UnsupportedLoginItem {
    fn is_enabled(&self) -> bool {
        false
    }
    fn set_enabled(&self, _enabled: bool) -> Result<(), LoginItemError> {
        Err(LoginItemError::Unsupported)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedStatus;
impl StatusIndicator for UnsupportedStatus {
    fn set_labels(&self, _labels: StatusLabels) {}
    fn set_on_open_window(&self, _handler: Notify) {}
    fn set_on_open_settings(&self, _handler: Notify) {}
    fn set_on_stop(&self, _handler: Notify) {}
    fn show_progress(&self, _typed: usize, _total: usize) {}
    fn show_idle(&self) {}
}

#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedSystemEvents;
impl SystemEvents for UnsupportedSystemEvents {
    fn set_on_session_lock(&self, _handler: Notify) {}
}
