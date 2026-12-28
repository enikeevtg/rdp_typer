//! Хранилище чатов: правила — в `typer_core::ChatBook`, здесь файл и решение,
//! когда его писать.

use std::collections::HashSet;
use std::path::PathBuf;

use chrono::TimeDelta;
use typer_core::{
    Chat, ChatBook, ChatRow, ChatSettings, ConnectionMethod, CredentialSession, Date, DeliveryResult, GlobalSettings,
    Message, SessionWindow,
};
use uuid::Uuid;

use crate::documents::{decode_chats, encode_chats};
use crate::json_file::JsonFile;

/// Чтобы не писать файл при каждом опросе окон, изменение одного
/// `lastSeenAt` сохраняется не чаще раза в эту паузу.
pub const TOUCH_SAVE_INTERVAL: TimeDelta = TimeDelta::seconds(60);

#[derive(Debug)]
pub struct ChatStore {
    book: ChatBook,
    file: JsonFile,
    /// Когда последний раз писали файл из-за одного лишь `lastSeenAt`.
    last_touch_save: Option<Date>,
    needs_sync_save: bool,
}

impl ChatStore {
    /// `path` = `None` — только в памяти. Битый файл переименовывается в
    /// `<имя>.broken`, список начинается пустым.
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut file = JsonFile::new(path);
        let chats = file.load(decode_chats).unwrap_or_default();
        Self {
            book: ChatBook::new(chats),
            file,
            last_touch_save: None,
            needs_sync_save: false,
        }
    }

    /// Все чаты в порядке создания.
    pub fn chats(&self) -> &[Chat] {
        self.book.chats()
    }

    pub fn storage_issue(&self) -> Option<String> {
        self.file.issue()
    }

    pub fn rows(&self) -> Vec<ChatRow> {
        self.book.rows()
    }

    pub fn row_for(&self, session: &SessionWindow) -> Option<ChatRow> {
        self.book.row_for(session)
    }

    // MARK: Сведение с окнами

    pub fn sync(
        &mut self,
        sessions: &[SessionWindow],
        settings: &GlobalSettings,
        now: Date,
        retaining: &HashSet<CredentialSession>,
        preferring: &HashSet<Uuid>,
    ) {
        let before = self.book.chats().to_vec();
        self.book.sync(sessions, settings, now, retaining, preferring);
        self.persist_after_sync(&before, now);
    }

    /// `sync` без учётных данных и без предпочтений.
    pub fn sync_simple(&mut self, sessions: &[SessionWindow], settings: &GlobalSettings, now: Date) {
        self.sync(sessions, settings, now, &HashSet::new(), &HashSet::new());
    }

    fn persist_after_sync(&mut self, before: &[Chat], now: Date) {
        if self.file.path().is_none() || !(self.needs_sync_save || before != self.book.chats()) {
            return;
        }
        let touch_due = self
            .last_touch_save
            .is_none_or(|last| now - last >= TOUCH_SAVE_INTERVAL);
        if !(self.needs_sync_save || touch_due || differs_beyond_last_seen(before, self.book.chats())) {
            return;
        }
        // Список окон живёт независимо от диска. Повторяем запись при следующей синхронизации.
        self.needs_sync_save = !self.file.save(|| encode_chats(self.book.chats()));
        if !self.needs_sync_save {
            self.last_touch_save = Some(now);
        }
    }

    // MARK: Изменения
    // Изменение применяется к копии; состояние меняется, только если файл записан.

    fn commit(&mut self, change: impl FnOnce(&mut ChatBook) -> bool) -> bool {
        let mut next = self.book.clone();
        if !change(&mut next) || !self.file.save(|| encode_chats(next.chats())) {
            return false;
        }
        self.book = next;
        self.needs_sync_save = false;
        true
    }

    /// Добавляет сообщение и оставляет до `limit` последних незакреплённых сообщений.
    pub fn append(&mut self, message: Message, chat_id: Uuid, limit: usize, now: Date) -> bool {
        self.commit(|book| book.append(message, chat_id, limit, now))
    }

    pub fn record_resend(
        &mut self,
        result: DeliveryResult,
        message_id: Uuid,
        chat_id: Uuid,
        now: Date,
        stopped_settings: Option<ChatSettings>,
    ) -> bool {
        self.commit(|book| book.record_resend(result, message_id, chat_id, now, stopped_settings))
    }

    pub fn set_message_pinned_at(&mut self, date: Option<Date>, message_id: Uuid, chat_id: Uuid, limit: usize) -> bool {
        self.commit(|book| book.set_message_pinned_at(date, message_id, chat_id, limit))
    }

    pub fn delete_message(&mut self, message_id: Uuid, chat_id: Uuid) -> bool {
        self.commit(|book| book.delete_message(message_id, chat_id))
    }

    pub fn clear_history(&mut self, chat_id: Uuid) -> bool {
        self.commit(|book| book.clear_history(chat_id))
    }

    pub fn delete_chat(&mut self, chat_id: Uuid) -> bool {
        self.commit(|book| book.delete_chat(chat_id))
    }

    pub fn set_pinned(&mut self, pinned: bool, chat_id: Uuid) -> bool {
        self.commit(|book| book.set_pinned(pinned, chat_id))
    }

    pub fn update_settings(&mut self, settings: ChatSettings, chat_id: Uuid) -> bool {
        self.commit(|book| book.update_settings(settings, chat_id))
    }

    pub fn update_connection_file(&mut self, path: Option<String>, chat_id: Uuid) -> bool {
        self.commit(|book| book.update_connection_file(path, chat_id))
    }

    pub fn update_connection_method(
        &mut self,
        method: ConnectionMethod,
        device_name: Option<String>,
        chat_id: Uuid,
    ) -> bool {
        self.commit(|book| book.update_connection_method(method, device_name, chat_id))
    }
}

/// Отличаются ли списки чем-то, кроме `lastSeenAt`.
fn differs_beyond_last_seen(before: &[Chat], after: &[Chat]) -> bool {
    before.len() != after.len()
        || before.iter().zip(after).any(|(a, b)| {
            let mut b = b.clone();
            b.last_seen_at = a.last_seen_at;
            *a != b
        })
}
