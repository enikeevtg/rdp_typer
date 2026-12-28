//! Место для учётных данных (этап 5): сейчас заглушка без записей.
//!
//! Что подключается в модель:
//! * `Credentials::retained_sessions` передаётся в `ChatStore::sync` как
//!   `retaining`;
//! * `Credentials::count` — в диалоги очистки и удаления чата;
//! * `Delivery::credential` — набор записи вместо текста;
//! * `AppModel::finish_credential_input` — итог такого набора.

use std::collections::HashSet;

use typer_core::{CredentialSession, TypingStep};
use uuid::Uuid;

use crate::model::AppModel;
use typer_platform::TypingOutcome;

#[derive(Debug, Default)]
pub struct Credentials {}

impl Credentials {
    /// Сессии с сохранёнными записями: их чаты не удаляются при очистке.
    pub fn retained_sessions(&self) -> HashSet<CredentialSession> {
        HashSet::new()
    }

    /// Сколько записей у заголовка сессии.
    pub fn count(&self, _session: &CredentialSession) -> usize {
        0
    }
}

/// Набор записи учётных данных вместо обычного текста.
#[derive(Debug, Clone)]
pub struct CredentialInput {
    pub chat_id: Uuid,
    pub session: CredentialSession,
    pub steps: Vec<TypingStep>,
    /// Имя записи для отметки в истории; `None` — не отмечать.
    pub history_name: Option<String>,
}

impl AppModel {
    /// Итог набора учётных данных. Этап 5.
    #[allow(clippy::unused_self)]
    pub(crate) fn finish_credential_input(&mut self, _input: &CredentialInput, _outcome: &TypingOutcome) {}
}
