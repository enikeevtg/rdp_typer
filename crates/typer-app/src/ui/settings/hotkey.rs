//! Сочетания: показ («⌃⌥⇧⌘V» на macOS, «Ctrl+Alt+Shift+Win+V» на остальных ОС)
//! и перевод клавиш GPUI в имена клавиш настроек (`V`, `Enter`, `Minus`, `F5`).

use std::collections::BTreeSet;

use gpui::Modifiers;
use typer_core::{HotKey, Modifier, Platform};

/// Модификаторы события GPUI в модификаторы сочетания (⌘ и клавиша Win — `Super`).
pub fn modifiers_of(modifiers: Modifiers) -> BTreeSet<Modifier> {
    let mut out = BTreeSet::new();
    if modifiers.control {
        out.insert(Modifier::Ctrl);
    }
    if modifiers.alt {
        out.insert(Modifier::Alt);
    }
    if modifiers.shift {
        out.insert(Modifier::Shift);
    }
    if modifiers.platform {
        out.insert(Modifier::Super);
    }
    out
}

/// Имя клавиши GPUI (`"v"`, `"enter"`, `"f5"`, `"-"`) в имя клавиши настроек.
/// `None` — клавиша для сочетания не годится.
pub fn key_name(gpui_key: &str) -> Option<String> {
    let key = gpui_key.to_lowercase();
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase().to_string());
        }
        let name = match c {
            '-' => "Minus",
            '=' => "Equal",
            '[' => "LeftBracket",
            ']' => "RightBracket",
            ';' => "Semicolon",
            '\'' => "Quote",
            '\\' => "Backslash",
            ',' => "Comma",
            '.' => "Period",
            '/' => "Slash",
            '`' => "Grave",
            ' ' => "Space",
            _ => return None,
        };
        return Some(name.to_owned());
    }
    let name = match key.as_str() {
        "enter" => "Enter",
        "tab" => "Tab",
        "space" => "Space",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "left" => "Left",
        "right" => "Right",
        "up" => "Up",
        "down" => "Down",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "help" => "Help",
        other => {
            let number = other.strip_prefix('f')?.parse::<u8>().ok()?;
            return (1..=20).contains(&number).then(|| format!("F{number}"));
        }
    };
    Some(name.to_owned())
}

/// Текст сочетания; `space` — подпись клавиши пробела на языке интерфейса.
pub fn format_hot_key(hot_key: &HotKey, platform: Platform, space: &str) -> String {
    let mac = platform == Platform::MacOs;
    let mut parts: Vec<&str> = Vec::new();
    for modifier in &hot_key.modifiers {
        parts.push(match (modifier, mac) {
            (Modifier::Ctrl, true) => "⌃",
            (Modifier::Alt, true) => "⌥",
            (Modifier::Shift, true) => "⇧",
            (Modifier::Super, true) => "⌘",
            (Modifier::Ctrl, false) => "Ctrl",
            (Modifier::Alt, false) => "Alt",
            (Modifier::Shift, false) => "Shift",
            (Modifier::Super, false) => "Win",
        });
    }
    let key = key_label(&hot_key.key, mac, space);
    if mac {
        format!("{}{key}", parts.concat())
    } else {
        parts.push(&key);
        parts.join("+")
    }
}

fn key_label(name: &str, mac: bool, space: &str) -> String {
    let symbol = match name {
        "Space" => Some(space),
        "Minus" => Some("-"),
        "Equal" => Some("="),
        "LeftBracket" => Some("["),
        "RightBracket" => Some("]"),
        "Semicolon" => Some(";"),
        "Quote" => Some("'"),
        "Backslash" => Some("\\"),
        "Comma" => Some(","),
        "Period" => Some("."),
        "Slash" => Some("/"),
        "Grave" => Some("`"),
        "Enter" if mac => Some("↩"),
        "NumpadEnter" if mac => Some("⌤"),
        "Tab" if mac => Some("⇥"),
        "Backspace" if mac => Some("⌫"),
        "Delete" if mac => Some("⌦"),
        "Escape" if mac => Some("⎋"),
        "Left" if mac => Some("←"),
        "Right" if mac => Some("→"),
        "Up" if mac => Some("↑"),
        "Down" if mac => Some("↓"),
        "Home" if mac => Some("↖"),
        "End" if mac => Some("↘"),
        "PageUp" if mac => Some("⇞"),
        "PageDown" if mac => Some("⇟"),
        _ => None,
    };
    symbol.map_or_else(|| name.to_owned(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_translated() {
        assert_eq!(key_name("v").as_deref(), Some("V"));
        assert_eq!(key_name("5").as_deref(), Some("5"));
        assert_eq!(key_name("enter").as_deref(), Some("Enter"));
        assert_eq!(key_name("f12").as_deref(), Some("F12"));
        assert_eq!(key_name("f21"), None);
        assert_eq!(key_name("-").as_deref(), Some("Minus"));
        assert_eq!(key_name("ф"), None);
        assert_eq!(key_name("escape"), None);
    }

    #[test]
    fn display_per_os() {
        use Modifier::{Alt, Ctrl, Shift, Super};
        let hot_key = HotKey::new("V", &[Super, Shift, Alt, Ctrl]);
        assert_eq!(format_hot_key(&hot_key, Platform::MacOs, "Space"), "⌃⌥⇧⌘V");
        assert_eq!(
            format_hot_key(&hot_key, Platform::Windows, "Space"),
            "Ctrl+Alt+Shift+Win+V"
        );
        let enter = HotKey::new("Enter", &[Ctrl]);
        assert_eq!(format_hot_key(&enter, Platform::MacOs, "Space"), "⌃↩");
        assert_eq!(format_hot_key(&enter, Platform::Linux, "Space"), "Ctrl+Enter");
        let space = HotKey::new("Space", &[Alt]);
        assert_eq!(format_hot_key(&space, Platform::Linux, "Пробел"), "Alt+Пробел");
    }
}
