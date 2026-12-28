//! Модели, правила и план набора без ввода-вывода и зависимостей от ОС.
//!
//! Переносится из Swift-модуля `TyperKit` почти один к одному: те же правила
//! сопоставления окон и чатов, те же умолчания при чтении старых файлов.
//! Время (`now`) всегда передаёт вызывающий.

pub mod chat_book;
pub mod credentials;
pub mod hotkey;
pub mod models;
pub mod natural;
pub mod platform;
pub mod rdp_client;
pub mod session;
pub mod settings;
pub mod time;
pub mod typing;

pub use chat_book::ChatBook;
pub use credentials::{
    Credential, CredentialAuthenticationEvent, CredentialAuthenticationMode, CredentialAuthenticationSettings,
    CredentialSession, CredentialTransition, CredentialValidationError,
};
pub use hotkey::{HotKey, HotKeyAction, HotKeyBindings, Modifier};
pub use models::{Chat, ChatSettings, ConnectionMethod, DeliveryResult, Message, MessageSource, Newline};
pub use platform::Platform;
pub use rdp_client::{RdpClient, WINDOWS_APP_CLIENT_ID};
pub use session::{ChatRow, SessionWindow, WindowRef};
pub use settings::GlobalSettings;
pub use time::Date;
pub use typing::{TypingStep, grapheme_len};
