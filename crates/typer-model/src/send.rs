//! Отправка: поле ввода, подтверждение длинного текста, подъём окна, набор, сочетания.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use typer_core::{
    ChatSettings, CredentialSession, DeliveryResult, Message, MessageSource, RdpClient, SessionWindow, WindowRef,
    typing,
};
use typer_platform::{TypingOutcome, TypingProgress, TypingRequest, WindowLookupError};
use uuid::Uuid;

use crate::delivery::{Delivery, History, HistoryEntry, LongTextConfirmation, Target};
use crate::error::ModelError;
use crate::event::{ModelEvent, OpId, UiRequest};
use crate::model::{AppModel, Pending, Phase, Showing};
use crate::views::InputView;
use typer_core::HotKeyAction;

impl AppModel {
    /// Идёт отправка: подъём окна или набор.
    pub fn is_typing(&self) -> bool {
        !matches!(self.phase, Phase::Idle)
    }

    pub fn progress(&self) -> Option<TypingProgress> {
        self.progress
    }

    // MARK: Поле ввода

    pub fn draft(&self, chat_id: Uuid) -> &str {
        self.drafts.get(&chat_id).map_or("", String::as_str)
    }

    pub fn set_draft(&mut self, text: &str, chat_id: Uuid) {
        if text.is_empty() {
            self.drafts.remove(&chat_id);
        } else {
            self.drafts.insert(chat_id, text.to_owned());
        }
    }

    pub fn is_secret_locked(&self, chat_id: Uuid) -> bool {
        self.secret_locks.contains(&chat_id)
    }

    pub fn set_secret_lock(&mut self, locked: bool, chat_id: Uuid) {
        if locked {
            self.secret_locks.insert(chat_id);
        } else {
            self.secret_locks.remove(&chat_id);
        }
    }

    pub fn input(&self, chat_id: Uuid) -> Option<InputView> {
        let row = self.row(chat_id)?;
        let text = self.draft(chat_id).to_owned();
        Some(InputView {
            characters: typing::grapheme_len(&text),
            text,
            indent_enabled: !row.chat.settings.strip_indent,
            secret_locked: self.is_secret_locked(chat_id),
            block: self.send_block_reason(chat_id),
            sending_locked: self.is_typing(),
        })
    }

    /// Отправка из поля. `secret` — ⌥⌘Enter; замок у поля действует так же.
    /// Отправить нельзя — причина в ошибке.
    pub fn send(&mut self, chat_id: Uuid, secret: bool) {
        let text = self.draft(chat_id).to_owned();
        if text.is_empty() {
            return;
        }
        if let Some(reason) = self.send_block_reason(chat_id) {
            self.error = Some(ModelError::NotSent(reason));
            return;
        }
        let secret = secret || self.is_secret_locked(chat_id);
        self.deliver(
            text,
            History {
                chat_id,
                entry: HistoryEntry::New {
                    secret,
                    source: MessageSource::Field,
                },
            },
            true,
        );
    }

    pub(crate) fn deliver(&mut self, text: String, history: History, clears_draft: bool) {
        let chat_id = history.chat_id;
        if !self.can_send(chat_id) {
            return;
        }
        let Some(row) = self.row(chat_id) else { return };
        let Some(session) = row.session.clone() else { return };
        let delivery = Delivery {
            text,
            settings: row.chat.settings,
            client: self.client_for(&row.chat.client_id),
            target: Target::Raise(session.clone()),
            confirmed_target: Target::Raise(session),
            switch_keyboard_mode: self.settings.switch_keyboard_mode,
            wait_for_modifier_release: false,
            history: Some(history),
            draft_chat_id: clears_draft.then_some(chat_id),
            credential: None,
        };
        self.request(delivery, false);
    }

    // MARK: Подтверждение

    pub fn pending_confirmation(&self) -> Option<&LongTextConfirmation> {
        self.pending.as_ref().map(|p| &p.confirmation)
    }

    /// Длинный текст — сначала подтверждение, короткий — сразу.
    pub(crate) fn request(&mut self, delivery: Delivery, from_hot_key: bool) {
        let count = typing::grapheme_len(&delivery.text);
        if count <= self.settings.confirm_threshold {
            let target = delivery.target.clone();
            self.perform(delivery, target);
            return;
        }
        // После подтверждения вернуть окно нечем — отказ сразу, без вопроса.
        if matches!(delivery.confirmed_target, Target::None) {
            self.perform(delivery, Target::None);
            return;
        }
        let confirmation = LongTextConfirmation {
            id: self.next_confirmation_id(),
            characters: count,
            seconds: typing::estimated_seconds(count, &delivery.settings),
            threshold: self.settings.confirm_threshold,
        };
        self.pending = Some(Pending { confirmation, delivery });
        if from_hot_key {
            self.ui_requests.push(UiRequest::OpenMainWindow);
        }
    }

    /// Согласие на длинный текст. Номер устаревшего запроса игнорируется.
    pub fn confirm(&mut self, confirmation_id: u64) {
        if self.pending.as_ref().map(|p| p.confirmation.id) != Some(confirmation_id) {
            return;
        }
        if let Some(pending) = self.pending.take() {
            let target = pending.delivery.confirmed_target.clone();
            self.perform(pending.delivery, target);
        }
    }

