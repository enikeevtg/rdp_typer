//! Значок в строке меню, `NSStatusItem` (агент C).

use typer_platform::{Notify, StatusIndicator, StatusLabels};

#[derive(Debug, Default)]
pub struct MacStatus {}

impl MacStatus {
    pub fn new() -> Self {
        Self {}
    }
}

impl StatusIndicator for MacStatus {
    fn set_labels(&self, _labels: StatusLabels) {}
    fn set_on_open_window(&self, _handler: Notify) {}
    fn set_on_open_settings(&self, _handler: Notify) {}
    fn set_on_stop(&self, _handler: Notify) {}
    fn show_progress(&self, _typed: usize, _total: usize) {}
    fn show_idle(&self) {}
}
