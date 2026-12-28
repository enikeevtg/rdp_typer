//! Правила списка чатов: сопоставление с открытыми окнами, порядок, история.
//! Правила — docs/design.md, разделы «Как пользоваться» и «История».
//!
//! Здесь только состояние и правила, без файла. Запись на диск и решение,
//! когда писать, — в `typer-store`.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use chrono::TimeDelta;
use uuid::Uuid;

use crate::credentials::CredentialSession;
use crate::models::{Chat, ChatSettings, ConnectionMethod, DeliveryResult, Message};
use crate::natural::natural_cmp;
use crate::session::{ChatRow, SessionWindow, WindowRef};
use crate::settings::GlobalSettings;
use crate::time::{DISTANT_PAST, Date};

#[derive(Debug, Clone, Default)]
pub struct ChatBook {
    /// Все чаты в порядке создания.
    chats: Vec<Chat>,
    /// Окно, к которому чат привязан в этом сеансе. В файл не пишется.
    bindings: HashMap<Uuid, WindowRef>,
    /// Сессия чата по последнему `sync`; нет записи — чат неактивен.
    sessions: HashMap<Uuid, SessionWindow>,
}

impl ChatBook {
    pub fn new(chats: Vec<Chat>) -> Self {
        Self {
            chats,
            bindings: HashMap::new(),
            sessions: HashMap::new(),
        }
    }

    pub fn chats(&self) -> &[Chat] {
        &self.chats
    }

    fn index(&self, chat_id: Uuid) -> Option<usize> {
        self.chats.iter().position(|c| c.id == chat_id)
    }

    // MARK: Список

    /// Сверху закреплённые, ниже остальные по последней отправке (без
    /// отправок — по заголовку), неактивные после активных.
    pub fn rows(&self) -> Vec<ChatRow> {
        let mut sorted: Vec<&Chat> = self.chats.iter().collect();
        sorted.sort_by(|a, b| self.compare(a, b));
        sorted.into_iter().map(|chat| self.row(chat)).collect()
    }

    fn row(&self, chat: &Chat) -> ChatRow {
        ChatRow {
            chat: chat.clone(),
            session: self.sessions.get(&chat.id).cloned(),
        }
    }

    fn compare(&self, a: &Chat, b: &Chat) -> Ordering {
        let active = |chat: &Chat| self.sessions.contains_key(&chat.id);
        // Закреплённые и активные раньше: `true` идёт первым.
        b.pinned
            .cmp(&a.pinned)
            .then_with(|| active(b).cmp(&active(a)))
            .then_with(|| match (a.last_sent_at, b.last_sent_at) {
                (Some(x), Some(y)) => y.cmp(&x),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            })
            .then_with(|| natural_cmp(&a.title, &b.title))
            .then_with(|| a.id.cmp(&b.id))
    }

    /// Чат открытого окна (для сочетания).
    pub fn row_for(&self, session: &SessionWindow) -> Option<ChatRow> {
        let active = || self.chats.iter().filter(|c| self.sessions.contains_key(&c.id));
        let window_of = |chat: &Chat| self.sessions.get(&chat.id).and_then(|s| s.window);
        if let Some(window) = session.window
            && let Some(chat) = active().find(|c| window_of(c) == Some(window))
        {
            return Some(self.row(chat));
        }
        // Чат, привязанный к другому окну, чужой, даже если заголовки совпали.
        active()
            .find(|c| {
                c.client_id == session.client_id
                    && c.title == session.title
                    && (session.window.is_none() || window_of(c).is_none())
            })
            .map(|chat| self.row(chat))
    }

    // MARK: Сведение с окнами

