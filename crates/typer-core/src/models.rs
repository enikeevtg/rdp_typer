//! Модели данных приложения. Устройство — docs/design.md.
//!
//! Чтение устойчивое: поле, которого нет в старом файле, берётся по
//! умолчанию (как в Swift-декодерах). Запись — все поля, кроме пустых `Option`.

use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;
use uuid::Uuid;

use crate::rdp_client::WINDOWS_APP_CLIENT_ID;
use crate::time::{self, Date};
use crate::typing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Newline {
    /// Перевод строки — Enter.
    #[default]
    Enter,
    /// Перевод строки — ⇧Enter (чаты, где Enter отправляет сообщение).
    ShiftEnter,
}

/// Настройки чата.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChatSettings {
    pub newline: Newline,
    /// Убирать начальные отступы строк (для IDE с автоотступом).
    pub strip_indent: bool,
    /// Пауза между символами, мс.
    pub delay_ms: u32,
    /// Удержание клавиши между нажатием и отпусканием, мс.
    pub hold_ms: u32,
}

impl Default for ChatSettings {
    fn default() -> Self {
        Self {
            newline: Newline::Enter,
            strip_indent: false,
            delay_ms: 0,
            hold_ms: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MessageSource {
    /// Поле ввода чата.
    Field,
    /// Буфер обмена по сочетанию.
    Clipboard,
    /// Отметка о наборе учётных данных.
    Credential,
}

/// Результат набора. В JSON форма как у синтезированного кодека Swift:
/// `{"finished":{}}`, `{"stopped":{"typed":5,"reason":"…"}}`, `{"failed":{"_0":"…"}}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "DeliveryResultRepr", into = "DeliveryResultRepr")]
pub enum DeliveryResult {
    Finished,
    /// Остановлен пользователем после `typed` символов.
    Stopped {
        typed: usize,
        reason: String,
    },
    Failed(String),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum DeliveryResultRepr {
    Finished {},
    Stopped {
        typed: usize,
        reason: String,
    },
    Failed {
        #[serde(rename = "_0")]
        message: String,
    },
}

impl From<DeliveryResultRepr> for DeliveryResult {
    fn from(repr: DeliveryResultRepr) -> Self {
        match repr {
            DeliveryResultRepr::Finished {} => Self::Finished,
            DeliveryResultRepr::Stopped { typed, reason } => Self::Stopped { typed, reason },
            DeliveryResultRepr::Failed { message } => Self::Failed(message),
        }
    }
}

impl From<DeliveryResult> for DeliveryResultRepr {
    fn from(result: DeliveryResult) -> Self {
        match result {
            DeliveryResult::Finished => Self::Finished {},
            DeliveryResult::Stopped { typed, reason } => Self::Stopped { typed, reason },
            DeliveryResult::Failed(message) => Self::Failed { message },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    #[serde(with = "time::uuid_upper")]
    pub id: Uuid,
    #[serde(with = "time::date")]
    pub date: Date,
    /// `None` — отправлено без сохранения, в истории только отметка.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Длина в символах (графемах).
    pub length: usize,
    pub source: MessageSource,
    pub result: DeliveryResult,
    /// Количество завершённых отправок, включая первую.
    send_count: u32,
    #[serde(with = "time::date_option", skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<Date>,
    /// Настройки последнего прерванного набора сохранённого текста.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped_settings: Option<ChatSettings>,
}

impl Message {
    pub fn new(date: Date, text: Option<String>, length: usize, source: MessageSource, result: DeliveryResult) -> Self {
        let send_count = u32::from(result == DeliveryResult::Finished);
        Self {
            id: Uuid::new_v4(),
            date,
            text,
            length,
            source,
            result,
            send_count,
            pinned_at: None,
            stopped_settings: None,
        }
    }

    pub fn send_count(&self) -> u32 {
        self.send_count
    }

    /// Результат повторной отправки; завершённая прибавляет счётчик.
    pub(crate) fn record_result(&mut self, result: DeliveryResult, stopped_settings: Option<ChatSettings>) {
        if result == DeliveryResult::Finished {
            self.send_count += 1;
        }
        self.result = result;
        self.stopped_settings = stopped_settings;
    }

    pub fn is_secret(&self) -> bool {
        self.text.is_none()
    }

    pub fn can_reuse_text(&self) -> bool {
        self.text.is_some() && self.source != MessageSource::Credential
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned_at.is_some()
    }

    /// Остаток вычисляется по тем же правилам, что применялись при наборе.
    pub fn remaining_text(&self, settings: &ChatSettings) -> Option<String> {
        if !self.can_reuse_text() {
            return None;
        }
        let (Some(text), DeliveryResult::Stopped { typed, .. }) = (&self.text, &self.result) else {
            return None;
        };
        let prepared = typing::prepare(text, self.stopped_settings.as_ref().unwrap_or(settings));
        let rest: String = prepared.graphemes(true).skip(*typed).collect();
        (!rest.is_empty()).then_some(rest)
    }

    pub fn stopped_length(&self) -> usize {
        match (&self.text, &self.stopped_settings) {
            (Some(text), Some(settings)) => typing::grapheme_len(&typing::prepare(text, settings)),
            _ => self.length,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MessageRaw {
    #[serde(with = "time::uuid_upper")]
    id: Uuid,
    #[serde(with = "time::date")]
    date: Date,
    text: Option<String>,
    length: usize,
    source: MessageSource,
    result: DeliveryResult,
    send_count: Option<u32>,
    #[serde(with = "time::date_option", default)]
    pinned_at: Option<Date>,
    stopped_settings: Option<ChatSettings>,
}

impl<'de> Deserialize<'de> for Message {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = MessageRaw::deserialize(d)?;
        // Нет счётчика — старый файл: завершённая отправка считается одной.
        let send_count = raw
            .send_count
            .unwrap_or_else(|| u32::from(raw.result == DeliveryResult::Finished));
        Ok(Self {
            id: raw.id,
            date: raw.date,
            text: raw.text,
            length: raw.length,
            source: raw.source,
            result: raw.result,
            send_count,
            pinned_at: raw.pinned_at,
            stopped_settings: raw.stopped_settings,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionMethod {
    SavedDevice,
    File,
}

/// Чат — окно сессии RDP-клиента. Узнаётся по клиенту и заголовку окна.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chat {
    #[serde(default = "Uuid::new_v4", with = "time::uuid_upper")]
    pub id: Uuid,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub settings: ChatSettings,
    #[serde(default)]
    pub pinned: bool,
    /// Старые первыми.
    #[serde(default)]
    pub messages: Vec<Message>,
    #[serde(with = "time::date_option", default, skip_serializing_if = "Option::is_none")]
    pub last_sent_at: Option<Date>,
    /// Когда окно чата последний раз было открыто — для удаления неактивных.
    /// Нет даты — считаем чат только что виденным, чтобы не удалить историю.
    #[serde(default = "time::now", with = "time::date")]
    pub last_seen_at: Date,
    /// Явно очищенный чат остаётся доступен до истечения срока хранения.
    #[serde(default)]
    pub retains_empty_history: bool,
    /// Путь к файлу подключения этой сессии. Не наследуется новыми чатами.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_file_path: Option<String>,
    /// Явный выбор способа запуска и имя сохранённого устройства Windows App.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_method: Option<ConnectionMethod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_device_name: Option<String>,
}

impl Chat {
    pub fn new(
        client_id: impl Into<String>,
        title: impl Into<String>,
        settings: ChatSettings,
        last_seen_at: Date,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            client_id: client_id.into(),
            title: title.into(),
            settings,
            pinned: false,
            messages: Vec::new(),
            last_sent_at: None,
            last_seen_at,
            retains_empty_history: false,
            connection_file_path: None,
            connection_method: None,
            connection_device_name: None,
        }
    }

    pub fn effective_connection_method(&self) -> ConnectionMethod {
        if self.client_id == WINDOWS_APP_CLIENT_ID {
            self.connection_method.unwrap_or(ConnectionMethod::SavedDevice)
        } else {
            ConnectionMethod::File
        }
    }

    pub fn effective_connection_device_name(&self) -> &str {
        self.connection_device_name.as_deref().unwrap_or(&self.title)
    }

    pub fn has_connection_binding(&self) -> bool {
        self.connection_file_path.is_some()
            || self.connection_device_name.is_some()
            || self.connection_method == Some(ConnectionMethod::SavedDevice)
    }
}