    /// Отказ от длинного текста: ничего не набирается, черновик остаётся.
    pub fn cancel_pending_confirmation(&mut self, confirmation_id: u64) {
        if self.pending.as_ref().map(|p| p.confirmation.id) == Some(confirmation_id) {
            self.pending = None;
        }
    }

    // MARK: Подъём окна и набор

    pub(crate) fn perform(&mut self, delivery: Delivery, target: Target) {
        if self.is_typing() {
            return;
        }
        match target {
            Target::None => self.error = Some(ModelError::NoTargetWindow),
            Target::Front => self.type_delivery(delivery, None),
            Target::FrontSession(session, window) => self.type_delivery(delivery, Some((&session, window))),
            Target::Raise(session) => {
                let op = self.next_op();
                self.error = None;
                self.cancelled_while_focusing = false;
                self.phase = Phase::Focusing {
                    op,
                    delivery,
                    session: session.clone(),
                };
                let sink = self.sink.clone();
                self.backend.windows.raise_session(
                    &session,
                    Box::new(move |result| sink(ModelEvent::WindowRaised { op, result })),
                );
            }
        }
    }

    /// Итог `raise_session`: для отправки или для кнопки «показать окно».
    pub(crate) fn window_raised(&mut self, op: OpId, result: Result<WindowRef, WindowLookupError>) {
        if matches!(self.showing, Some(Showing::Raise { op: o, .. }) if o == op) {
            let Some(Showing::Raise { session, .. }) = self.showing.take() else {
                return;
            };
            if let Err(error) = result {
                self.report(error, &session);
            }
            return;
        }
        if !matches!(self.phase, Phase::Focusing { op: o, .. } if o == op) {
            return;
        }
        let Phase::Focusing { delivery, session, .. } = std::mem::replace(&mut self.phase, Phase::Idle) else {
            return;
        };
        if self.cancelled_while_focusing {
            return;
        }
        let window = match result {
            Ok(window) => window,
            Err(error) => {
                self.report(error, &session);
                return;
            }
        };
        let chat_id = delivery
            .credential
            .as_ref()
            .map(|c| c.chat_id)
            .or_else(|| delivery.history.as_ref().map(|h| h.chat_id));
        if let Some(id) = chat_id
            && self.row(id).and_then(|r| r.session.as_ref()).and_then(|s| s.window) != Some(window)
        {
            self.report(WindowLookupError::Unavailable, &session);
            return;
        }
        if let Some(chat_id) = delivery.draft_chat_id
            && self.drafts.get(&chat_id) == Some(&delivery.text)
        {
            self.drafts.remove(&chat_id);
            self.secret_locks.remove(&chat_id);
        }
        self.type_delivery(delivery, Some((&session, window)));
    }

    /// Начинает набор. `target` — окно сессии, за фокусом которого следим;
    /// `None` — набор в то, что впереди (по сочетанию вне сессии).
    fn type_delivery(&mut self, delivery: Delivery, target: Option<(&SessionWindow, WindowRef)>) {
        let op = self.next_op();
        self.error = None;
        let total = delivery.credential.as_ref().map_or_else(
            || typing::make(&delivery.text, &delivery.settings).len(),
            |c| c.steps.len(),
        );
        let progress = TypingProgress { typed: 0, total };
        self.progress = Some(progress);
        self.backend.status.show_progress(0, total);

        let mut request = TypingRequest::new(&delivery.text, delivery.settings, delivery.client.clone());
        request.switch_keyboard_mode = delivery.switch_keyboard_mode;
        request.wait_for_modifier_release = delivery.wait_for_modifier_release;
        request.credential_steps = delivery.credential.as_ref().map(|c| c.steps.clone());
        if let Some((session, window)) = target {
            let identity = delivery.credential.as_ref().map_or_else(
                || CredentialSession::new(&session.client_id, &session.title),
                |c| c.session.clone(),
            );
            let windows = self.backend.windows.clone();
            request.target_process = windows.process_of(window);
            // Набор записи идёт, только пока доступ открыт.
            let unlocked = delivery.credential.is_some().then(|| self.credentials.unlocked_flag());
            request.verify_focus = Some(Arc::new(move || {
                unlocked.as_ref().is_none_or(|flag| flag.load(Ordering::SeqCst))
                    && windows.is_focused(window, &identity)
            }));
        }

        self.phase = Phase::Typing {
            op,
            delivery,
            handle: None,
        };
        let progress_sink = self.sink.clone();
        let done_sink = self.sink.clone();
        let handle = self.backend.typist.start(
            request,
            Arc::new(move |progress| progress_sink(ModelEvent::TypingProgress { op, progress })),
            Box::new(move |outcome| done_sink(ModelEvent::TypingFinished { op, outcome })),
        );
        if let Phase::Typing { handle: slot, .. } = &mut self.phase {
            *slot = Some(handle);
        }
    }

