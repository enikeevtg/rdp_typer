//! История чата: сообщения, повтор, продолжение набора, закрепление.

use chrono::FixedOffset;
use typer_core::{CredentialSession, DeliveryResult, Message, MessageSource};
use uuid::Uuid;

use crate::delivery::{Delivery, History, HistoryEntry, ResumeReview, Target};
use crate::error::ModelError;
use crate::event::UiRequest;
use crate::model::AppModel;
use crate::views::{
    HistoryItem, HistoryView, MessageActions, PinnedItem, PinnedPanel, is_long, preview_of, shows_send_count,
};

impl AppModel {
    /// Сообщение, чей текст можно использовать повторно.
    fn reusable_message(&self, message_id: Uuid, chat_id: Uuid) -> Option<&Message> {
        self.row(chat_id)?
            .chat
            .messages
            .iter()
            .find(|m| m.id == message_id && m.can_reuse_text())
    }

    /// История для отрисовки. `offset` — часовой пояс пользователя для
    /// разделителей по дням.
    pub fn history(&self, chat_id: Uuid, offset: FixedOffset) -> Option<HistoryView> {
        let row = self.row(chat_id)?;
        let can_send = self.can_send(chat_id);
        let messages = &row.chat.messages;
        let day = |m: &Message| m.date.with_timezone(&offset).date_naive();
        let items = messages
            .iter()
            .enumerate()
            .map(|(index, message)| HistoryItem {
                message: message.clone(),
                starts_day: index == 0 || day(message) != day(&messages[index - 1]),
                actions: MessageActions {
                    reusable: message.can_reuse_text(),
                    resumable: message.can_reuse_text() && matches!(message.result, DeliveryResult::Stopped { .. }),
                    can_send,
                },
                is_long: message.text.as_deref().is_some_and(is_long),
                from_clipboard: message.source == MessageSource::Clipboard,
                shows_send_count: shows_send_count(message),
            })
            .collect();
        Some(HistoryView {
            items,
            pinned: self.pinned_panel(chat_id),
        })
    }

    /// Закреплённые: новые первыми. Показано то, на что указывает курсор.
    pub fn pinned_panel(&self, chat_id: Uuid) -> Option<PinnedPanel> {
        let row = self.row(chat_id)?;
        let items: Vec<PinnedItem> = row
            .chat
            .messages
            .iter()
            .rev()
            .filter(|m| m.is_pinned())
            .map(|m| PinnedItem {
                message_id: m.id,
                date: m.date,
                preview: preview_of(m),
            })
            .collect();
        if items.is_empty() {
            return None;
        }
        let shown = self
            .pinned_cursor
            .get(&chat_id)
            .and_then(|id| items.iter().position(|i| i.message_id == *id))
            .unwrap_or(0);
        Some(PinnedPanel { items, shown })
    }

    /// Переход к закреплённому сообщению номер `index`: возвращает его
    /// идентификатор для прокрутки; следующим в полосе будет показано соседнее.
    pub fn jump_to_pinned(&mut self, chat_id: Uuid, index: usize) -> Option<Uuid> {
        let panel = self.pinned_panel(chat_id)?;
        let target = panel.items.get(index)?.message_id;
        let next = panel.items[(index + 1) % panel.items.len()].message_id;
        self.pinned_cursor.insert(chat_id, next);
        Some(target)
    }

    /// Переход к показанному сейчас (нажатие на саму полосу).
    pub fn jump_to_shown_pinned(&mut self, chat_id: Uuid) -> Option<Uuid> {
        let shown = self.pinned_panel(chat_id)?.shown;
        self.jump_to_pinned(chat_id, shown)
    }

    /// Отправить текст сообщения ещё раз в окно чата.
    pub fn resend(&mut self, message_id: Uuid, chat_id: Uuid) {
        let Some(text) = self
            .reusable_message(message_id, chat_id)
            .and_then(|m| m.text.clone())
            .filter(|t| !t.is_empty())
        else {
            return;
        };
        self.deliver(
            text,
            History {
                chat_id,
                entry: HistoryEntry::Resend { message_id },
            },
            false,
        );
    }

    /// Данные окна продолжения набора; `None` — продолжить нельзя.
    pub fn resume_review(&self, message_id: Uuid, chat_id: Uuid) -> Option<ResumeReview> {
        if !self.can_send(chat_id) {
            return None;
        }
        let row = self.row(chat_id)?;
        let message = self.reusable_message(message_id, chat_id)?;
        if !matches!(message.result, DeliveryResult::Stopped { .. }) {
            return None;
        }
        let mut settings = message.stopped_settings.unwrap_or(row.chat.settings);
        let remaining = message.remaining_text(&settings).unwrap_or_default();
        if remaining.is_empty() && message.stopped_settings.is_some() {
            return None;
        }
        // Остаток уже обработан. Пробелы в его начале могут быть частью строки.
        settings.strip_indent = false;
        Some(ResumeReview {
            chat_id,
            session: CredentialSession::of_chat(&row.chat),
            window: row.session.as_ref().and_then(|s| s.window),
            message: message.clone(),
            text: remaining,
            settings,
        })
    }

    /// Набор остатка (текст — после правки пользователем).
    pub fn resume(&mut self, review: &ResumeReview, text: &str) {
        let valid = !text.is_empty()
            && self.can_send(review.chat_id)
            && self.row(review.chat_id).is_some_and(|row| {
                CredentialSession::of_chat(&row.chat) == review.session
                    && row
                        .session
                        .as_ref()
                        .is_some_and(|s| review.window.is_none() || s.window == review.window)
            })
            && self.reusable_message(review.message.id, review.chat_id) == Some(&review.message);
        let session = self.row(review.chat_id).and_then(|r| r.session.clone());
        let (true, Some(session)) = (valid, session) else {
            self.error = Some(ModelError::ResumeStale);
            return;
        };
        let target = Target::Raise(session.clone());
        let delivery = Delivery {
            text: text.to_owned(),
            settings: review.settings,
            client: self.client_for(&session.client_id),
            target: target.clone(),
            confirmed_target: target.clone(),
            switch_keyboard_mode: self.settings.switch_keyboard_mode,
            wait_for_modifier_release: false,
            history: Some(History {
                chat_id: review.chat_id,
                entry: HistoryEntry::New {
                    secret: false,
                    source: MessageSource::Field,
                },
            }),
            draft_chat_id: None,
            credential: None,
        };
        self.perform(delivery, target);
    }

    /// Текст сообщения — в поле ввода (вместо черновика), чтобы поправить.
    pub fn insert_into_field(&mut self, message_id: Uuid, chat_id: Uuid) {
        if let Some(text) = self.reusable_message(message_id, chat_id).and_then(|m| m.text.clone()) {
            self.set_draft(&text, chat_id);
        }
    }

    /// Просит приложение положить текст сообщения в буфер обмена.
    pub fn copy(&mut self, message_id: Uuid, chat_id: Uuid) {
        if let Some(text) = self.reusable_message(message_id, chat_id).and_then(|m| m.text.clone()) {
            self.ui_requests.push(UiRequest::CopyToClipboard(text));
        }
    }

    pub fn set_message_pinned(&mut self, pinned: bool, message_id: Uuid, chat_id: Uuid) {
        let date = pinned.then(|| self.clock.now());
        self.chats
            .set_message_pinned_at(date, message_id, chat_id, self.settings.history_limit);
        self.refresh_rows();
    }

    pub fn delete_message(&mut self, message_id: Uuid, chat_id: Uuid) {
        self.chats.delete_message(message_id, chat_id);
        self.refresh_rows();
    }
}
