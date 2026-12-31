//! Тексты причин в сохраняемом результате отправки.
//!
//! `DeliveryResult::Stopped/Failed` хранит строку в `chats.json` и показывается
//! в истории как есть. Поэтому приложение даёт модели `Localizer` при запуске:
//! строка пишется на языке интерфейса в момент отправки (как в 0.1.0).

use typer_platform::{StopReason, TypingError};

pub trait Localizer: Send + Sync {
    fn stop_reason(&self, reason: StopReason) -> String;
    fn typing_error(&self, error: &TypingError) -> String;
    /// Отметка в истории после набора записи: «Введены учётные данные «имя»».
    fn credential_entered(&self, name: &str) -> String;
    /// Причина в системном запросе подтверждения доступа.
    fn credential_auth_reason(&self) -> String;
}

/// Русские тексты 0.1.0 (по умолчанию и для тестов).
#[derive(Debug, Clone, Copy, Default)]
pub struct RussianReasons;

impl Localizer for RussianReasons {
    fn stop_reason(&self, reason: StopReason) -> String {
        match reason {
            StopReason::UserKey => "нажата клавиша",
            StopReason::UserModifier => "нажат модификатор",
            StopReason::MouseClick => "клик мыши",
            StopReason::FocusLost => "окно RDP потеряло фокус",
            StopReason::StopRequested => "остановлено пользователем",
        }
        .to_owned()
    }

    fn typing_error(&self, error: &TypingError) -> String {
        match error {
            TypingError::AlreadyTyping => "Уже идёт набор".to_owned(),
            TypingError::PermissionDenied => "Нет разрешения на отправку нажатий («Универсальный доступ»)".to_owned(),
            TypingError::ClientNotFrontmost => "Окно клиента не впереди".to_owned(),
            TypingError::KeyboardModeFailed => "Не удалось переключить режим клавиатуры".to_owned(),
            TypingError::EventCreationFailed => "Не удалось создать источник событий клавиатуры".to_owned(),
            TypingError::TargetElevated => {
                "Окно клиента запущено от администратора: запустите RDP Typer с теми же правами".to_owned()
            }
            TypingError::Unsupported => "Набор не поддерживается на этой ОС".to_owned(),
            TypingError::Other(message) => message.clone(),
        }
    }

    fn credential_entered(&self, name: &str) -> String {
        format!("Введены учётные данные «{name}»")
    }

    fn credential_auth_reason(&self) -> String {
        "Открыть учётные данные RDP Typer".to_owned()
    }
}
