//! Окна сессий и строки списка чатов. Аналог `Contracts.swift` без службы окон.

use uuid::Uuid;

use crate::models::Chat;

/// Запомненное окно: ссылку на него держит служба окон, здесь — непрозрачный номер.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowRef(pub u64);

/// Окно сессии RDP-клиента, как его видит служба окон.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionWindow {
    pub client_id: String,
    pub title: String,
    /// `None` — сессия есть в списке клиента, но окно ещё не запомнено
    /// (пользователь в нём не был с запуска приложения).
    pub window: Option<WindowRef>,
}

impl SessionWindow {
    pub fn new(client_id: impl Into<String>, title: impl Into<String>, window: Option<WindowRef>) -> Self {
        Self {
            client_id: client_id.into(),
            title: title.into(),
            window,
        }
    }
}

/// Строка списка чатов.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRow {
    pub chat: Chat,
    /// Открытое окно чата; `None` — чат неактивен.
    pub session: Option<SessionWindow>,
}

impl ChatRow {
    pub fn id(&self) -> Uuid {
        self.chat.id
    }

    pub fn is_active(&self) -> bool {
        self.session.is_some()
    }

    /// В открытую сессию можно отправить по ссылке на окно или по заголовку.
    pub fn can_send(&self) -> bool {
        self.is_active()
    }

    /// У открытой сессии пока известен только заголовок.
    pub fn needs_visit(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.window.is_none())
    }
}
