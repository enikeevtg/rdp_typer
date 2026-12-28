//! JSON-файлы приложения, шифрование учётных данных и миграция из 0.1.0.
//!
//! Файлы: `chats.json`, `settings.json` (формат 2, поле `schemaVersion`) и
//! `credentials.json` (формат не менялся с 0.1.0, поля `schemaVersion` нет).
//! Все хранилища берут путь явным параметром; папка по умолчанию — в `paths`.

pub mod chat_store;
pub mod credential_store;
pub mod documents;
pub mod error;
pub mod json_file;
pub mod keycodes;
pub mod migration;
pub mod paths;
pub mod settings_store;

pub use chat_store::ChatStore;
pub use credential_store::{CredentialStore, KeyProvider};
pub use error::{KeyError, StoreError};
pub use migration::{MigrationError, MigrationOutcome, MigrationReport, migrate};
pub use settings_store::SettingsStore;