    /// Сводит чаты с открытыми окнами: находит или создаёт чаты, обновляет
    /// заголовки, удаляет пустые неактивные и старые неактивные с историей.
    /// Чаты из `retaining` (с учётными данными) и с привязкой подключения
    /// остаются, у них очищается только старая история. `preferring` — чаты,
    /// которым отдаётся единственное новое окно с тем же заголовком.
    #[allow(clippy::too_many_lines)]
    pub fn sync(
        &mut self,
        open: &[SessionWindow],
        settings: &GlobalSettings,
        now: Date,
        retaining: &HashSet<CredentialSession>,
        preferring: &HashSet<Uuid>,
    ) {
        // Настройки новых чатов берутся по состоянию до этого sync: после него
        // у всех активных lastSeenAt одинаков и «последнего» не выбрать.
        let snapshot = self.chats.clone();
        let mut claimed: HashMap<Uuid, SessionWindow> = HashMap::new();
        let mut matched: HashSet<usize> = HashSet::new();

        // 1. Окно, к которому чат уже привязан; заголовок мог измениться.
        for (i, session) in open.iter().enumerate() {
            let Some(window) = session.window else { continue };
            let Some(index) = self
                .chats
                .iter()
                .position(|c| self.bindings.get(&c.id) == Some(&window) && !claimed.contains_key(&c.id))
            else {
                continue;
            };
            claimed.insert(self.chats[index].id, session.clone());
            matched.insert(i);
            self.chats[index].title.clone_from(&session.title);
        }

        // 2. Тот же клиент и заголовок, чат ещё не занят другой открытой сессией.
        // При запуске файла предпочитаем выбранный чат, если новое окно одно.
        let mut unmatched_counts: HashMap<CredentialSession, usize> = HashMap::new();
        if !preferring.is_empty() {
            for (_, session) in open.iter().enumerate().filter(|(i, _)| !matched.contains(i)) {
                *unmatched_counts
                    .entry(CredentialSession::new(session.client_id.clone(), session.title.clone()))
                    .or_default() += 1;
            }
        }
        for (i, session) in open.iter().enumerate() {
            if matched.contains(&i) {
                continue;
            }
            let same_session = |chat: &Chat, claimed: &HashMap<Uuid, SessionWindow>| {
                !claimed.contains_key(&chat.id) && chat.client_id == session.client_id && chat.title == session.title
            };
            let identity = CredentialSession::new(session.client_id.clone(), session.title.clone());
            let preferred: Vec<usize> = if unmatched_counts.get(&identity) == Some(&1) {
                (0..self.chats.len())
                    .filter(|&ix| preferring.contains(&self.chats[ix].id) && same_session(&self.chats[ix], &claimed))
                    .collect()
            } else {
                Vec::new()
            };
            let index = if preferred.len() == 1 {
                Some(preferred[0])
            } else {
                self.chats.iter().position(|c| same_session(c, &claimed))
            };
            let Some(index) = index else { continue };
            claimed.insert(self.chats[index].id, session.clone());
            matched.insert(i);
        }

        // 3. Новый чат: настройки последнего чата клиента или по умолчанию.
        for (i, session) in open.iter().enumerate() {
            if matched.contains(&i) {
                continue;
            }
            let chat = Chat::new(
                session.client_id.clone(),
                session.title.clone(),
                inherited_settings(&session.client_id, &snapshot, settings),
                now,
            );
            claimed.insert(chat.id, session.clone());
            self.chats.push(chat);
        }

        for chat in &mut self.chats {
            if claimed.contains_key(&chat.id) {
                chat.last_seen_at = now;
            }
        }

        // Привязки и сессии — только у открытых окон.
        self.bindings = claimed
            .iter()
            .filter_map(|(id, s)| s.window.map(|w| (*id, w)))
            .collect();
        self.sessions = claimed;

        // У сессии с учётными данными или привязанным подключением очищается
        // старая история, а чат остаётся.
        let limit = TimeDelta::try_seconds(i64::from(settings.inactive_chat_days) * 86_400).unwrap_or(TimeDelta::MAX);
        let kept = std::mem::take(&mut self.chats)
            .into_iter()
            .filter_map(|mut chat| {
                if self.sessions.contains_key(&chat.id) {
                    return Some(chat);
                }
                let expired = now - chat.last_seen_at > limit;
                if !(retaining.contains(&CredentialSession::of_chat(&chat)) || chat.has_connection_binding()) {
                    let empty = chat.messages.is_empty() && !chat.retains_empty_history;
                    return if empty || expired { None } else { Some(chat) };
                }
                if expired {
                    chat.messages.clear();
                    chat.last_sent_at = None;
                }
                Some(chat)
            })
            .collect();
        self.chats = kept;

        // Заголовок открытого чата мог измениться. Записи старого заголовка
        // остаются доступны из списка, пока такое окно не появится снова.
        let existing: HashSet<CredentialSession> = self.chats.iter().map(CredentialSession::of_chat).collect();
        let mut missing: Vec<&CredentialSession> = retaining.iter().filter(|s| !existing.contains(*s)).collect();
        missing.sort();
        for session in missing {
            self.chats.push(Chat::new(
                session.client_id.clone(),
                session.title.clone(),
                inherited_settings(&session.client_id, &snapshot, settings),
                now,
            ));
        }
    }

    /// `sync` без учётных данных и без предпочтений.
    pub fn sync_simple(&mut self, open: &[SessionWindow], settings: &GlobalSettings, now: Date) {
        self.sync(open, settings, now, &HashSet::new(), &HashSet::new());
    }

    // MARK: Изменения
    // Каждое изменение возвращает `false`, если чата или сообщения нет.

