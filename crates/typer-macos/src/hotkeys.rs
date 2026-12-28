//! Глобальные сочетания через Carbon `RegisterEventHotKey` (агент B).

use std::sync::Arc;

use typer_platform::{HotKeyAction, HotKeyBindings, HotKeyError, HotKeys};

#[derive(Debug, Default)]
pub struct MacHotKeys {}

impl MacHotKeys {
    pub fn new() -> Self {
        Self {}
    }
}

impl HotKeys for MacHotKeys {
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
