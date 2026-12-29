//! Учётные данные: записи, проверка, шаги набора, настройки подтверждения.

use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use uuid::Uuid;

use crate::models::Chat;
use crate::time;
use crate::typing::{TypingStep, text_steps};

/// Учётные данные следуют за заголовком, даже если открыто несколько одноимённых окон.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CredentialSession {
    pub client_id: String,
    pub title: String,
}

impl CredentialSession {
    pub fn new(client_id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            client_id: client_id.into(),
            title: title.into(),
        }
    }

    pub fn of_chat(chat: &Chat) -> Self {
        Self::new(chat.client_id.clone(), chat.title.clone())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CredentialTransition {
    Tab,
    Enter,
    None,
}

impl CredentialTransition {
    pub const ALL: [Self; 3] = [Self::Tab, Self::Enter, Self::None];

    fn step(self) -> Option<TypingStep> {
        match self {
            Self::Tab => Some(TypingStep::Tab),
            Self::Enter => Some(TypingStep::Return { shift: false }),
            Self::None => None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Credential {
    #[serde(with = "time::uuid_upper")]
    pub id: Uuid,
    pub name: String,
    pub login: String,
    pub password: String,
    pub types_login: bool,
    pub after_login: CredentialTransition,
    pub after_password: CredentialTransition,
    pub records_history: bool,
}

/// Пароль в отладочный вывод не попадает.
impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("login", &self.login)
            .field("password", &"<скрыт>")
            .field("types_login", &self.types_login)
            .field("after_login", &self.after_login)
            .field("after_password", &self.after_password)
            .field("records_history", &self.records_history)
            .finish()
    }
}

impl Default for Credential {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4(),
            name: String::new(),
            login: String::new(),
            password: String::new(),
            types_login: true,
            after_login: CredentialTransition::Tab,
            after_password: CredentialTransition::Tab,
            records_history: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CredentialValidationError {
    #[error("у записи нет имени")]
    MissingName,
    #[error("имена записей совпадают")]
    DuplicateName,
    #[error("у записи «{0}» нет пароля")]
    MissingPassword(String),
    #[error("у записи «{0}» нет логина")]
    MissingLogin(String),
    #[error("в записи «{0}» есть управляющие символы или переводы строк")]
    ControlCharacter(String),
}

impl Credential {
    pub fn typing_steps(&self) -> Vec<TypingStep> {
        let mut steps: Vec<TypingStep> = if self.types_login {
            text_steps(&self.login).collect()
        } else {
            Vec::new()
        };
        if self.types_login {
            steps.extend(self.after_login.step());
        }
        steps.extend(text_steps(&self.password));
        steps.extend(self.after_password.step());
        steps.push(TypingStep::Return { shift: false });
        steps
    }

    /// Обрезает имена и проверяет записи: имя, пароль, логин, символы.
    pub fn validated(records: &[Self]) -> Result<Vec<Self>, CredentialValidationError> {
        let mut names: Vec<String> = Vec::new();
        let mut result = Vec::with_capacity(records.len());
        for record in records {
            let mut record = record.clone();
            record.name = String::from(record.name.trim());
            if record.name.is_empty() {
                return Err(CredentialValidationError::MissingName);
            }
            let folded = record.name.to_lowercase();
            if names.contains(&folded) {
                return Err(CredentialValidationError::DuplicateName);
            }
            if record.password.is_empty() {
                return Err(CredentialValidationError::MissingPassword(record.name));
            }
            if record.types_login && record.login.is_empty() {
                return Err(CredentialValidationError::MissingLogin(record.name));
            }
            let clean = |value: &str| {
                !value.graphemes(true).any(is_newline)
                    && !value
                        .chars()
                        .any(|c| (c as u32) < 32 || (127..=159).contains(&(c as u32)))
            };
            if !clean(&record.password) || (record.types_login && !clean(&record.login)) {
                return Err(CredentialValidationError::ControlCharacter(record.name));
            }
            names.push(folded);
            result.push(record);
        }
        Ok(result)
    }
}

/// `Character.isNewline` из Swift: по первому скаляру графемы.
fn is_newline(grapheme: &str) -> bool {
    matches!(
        grapheme.chars().next(),
        Some('\u{A}'..='\u{D}' | '\u{85}' | '\u{2028}' | '\u{2029}')
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CredentialAuthenticationMode {
    #[default]
    Events,
    Always,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CredentialAuthenticationEvent {
    ApplicationOpen,
    SystemUnlock,
    Inactivity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CredentialAuthenticationSettings {
    pub after_opening: bool,
    pub after_system_unlock: bool,
    pub after_inactivity: bool,
    pub mode: CredentialAuthenticationMode,
}

impl CredentialAuthenticationSettings {
    pub const INACTIVITY_MINUTES: u32 = 15;

    pub fn requires_prompt(&self, events: &[CredentialAuthenticationEvent]) -> bool {
        use CredentialAuthenticationEvent::{ApplicationOpen, Inactivity, SystemUnlock};
        match self.mode {
            CredentialAuthenticationMode::Always => true,
            CredentialAuthenticationMode::Never => false,
            CredentialAuthenticationMode::Events => {
                (self.after_opening && events.contains(&ApplicationOpen))
                    || (self.after_system_unlock && events.contains(&SystemUnlock))
                    || (self.after_inactivity && events.contains(&Inactivity))
            }
        }
    }
}

impl Default for CredentialAuthenticationSettings {
    fn default() -> Self {
        Self {
            after_opening: true,
            after_system_unlock: true,
            after_inactivity: false,
            mode: CredentialAuthenticationMode::Events,
        }
    }
}
