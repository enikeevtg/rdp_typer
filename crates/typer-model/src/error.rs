//! Ошибки и причины для показа пользователю: только данные, перевод в приложении.

use std::path::PathBuf;

use typer_platform::{LaunchError, StopReason, TypingError, WindowLookupError};

use crate::credentials::CredentialError;

/// Почему в чат сейчас нельзя отправить.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockReason {
    /// Запись RDP-сессии удалена.
    ChatRemoved,
    Typing,
    /// Идёт переход к окну сессии или запуск подключения.
    ShowingSessionWindow,
    /// Ожидается подтверждение длинного текста.
    PendingConfirmation,
    /// Нет разрешения «Универсальный доступ».
    NoAccessibility,
    SessionClosed,
}

/// Ошибка в полосе над историей (`AppModel::banners().error`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    /// Сессия чата изменилась, пока был открыт диалог очистки или удаления.
    SessionChanged,
    SessionOrCredentialsChanged,
    /// Выбран не файл `.rdp`.
    NotRdpFile,
    /// Отправка из поля заблокирована.
    NotSent(BlockReason),
    /// Клиента сессии нет в настройках приложения.
    ClientNotConfigured,
    SavedDeviceNeedsAccessibility,
    DeviceNameMissing,
    ConnectionFileMissing {
        title: String,
    },
    ConnectionFailed {
        title: String,
        error: LaunchError,
    },
    /// Окно сессии не появилось за отведённое время после запуска.
    WindowNotAppeared {
        title: String,
    },
    Window {
        error: WindowLookupError,
        title: String,
    },
    /// Не удалось определить окно, куда набирать (сочетание вне сессии).
    NoFrontApplication,
    /// Набор по сочетанию вне сессии отменён: после подтверждения окно не вернуть.
    NoTargetWindow,
    TypingFailed(TypingError),
    /// Сессия или сообщение изменились, пока было открыто окно продолжения набора.
    ResumeStale,
    /// Действие с учётными данными не удалось.
    Credential(CredentialError),
    /// Чат удалён, а учётные данные его сессии остались.
    HistoryDeletedCredentialsKept(CredentialError),
    /// Набор записи остановлен: поля в окне сессии нужно проверить.
    CredentialInputStopped(StopReason),
}

/// Проблема файла хранилища, разобранная из текста `typer-store`, чтобы
/// интерфейс мог показать её на своём языке. Хранилище отдаёт только готовую
/// русскую строку, поэтому разбор привязан к её шаблонам (см. тесты).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageIssue {
    /// Повреждённый файл сохранён под другим именем.
    Recovered { backup: String },
    /// Файл не прочитан (или другой версии); запись заблокирована.
    Read { file: String, message: String },
    /// Файл не записан.
    Write { file: String, message: String },
    /// Текст не распознан: показывать как есть.
    Other(String),
}

impl StorageIssue {
    /// Разбирает строку `storage_issue()` хранилища.
    pub fn parse(text: &str) -> Self {
        const RECOVERED: &str = "Повреждённый файл сохранён как «";
        const READ: &str = "Не удалось прочитать «";
        const WRITE: &str = "Не удалось сохранить «";
        const READ_HINT: &str = "После устранения ошибки перезапустите приложение. ";
        if let Some(rest) = text.strip_prefix(RECOVERED)
            && let Some(backup) = rest.strip_suffix("».")
        {
            return Self::Recovered {
                backup: backup.to_owned(),
            };
        }
        if let Some(rest) = text.strip_prefix(READ)
            && let Some((file, tail)) = rest.split_once("». ")
        {
            let message = tail.strip_prefix(READ_HINT).unwrap_or(tail);
            return Self::Read {
                file: file.to_owned(),
                message: message.to_owned(),
            };
        }
        if let Some(rest) = text.strip_prefix(WRITE)
            && let Some((file, message)) = rest.split_once("». ")
        {
            return Self::Write {
                file: file.to_owned(),
                message: message.to_owned(),
            };
        }
        Self::Other(text.to_owned())
    }
}

/// Проблемы запуска, которые интерфейс показывает постоянно.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupIssue {
    /// Данные 0.1.0 не перенесены; файлы остались как были, изменения этого
    /// сеанса не сохраняются. `message` — текст ошибки миграции.
    MigrationFailed { backup_dir: PathBuf, message: String },
}

#[cfg(test)]
mod storage_issue_tests {
    use super::StorageIssue;

    #[test]
    fn parses_store_texts() {
        assert_eq!(
            StorageIssue::parse("Повреждённый файл сохранён как «chats.json.broken»."),
            StorageIssue::Recovered {
                backup: "chats.json.broken".into()
            }
        );
        assert_eq!(
            StorageIssue::parse(
                "Не удалось прочитать «settings.json». После устранения ошибки перезапустите приложение. denied"
            ),
            StorageIssue::Read {
                file: "settings.json".into(),
                message: "denied".into()
            }
        );
        assert_eq!(
            StorageIssue::parse("Не удалось сохранить «chats.json». disk full"),
            StorageIssue::Write {
                file: "chats.json".into(),
                message: "disk full".into()
            }
        );
        assert_eq!(StorageIssue::parse("что-то"), StorageIssue::Other("что-то".into()));
    }
}