    /// Добавляет сообщение и оставляет до `limit` последних незакреплённых сообщений.
    pub fn append(&mut self, message: Message, chat_id: Uuid, limit: usize, now: Date) -> bool {
        let Some(index) = self.index(chat_id) else { return false };
        let chat = &mut self.chats[index];
        chat.last_sent_at = Some(message.date);
        chat.messages.push(message);
        trim_history(&mut chat.messages, limit);
        chat.last_seen_at = now;
        true
    }

    /// Обновляет результат повторной отправки существующего сообщения.
    pub fn record_resend(
        &mut self,
        result: DeliveryResult,
        message_id: Uuid,
        chat_id: Uuid,
        now: Date,
        stopped_settings: Option<ChatSettings>,
    ) -> bool {
        let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) else {
            return false;
        };
        let Some(message) = chat.messages.iter_mut().find(|m| m.id == message_id) else {
            return false;
        };
        message.record_result(result, stopped_settings);
        chat.last_sent_at = Some(now);
        chat.last_seen_at = now;
        true
    }

    /// Закрепляет сообщение. При снятии закрепления снова применяется лимит.
    pub fn set_message_pinned_at(&mut self, date: Option<Date>, message_id: Uuid, chat_id: Uuid, limit: usize) -> bool {
        let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) else {
            return false;
        };
        let Some(message) = chat.messages.iter_mut().find(|m| m.id == message_id) else {
            return false;
        };
        if message.is_pinned() == date.is_some() {
            return false;
        }
        message.pinned_at = date;
        if date.is_none() {
            trim_history(&mut chat.messages, limit);
        }
        true
    }

    pub fn delete_message(&mut self, message_id: Uuid, chat_id: Uuid) -> bool {
        let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) else {
            return false;
        };
        let before = chat.messages.len();
        chat.messages.retain(|m| m.id != message_id);
        chat.messages.len() != before
    }

    pub fn clear_history(&mut self, chat_id: Uuid) -> bool {
        let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) else {
            return false;
        };
        chat.messages.clear();
        chat.last_sent_at = None;
        chat.retains_empty_history = true;
        true
    }

    pub fn delete_chat(&mut self, chat_id: Uuid) -> bool {
        let Some(index) = self.index(chat_id) else { return false };
        self.chats.remove(index);
        self.bindings.remove(&chat_id);
        self.sessions.remove(&chat_id);
        true
    }

    pub fn set_pinned(&mut self, pinned: bool, chat_id: Uuid) -> bool {
        let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) else {
            return false;
        };
        chat.pinned = pinned;
        true
    }

    pub fn update_settings(&mut self, settings: ChatSettings, chat_id: Uuid) -> bool {
        let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) else {
            return false;
        };
        chat.settings = settings;
        true
    }

    pub fn update_connection_file(&mut self, path: Option<String>, chat_id: Uuid) -> bool {
        let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) else {
            return false;
        };
        chat.connection_file_path = path;
        chat.connection_method = Some(ConnectionMethod::File);
        true
    }

    pub fn update_connection_method(
        &mut self,
        method: ConnectionMethod,
        device_name: Option<String>,
        chat_id: Uuid,
    ) -> bool {
        let Some(chat) = self.chats.iter_mut().find(|c| c.id == chat_id) else {
            return false;
        };
        chat.connection_method = Some(method);
        if method == ConnectionMethod::SavedDevice {
            chat.connection_device_name = device_name;
        }
        true
    }
}

/// Настройки последнего по `max(lastSentAt, lastSeenAt)` чата клиента. При
/// равенстве — тот, у кого позже отправка, затем позже созданный.
fn inherited_settings(client: &str, chats: &[Chat], defaults: &GlobalSettings) -> ChatSettings {
    let key = |chat: &Chat| chat.last_sent_at.unwrap_or(DISTANT_PAST).max(chat.last_seen_at);
    let mut best: Option<&Chat> = None;
    for chat in chats.iter().filter(|c| c.client_id == client) {
        let Some(current) = best else {
            best = Some(chat);
            continue;
        };
        let (a, b) = (key(chat), key(current));
        let sent = |c: &Chat| c.last_sent_at.unwrap_or(DISTANT_PAST);
        if a > b || (a == b && sent(chat) >= sent(current)) {
            best = Some(chat);
        }
    }
    best.map_or(defaults.default_chat_settings, |chat| chat.settings)
}

/// Оставляет `limit` (не меньше одного) последних незакреплённых сообщений;
/// закреплённые не считаются и не удаляются.
fn trim_history(messages: &mut Vec<Message>, limit: usize) {
    let mut excess = messages
        .iter()
        .filter(|m| !m.is_pinned())
        .count()
        .saturating_sub(limit.max(1));
    if excess == 0 {
        return;
    }
    messages.retain(|message| {
        if excess > 0 && !message.is_pinned() {
            excess -= 1;
            return false;
        }
        true
    });
}
