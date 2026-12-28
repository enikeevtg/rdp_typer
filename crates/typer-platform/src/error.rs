//! Ошибки служб. Только данные, без текстов для пользователя.

use thiserror::Error;

/// Поиск и подъём окна.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum WindowLookupError {
    /// Службу окон нельзя использовать (нет разрешения, клиент не запущен, ОС не поддерживает).
    #[error("служба окон недоступна")]
    Unavailable,
    /// Под заголовок подошло несколько окон.
    #[error("окно неоднозначно")]
    Ambiguous,
    /// Окно найдено, но фокус не перешёл на него.
    #[error("фокус не перешёл на окно")]
    FocusFailed,
}

/// Запуск подключения.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LaunchError {
    #[error("запуск не поддерживается на этой ОС")]
    Unsupported,
    #[error("клиент не установлен: {client_id}")]
    ClientNotInstalled { client_id: String },
    /// Сохранённых устройств не удалось прочитать (нет разрешения, окно клиента недоступно).
    #[error("список сохранённых устройств недоступен")]
    DevicesUnavailable,
    #[error("устройство не найдено: {0}")]
    DeviceNotFound(String),
    #[error("устройство неоднозначно: {0}")]
    AmbiguousDevice(String),
    #[error("запуск не удался: {0}")]
    Failed(String),
}

/// Сочетания клавиш: ошибка одного действия.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HotKeyError {
    #[error("сочетания не поддерживаются")]
    Unsupported,
    /// Сочетание занято другой программой или системой.
    #[error("сочетание занято")]
    Occupied,
    /// Имя клавиши не распознано.
    #[error("неизвестная клавиша: {0}")]
    UnknownKey(String),
    #[error("не удалось зарегистрировать: {0}")]
    Failed(String),
}

/// Автозапуск.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LoginItemError {
    #[error("автозапуск не поддерживается")]
    Unsupported,
    /// Нужно подтверждение пользователя в системных настройках.
    #[error("нужно разрешение в системных настройках")]
    RequiresApproval,
    #[error("ошибка автозапуска: {0}")]
    Failed(String),
}

/// Хранилище ключа шифрования.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SecretKeyError {
    #[error("хранилище ключей не поддерживается")]
    Unsupported,
    /// Ключа нет, а создавать его не просили.
    #[error("ключ не найден")]
    NotFound,
    /// Пользователь или система отказали в доступе.
    #[error("доступ к ключу запрещён")]
    Denied,
    /// Ключ есть, но не 32 байта.
    #[error("ключ повреждён")]
    Corrupted,
    #[error("ошибка хранилища ключей: {0}")]
    Failed(String),
}

/// Подтверждение доступа (не включает отказ пользователя — это `AuthOutcome::Cancelled`).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AuthError {
    #[error("подтверждение не поддерживается")]
    Unsupported,
    /// Нет ни биометрии, ни пароля.
    #[error("способ подтверждения недоступен")]
    Unavailable,
    #[error("ошибка подтверждения: {0}")]
    Failed(String),
}

/// Режим клавиатуры клиента.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum KeyboardModeError {
    #[error("режимы клавиатуры не поддерживаются")]
    Unsupported,
    #[error("ошибка режима клавиатуры: {0}")]
    Failed(String),
}