    pub(crate) fn typing_progress(&mut self, op: OpId, progress: TypingProgress) {
        if matches!(self.phase, Phase::Typing { op: o, .. } if o == op) {
            self.progress = Some(progress);
            self.backend.status.show_progress(progress.typed, progress.total);
        }
    }

    pub(crate) fn finish_typing(&mut self, op: OpId, outcome: TypingOutcome) {
        if !matches!(self.phase, Phase::Typing { op: o, .. } if o == op) {
            return;
        }
        let Phase::Typing { delivery, .. } = std::mem::replace(&mut self.phase, Phase::Idle) else {
            return;
        };
        self.progress = None;
        self.backend.status.show_idle();
        if let Some(input) = &delivery.credential {
            self.finish_credential_input(input, &outcome);
        } else if let Some(history) = &delivery.history {
            let result = self.delivery_result(&outcome);
            self.record_delivery(&delivery, history, result);
        }
        if let TypingOutcome::Failed(error) = outcome {
            self.error = Some(ModelError::TypingFailed(error));
        }
    }

    fn delivery_result(&self, outcome: &TypingOutcome) -> DeliveryResult {
        match outcome {
            TypingOutcome::Finished => DeliveryResult::Finished,
            TypingOutcome::Stopped { typed, reason } => DeliveryResult::Stopped {
                typed: *typed,
                reason: self.localizer.stop_reason(*reason),
            },
            TypingOutcome::Failed(error) => DeliveryResult::Failed(self.localizer.typing_error(error)),
        }
    }

    fn record_delivery(&mut self, delivery: &Delivery, history: &History, result: DeliveryResult) {
        let date = self.clock.now();
        let stopped_settings: Option<ChatSettings> =
            matches!(result, DeliveryResult::Stopped { .. }).then_some(delivery.settings);
        match &history.entry {
            HistoryEntry::New { secret, source } => {
                let mut message = Message::new(
                    date,
                    (!secret).then(|| delivery.text.clone()),
                    typing::grapheme_len(&delivery.text),
                    *source,
                    result,
                );
                message.stopped_settings = if *secret { None } else { stopped_settings };
                let saved = self
                    .chats
                    .append(message, history.chat_id, self.settings.history_limit, date);
                if !saved
                    && !secret
                    && let Some(chat_id) = delivery.draft_chat_id
                    && !self.drafts.contains_key(&chat_id)
                {
                    self.drafts.insert(chat_id, delivery.text.clone());
                }
            }
            HistoryEntry::Resend { message_id } => {
                self.chats
                    .record_resend(result, *message_id, history.chat_id, date, stopped_settings);
            }
        }
        self.refresh_rows();
    }

    /// Остановка набора (кнопка, пункт меню значка).
    pub fn stop(&mut self) {
        match &self.phase {
            Phase::Typing {
                handle: Some(handle), ..
            } => handle.stop(),
            Phase::Focusing { .. } => {
                self.cancelled_while_focusing = true;
                self.backend.typist.stop();
            }
            _ => self.backend.typist.stop(),
        }
    }

    // MARK: Сочетания

    /// Набор буфера обмена в окно впереди.
    pub(crate) fn handle_hot_key(&mut self, action: HotKeyAction) {
        if self.recording_hot_key || self.is_typing() || self.showing.is_some() || self.pending.is_some() {
            return;
        }
        let Some(text) = self.backend.clipboard.read_string().filter(|t| !t.is_empty()) else {
            return;
        };
        let secret = action == HotKeyAction::TypeClipboardSecret;

        if let Some(session) = self.backend.windows.frontmost_session() {
            let Some(window) = session.window else {
                self.report(WindowLookupError::Unavailable, &session);
                return;
            };
            self.sync_sessions();
            let row = self.chats.row_for(&session);
            let delivery = Delivery {
                text,
                settings: row
                    .as_ref()
                    .map_or(self.settings.default_chat_settings, |r| r.chat.settings),
                client: self.client_for(&session.client_id),
                target: Target::FrontSession(session.clone(), window),
                confirmed_target: Target::Raise(session),
                switch_keyboard_mode: self.settings.switch_keyboard_mode,
                wait_for_modifier_release: true,
                history: row.map(|r| History {
                    chat_id: r.id(),
                    entry: HistoryEntry::New {
                        secret,
                        source: MessageSource::Clipboard,
                    },
                }),
                draft_chat_id: None,
                credential: None,
            };
            self.request(delivery, true);
            return;
        }

        // Впереди не сессия: настройки по умолчанию, без режима и истории.
        // Адреса процесса нет: без проверки фокуса нажатия идут в общий поток ввода.
        let Some(app) = self.backend.windows.frontmost_application() else {
            self.error = Some(ModelError::NoFrontApplication);
            return;
        };
        let delivery = Delivery {
            text,
            settings: self.settings.default_chat_settings,
            client: RdpClient {
                client_id: app.client_id,
                name: app.name,
                service_window_titles: Vec::new(),
                has_keyboard_modes: false,
            },
            target: Target::Front,
            confirmed_target: Target::None,
            switch_keyboard_mode: false,
            wait_for_modifier_release: true,
            history: None,
            draft_chat_id: None,
            credential: None,
        };
        self.request(delivery, true);
    }
}
