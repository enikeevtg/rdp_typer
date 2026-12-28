//! Что и куда набрать; подтверждение длинного текста; продолжение набора.

use typer_core::{
    ChatSettings, CredentialSession, Message, MessageSource, RdpClient, SessionWindow, WindowRef, typing,
};
use uuid::Uuid;

use crate::credentials::CredentialInput;

#[derive(Debug, Clone)]
pub(crate) enum Target {
    /// Поднять окно и набрать в него.
    Raise(SessionWindow),
    /// Набрать в то, что сейчас впереди (сочетание вне сессии).
    Front,
    /// Набрать в конкретное окно сессии, пока оно впереди.
    FrontSession(SessionWindow, WindowRef),
    /// Набирать некуда.
    None,
}

#[derive(Debug, Clone)]
pub(crate) enum HistoryEntry {
    New { secret: bool, source: MessageSource },
    Resend { message_id: Uuid },
}

#[derive(Debug, Clone)]
pub(crate) struct History {
    pub chat_id: Uuid,
    pub entry: HistoryEntry,
}

#[derive(Debug, Clone)]
pub(crate) struct Delivery {
    pub text: String,
    pub settings: ChatSettings,
    pub client: RdpClient,
    pub target: Target,
    /// Куда набирать после подтверждения: окно приложения к этому моменту
    /// впереди, «то, что впереди» уже не цель.
    pub confirmed_target: Target,
    pub switch_keyboard_mode: bool,
    pub wait_for_modifier_release: bool,
    pub history: Option<History>,
    /// Чат, чьё поле очистить, когда окно вышло вперёд.
    pub draft_chat_id: Option<Uuid>,
    pub credential: Option<CredentialInput>,
}

/// Ожидающее подтверждение длинного текста.
#[derive(Debug, Clone, PartialEq)]
pub struct LongTextConfirmation {
    /// Номер подтверждения: устаревшие `confirm`/`cancel` с другим номером игнорируются.
    pub id: u64,
    /// Длина в символах (графемах).
    pub characters: usize,
    /// Оценка времени набора.
    pub seconds: f64,
    /// Порог из настроек, превышенный текстом.
    pub threshold: usize,
}

/// Окно продолжения прерванного набора: остаток текста правится до отправки.
#[derive(Debug, Clone, PartialEq)]
pub struct ResumeReview {
    pub chat_id: Uuid,
    pub session: CredentialSession,
    pub(crate) window: Option<WindowRef>,
    pub message: Message,
    /// Остаток для правки (начальное значение поля).
    pub text: String,
    /// Настройки набора остатка (без обрезки отступов: остаток уже обработан).
    pub settings: ChatSettings,
}

impl ResumeReview {
    /// Набрано символов в прерванной отправке.
    pub fn typed(&self) -> usize {
        match &self.message.result {
            typer_core::DeliveryResult::Stopped { typed, .. } => *typed,
            _ => 0,
        }
    }

    /// Всего шагов в прерванной отправке.
    pub fn stopped_length(&self) -> usize {
        self.message.stopped_length()
    }

    /// Настройки прошлого набора неизвестны: остаток нужно сверить вручную.
    pub fn settings_unknown(&self) -> bool {
        self.message.stopped_settings.is_none()
    }

    /// Символы и оценка времени для текста в поле правки.
    pub fn estimate(&self, text: &str) -> (usize, f64) {
        let characters = typing::grapheme_len(text);
        (characters, typing::estimated_seconds(characters, &self.settings))
    }
}
