//! Ошибки хранилищ.

use std::path::PathBuf;

use typer_core::CredentialValidationError;

/// Ошибка получения ключа шифрования от платформенного хранилища.
pub type KeyError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("ошибка файла «{}»: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("файл «{}» не разобран: {source}", path.display())]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    /// Ошибка чтения при открытии: запись заблокирована, чтобы файл можно было восстановить.
    #[error("файл учётных данных не прочитан при открытии: {0}")]
    ReadBlocked(String),
    #[error("файл учётных данных повреждён")]
    InvalidIndex,
    #[error("не удалось расшифровать или зашифровать записи")]
    Crypto,
    #[error(transparent)]
    Validation(#[from] CredentialValidationError),
    #[error("ключ шифрования недоступен: {0}")]
    Key(#[source] KeyError),
}
