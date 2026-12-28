//! Глобальные сочетания в виде, не зависящем от ОС.
//!
//! Клавиша — имя (`V`, `Enter`, `F5`, `Minus`), модификаторы — набор из
//! `ctrl`, `alt`, `shift`, `super`. На macOS `alt` — ⌥, `super` — ⌘.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::platform::Platform;

/// Порядок вариантов — порядок в JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Super,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct HotKey {
    pub key: String,
    pub modifiers: BTreeSet<Modifier>,
}

impl HotKey {
    pub fn new(key: impl Into<String>, modifiers: &[Modifier]) -> Self {
        Self {
            key: key.into(),
            modifiers: modifiers.iter().copied().collect(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HotKeyAction {
    /// Набрать буфер обмена в текущее окно и сохранить в историю.
    TypeClipboard,
    /// То же без сохранения: в истории — отметка.
    TypeClipboardSecret,
}

impl HotKeyAction {
    pub const ALL: [Self; 2] = [Self::TypeClipboard, Self::TypeClipboardSecret];
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HotKeyBindings {
    pub type_clipboard: HotKey,
    pub type_clipboard_secret: HotKey,
}

impl HotKeyBindings {
    /// macOS: ⌃⌥⌘V и ⌃⌥⇧⌘V. Windows и Linux: Ctrl+Alt+Shift+V и Ctrl+Alt+Shift+B
    /// (сочетания с Win на Windows заняты системой).
    pub fn defaults_for(platform: Platform) -> Self {
        use Modifier::{Alt, Ctrl, Shift, Super};
        match platform {
            Platform::MacOs => Self {
                type_clipboard: HotKey::new("V", &[Ctrl, Alt, Super]),
                type_clipboard_secret: HotKey::new("V", &[Ctrl, Alt, Shift, Super]),
            },
            Platform::Windows | Platform::Linux => Self {
                type_clipboard: HotKey::new("V", &[Ctrl, Alt, Shift]),
                type_clipboard_secret: HotKey::new("B", &[Ctrl, Alt, Shift]),
            },
        }
    }

    pub fn get(&self, action: HotKeyAction) -> &HotKey {
        match action {
            HotKeyAction::TypeClipboard => &self.type_clipboard,
            HotKeyAction::TypeClipboardSecret => &self.type_clipboard_secret,
        }
    }

    pub fn set(&mut self, action: HotKeyAction, hot_key: HotKey) {
        match action {
            HotKeyAction::TypeClipboard => self.type_clipboard = hot_key,
            HotKeyAction::TypeClipboardSecret => self.type_clipboard_secret = hot_key,
        }
    }
}

impl Default for HotKeyBindings {
    fn default() -> Self {
        Self::defaults_for(Platform::current())
    }
}
