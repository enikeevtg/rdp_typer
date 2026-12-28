//! Ошибки и причины для показа пользователю: только данные, перевод в приложении.

use std::path::PathBuf;

use typer_platform::{LaunchError, TypingError, WindowLookupError};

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
}

/// Проблемы запуска, которые интерфейс показывает постоянно.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupIssue {
    /// Данные 0.1.0 не перенесены; файлы остались как были, изменения этого
    /// сеанса не сохраняются. `message` — текст ошибки миграции.
    MigrationFailed { backup_dir: PathBuf, message: String },
}
