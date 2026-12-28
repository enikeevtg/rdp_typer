//! Помощники экранов настроек: проверки, шаги значений, запись сочетания.
//! Правила те же, что в `GlobalSettingsView`, `ChatSettingsForm` и `HotKeyRecorder`.

use std::collections::{BTreeSet, HashSet};
use std::ops::RangeInclusive;

use typer_core::{GlobalSettings, HotKey, Modifier, RdpClient};

/// Пределы пауз в настройках чата, мс.
pub const DELAY_LIMIT_MS: u32 = 500;
pub const HOLD_LIMIT_MS: u32 = 100;
/// Пределы глобальных настроек (шаг 500 у порога).
pub const CONFIRM_THRESHOLD_RANGE: RangeInclusive<usize> = 100..=1_000_000;
pub const CONFIRM_THRESHOLD_STEP: usize = 500;
pub const HISTORY_LIMIT_RANGE: RangeInclusive<usize> = 1..=200;
pub const INACTIVE_DAYS_RANGE: RangeInclusive<u32> = 1..=365;

/// Пауза: до 5 мс шаг 1 мс, дальше 5 мс.
pub fn step_pause(value: u32, up: bool, limit: u32) -> u32 {
    if up {
        (if value < 5 { value + 1 } else { value + 5 }).min(limit)
    } else if value <= 5 {
        value.saturating_sub(1)
    } else {
        value - 5
    }
}

/// Шаг значения в пределах диапазона.
pub fn step_in_range(value: usize, up: bool, step: usize, range: &RangeInclusive<usize>) -> usize {
    if up {
        value.saturating_add(step).min(*range.end())
    } else {
        value.saturating_sub(step).max(*range.start())
    }
}

/// Что мешает применить настройки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsProblem {
    /// Оба сочетания одинаковы.
    HotKeysCollide,
    /// У клиента пустой идентификатор или идентификаторы повторяются.
    InvalidClients,
}

pub fn settings_problems(settings: &GlobalSettings) -> Vec<SettingsProblem> {
    let mut problems = Vec::new();
    if settings.hot_keys.type_clipboard == settings.hot_keys.type_clipboard_secret {
        problems.push(SettingsProblem::HotKeysCollide);
    }
    if has_invalid_clients(&settings.clients) {
        problems.push(SettingsProblem::InvalidClients);
    }
    problems
}

pub fn has_invalid_clients(clients: &[RdpClient]) -> bool {
    let ids: Vec<&str> = clients.iter().map(|c| c.client_id.as_str()).collect();
    ids.contains(&"") || ids.iter().collect::<HashSet<_>>().len() != ids.len()
}

/// Клиент в редакторе: заголовки служебных окон — текстом через запятую, как набраны.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditableClient {
    pub client_id: String,
    pub name: String,
    pub titles_text: String,
    pub has_keyboard_modes: bool,
}

impl EditableClient {
    pub fn new(client: &RdpClient) -> Self {
        Self {
            client_id: client.client_id.clone(),
            name: client.name.clone(),
            titles_text: client.service_window_titles.join(", "),
            has_keyboard_modes: client.has_keyboard_modes,
        }
    }

    /// Клиент из редактора: поля обрезаны, пустые заголовки отброшены.
    pub fn result(&self) -> RdpClient {
        RdpClient {
            client_id: self.client_id.trim().to_owned(),
            name: self.name.trim().to_owned(),
            service_window_titles: self
                .titles_text
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect(),
            has_keyboard_modes: self.has_keyboard_modes,
        }
    }
}

/// Почему записанное сочетание не принято.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotKeyRecordError {
    /// Нужен Ctrl, Alt или Super (Shift один не годится).
    NeedsModifier,
}

/// Проверка сочетания, записанного в `HotKeyRecorder`. Отмена (Esc) — дело интерфейса.
pub fn validate_recorded_hot_key(
    key: impl Into<String>,
    modifiers: BTreeSet<Modifier>,
) -> Result<HotKey, HotKeyRecordError> {
    let has_main = modifiers
        .iter()
        .any(|m| matches!(m, Modifier::Ctrl | Modifier::Alt | Modifier::Super));
    if !has_main {
        return Err(HotKeyRecordError::NeedsModifier);
    }
    Ok(HotKey {
        key: key.into(),
        modifiers,
    })
}

#[cfg(test)]
#[allow(clippy::assert_is_empty)]
mod tests {
    use super::*;

    #[test]
    fn pause_steps() {
        assert_eq!(step_pause(0, true, 500), 1);
        assert_eq!(step_pause(5, true, 500), 10);
        assert_eq!(step_pause(498, true, 500), 500);
        assert_eq!(step_pause(10, false, 500), 5);
        assert_eq!(step_pause(5, false, 500), 4);
        assert_eq!(step_pause(0, false, 500), 0);
    }

    #[test]
    fn clients_and_hot_keys_are_validated() {
        let mut settings = GlobalSettings::default();
        assert!(settings_problems(&settings).is_empty());
        settings.clients.push(settings.clients[0].clone());
        settings.hot_keys.type_clipboard_secret = settings.hot_keys.type_clipboard.clone();
        assert_eq!(
            settings_problems(&settings),
            vec![SettingsProblem::HotKeysCollide, SettingsProblem::InvalidClients]
        );
    }

    #[test]
    fn editable_client_trims() {
        let mut editable = EditableClient::new(&RdpClient::windows_app());
        assert_eq!(editable.titles_text, "Connection Center, Settings");
        editable.titles_text = " A , ,B ".into();
        editable.client_id = " x.y ".into();
        let client = editable.result();
        assert_eq!(client.service_window_titles, ["A", "B"]);
        assert_eq!(client.client_id, "x.y");
    }

    #[test]
    fn recorded_hot_key_needs_a_real_modifier() {
        let only_shift = BTreeSet::from([Modifier::Shift]);
        assert_eq!(
            validate_recorded_hot_key("V", only_shift),
            Err(HotKeyRecordError::NeedsModifier)
        );
        let ok = BTreeSet::from([Modifier::Ctrl, Modifier::Shift]);
        assert!(validate_recorded_hot_key("V", ok).is_ok());
    }
}
