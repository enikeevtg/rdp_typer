//! Окна сессий и режим клавиатуры клиента (агент A).
//! Перенос `AXWindowService.swift`, `WindowsAppDeviceReader.swift`, `KeyboardModeReader`.

use typer_platform::{
    Callback, KeyboardMode, KeyboardModeError, KeyboardModeKind, Notify, RdpClient, SessionWindow, WindowLookupError,
    WindowRef, WindowService,
};

/// Окна через Accessibility и меню «Окно».
#[derive(Debug, Default)]
pub struct MacWindows {}

impl MacWindows {
    pub fn new() -> Self {
        Self {}
    }
}

impl WindowService for MacWindows {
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

/// Режим клавиатуры Windows App по отметке в меню.
#[derive(Debug, Default)]
pub struct MacKeyboardMode {}

impl MacKeyboardMode {
    pub fn new() -> Self {
        Self {}
    }
}

impl KeyboardMode for MacKeyboardMode {
    fn current(&self, _client: &RdpClient) -> Option<KeyboardModeKind> {
        None
    }
    fn set(&self, _client: &RdpClient, _mode: KeyboardModeKind) -> Result<(), KeyboardModeError> {
        Err(KeyboardModeError::Unsupported)
    }
}
