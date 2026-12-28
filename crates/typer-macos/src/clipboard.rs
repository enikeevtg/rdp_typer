//! Чтение текста из буфера обмена, `NSPasteboard` (агент B).

use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use typer_platform::Clipboard;

#[derive(Debug, Default)]
pub struct MacClipboard {}

impl MacClipboard {
    pub fn new() -> Self {
        Self {}
    }
}

impl Clipboard for MacClipboard {
    fn read_string(&self) -> Option<String> {
        // SAFETY: статическая константа AppKit.
        let kind = unsafe { NSPasteboardTypeString };
        NSPasteboard::generalPasteboard()
            .stringForType(kind)
            .map(|s| s.to_string())
    }
}
