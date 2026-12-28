//! Данные для отрисовки экранов. Всё без текстов: перевод — дело интерфейса.

use std::ops::RangeInclusive;

use typer_core::{ChatRow, Date, Message, MessageSource};
use typer_platform::{PermissionState, TypingProgress};
use uuid::Uuid;

use crate::error::{BlockReason, ModelError, StartupIssue};

/// Фильтр списка чатов. Хранится в модели; сохранение между запусками — на приложении.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SidebarFilter {
    #[default]
    All,
    Open,
    Closed,
}

impl SidebarFilter {
    pub fn includes(self, row: &ChatRow) -> bool {
        match self {
            Self::All => true,
            Self::Open => row.is_active(),
            Self::Closed => !row.is_active(),
        }
    }
}

/// Настройки внешнего вида, которые приложение хранит между запусками.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiPrefs {
    pub filter: SidebarFilter,
    pub sidebar_collapsed: bool,
    pub sidebar_width: f64,
}

impl UiPrefs {
    pub const SIDEBAR_WIDTH_RANGE: RangeInclusive<f64> = 190.0..=400.0;
    pub const SIDEBAR_COLLAPSED_WIDTH: f64 = 44.0;
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            filter: SidebarFilter::All,
            sidebar_collapsed: false,
            sidebar_width: 250.0,
        }
    }
}

/// Состояние окна чата.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowStatus {
    /// Запущено подключение, окна пока нет.
    Connecting,
    Closed,
    /// Окно найдено по заголовку, ссылка появится после перехода к нему.
    NeedsVisit,
    Open,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarRow {
    pub chat_id: Uuid,
    /// Пустой заголовок интерфейс заменяет надписью «без заголовка».
    pub title: String,
    pub client_name: String,
    pub pinned: bool,
    pub active: bool,
    pub status: WindowStatus,
    pub selected: bool,
}

/// Что показать вместо пустого списка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarEmpty {
    NoClosed,
    NoOpen { client_names: Vec<String> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SidebarView {
    pub filter: SidebarFilter,
    pub collapsed: bool,
    pub width: f64,
    pub rows: Vec<SidebarRow>,
    pub empty: Option<SidebarEmpty>,
}

/// Доступность пунктов контекстного меню строки.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct ChatMenu {
    pub active: bool,
    pub pinned: bool,
    pub can_open_session: bool,
    pub can_clear_history: bool,
    pub can_delete_credentials: bool,
    pub can_delete_chat: bool,
    pub credential_count: usize,
}

/// Шапка выбранного чата.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatHeader {
    pub chat_id: Uuid,
    pub title: String,
    pub pinned: bool,
    pub client_name: String,
    pub status: WindowStatus,
    /// Кнопка «показать окно» (иначе «подключиться»).
    pub active: bool,
    pub can_open_session: bool,
}

/// Что можно сделать с сообщением.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageActions {
    /// Есть текст для повтора, копирования и вставки в поле.
    pub reusable: bool,
    /// Показывать «продолжить набор» (прерванный набор сохранённого текста).
    pub resumable: bool,
    /// Включены повтор и продолжение: сейчас можно отправлять.
    pub can_send: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct HistoryItem {
    pub message: Message,
    /// Перед сообщением — разделитель с датой (первое сообщение или другой день).
    pub starts_day: bool,
    pub actions: MessageActions,
    /// Длинное сообщение сворачивается: больше 800 символов или 10 и более строк.
    pub is_long: bool,
    pub from_clipboard: bool,
    /// Показывать счётчик отправок («×3»).
    pub shows_send_count: bool,
}

/// Строка закреплённого сообщения (первые 160 символов, пробелы сжаты).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinnedPreview {
    Text(String),
    /// Отправлено без сохранения.
    Secret {
        length: usize,
    },
    /// Одни пробелы.
    Blank {
        length: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedItem {
    pub message_id: Uuid,
    pub date: Date,
    pub preview: PinnedPreview,
}

/// Полоса закреплённых: новые первыми, `shown` — какое показано сейчас.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedPanel {
    pub items: Vec<PinnedItem>,
    pub shown: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryView {
    /// Старые первыми.
    pub items: Vec<HistoryItem>,
    pub pinned: Option<PinnedPanel>,
}

/// Поле ввода чата.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputView {
    pub text: String,
    /// Длина текста в символах (графемах).
    pub characters: usize,
    /// Начальные отступы набираются (кнопка отступов включена).
    pub indent_enabled: bool,
    /// Включён замок «без сохранения».
    pub secret_locked: bool,
    /// Почему отправить нельзя; `None` — можно.
    pub block: Option<BlockReason>,
    /// Идёт подъём окна или набор: кнопка отправки занята.
    pub sending_locked: bool,
}

/// Ход набора в полосе над историей.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypingBanner {
    /// Окно выходит вперёд.
    Focusing,
    Progress(TypingProgress),
}

/// Полосы над историей, сверху вниз.
#[derive(Debug, Clone, PartialEq)]
pub struct Banners {
    /// Не выдано что-то из разрешений.
    pub missing_permissions: Option<PermissionState>,
    pub startup: Vec<StartupIssue>,
    pub chat_storage_issue: Option<String>,
    pub settings_storage_issue: Option<String>,
    pub error: Option<ModelError>,
    pub typing: Option<TypingBanner>,
}

pub(crate) fn preview_of(message: &Message) -> PinnedPreview {
    let Some(text) = &message.text else {
        return PinnedPreview::Secret { length: message.length };
    };
    let head: String = text.chars().take(160).collect();
    let preview = head.split_whitespace().collect::<Vec<_>>().join(" ");
    if preview.is_empty() {
        PinnedPreview::Blank { length: message.length }
    } else {
        PinnedPreview::Text(preview)
    }
}

pub(crate) fn is_long(text: &str) -> bool {
    text.chars().count() > 800 || text.chars().filter(|&c| c == '\n').count() >= 10
}

pub(crate) fn shows_send_count(message: &Message) -> bool {
    message.source != MessageSource::Credential
}
