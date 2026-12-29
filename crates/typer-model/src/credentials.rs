//! Учётные данные: доступ (подтверждение, блокировка, простой), редактор записей
//! сессии и набор записи вместо текста. Порт `CredentialAccess.swift` и частей
//! `AppModel.swift`.
//!
//! # Как пользоваться из интерфейса
//!
//! * Доступно ли вообще: [`AppModel::credentials_available`]. На ОС без
//!   хранилища ключа или подтверждения (Windows, Linux в 0.2.0) всё выключено:
//!   записей нет, действия ничего не делают и не дают ошибок. Интерфейс эти
//!   возможности просто не показывает.
//! * Состояние замка: [`AppModel::credential_access`]. Кнопка с ключом зовёт
//!   [`AppModel::unlock_credentials`]. Если нужен запрос подтверждения, ответ
//!   придёт позже событием; когда доступ открыт, модель кладёт
//!   [`UiRequest::CredentialAccessGranted`], и интерфейс показывает меню
//!   записей ([`AppModel::credential_choices`]).
//! * Выбор записи в меню — [`AppModel::send_credential`]; «Настроить…» —
//!   [`AppModel::open_credential_editor`].
//! * Редактор: [`AppModel::credential_editor`] отдаёт состояние, действия —
//!   `select_credential`, `start_adding_credential`, `update_credential`,
//!   `set_credential_revealed`, `save_credential_selection`, `remove_credential`.
//!   Ошибки сохранения и удаления возвращаются вызывающему (показать рядом с
//!   полями), а не кладутся в полосу над историей.
//! * Блокировка снаружи: [`AppModel::lock_credentials`] (экран заблокирован,
//!   смена пользователя, закрытие главного окна — `ApplicationOpen`).
//!
//! Тексты — дело приложения: модель отдаёт [`CredentialError`], а то, что
//! пишется в историю («Введены учётные данные «…»») и показывается в запросе
//! подтверждения, берёт у [`crate::Localizer`].
//!
//! Простой считается по [`crate::Clock`]; проверка идёт в `tick` и при каждом
//! действии с учётными данными. Набор записи простой не считает.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::TimeDelta;
use typer_core::{
    Credential, CredentialAuthenticationEvent, CredentialAuthenticationMode, CredentialAuthenticationSettings,
    CredentialSession, CredentialValidationError, Date, DeliveryResult, Message, MessageSource, TypingStep,
};
use typer_platform::{AuthError, AuthOutcome, SecretKeyError, SecretKeyStore, TypingOutcome};
use typer_store::{CredentialStore, KeyError, KeyProvider, StoreError};
use uuid::Uuid;

use crate::delivery::{Delivery, Target};
use crate::error::ModelError;
use crate::event::{ModelEvent, OpId, UiRequest};
use crate::model::{AppModel, Phase};

/// Почему действие с учётными данными не удалось. Только данные: перевод в приложении.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialError {
    /// Возможность выключена на этой ОС. Интерфейс не должен до этого доходить.
    Unavailable,
    /// Доступ закрыт: нужно открыть его кнопкой с ключом.
    Locked,
    /// Открыт редактор другой сессии: его нужно сохранить или закрыть.
    EditorInUse,
    /// Запись не прошла проверку.
    Validation(CredentialValidationError),
    /// Ключ шифрования недоступен.
    Key(SecretKeyError),
    /// Файл учётных данных не прочитан при открытии; запись заблокирована.
    FileUnreadable(String),
    /// Файл повреждён или не расшифровался.
    Corrupted,
    /// Файл не прочитан или не записан.
    Io(String),
    /// Не удалось подтвердить доступ (не отказ пользователя).
    Auth(AuthError),
}

impl From<StoreError> for CredentialError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Validation(error) => Self::Validation(error),
            StoreError::Key(source) => match source.downcast::<SecretKeyError>() {
                Ok(key) => Self::Key(*key),
                Err(other) => Self::Io(other.to_string()),
            },
            StoreError::ReadBlocked(message) => Self::FileUnreadable(message),
            StoreError::InvalidIndex | StoreError::Crypto | StoreError::Json { .. } => Self::Corrupted,
            StoreError::Io { source, .. } => Self::Io(source.to_string()),
        }
    }
}

/// Замок учётных данных.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialAccessState {
    /// Возможность выключена на этой ОС.
    Unavailable,
    Locked,
    /// Ждём ответа на запрос подтверждения.
    Authenticating,
    Unlocked,
}

/// Что вышло из [`AppModel::unlock_credentials`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockStart {
    /// Доступ открыт без запроса.
    Unlocked,
    /// Показан запрос подтверждения; итог — `UiRequest::CredentialAccessGranted` или тишина при отказе.
    Prompting,
    /// Запрос уже идёт.
    Busy,
    /// Не открылся; причина в `error()`.
    Failed,
    /// Возможность выключена.
    Unavailable,
}

/// Пункт меню или список записей редактора.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialChoice {
    pub id: Uuid,
    /// Имя записи. У новой записи без имени пустое: интерфейс пишет «Новая запись».
    pub name: String,
    /// Запись ещё не сохранена.
    pub is_new: bool,
}

/// Поле, которое редактор может показывать открытым.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialField {
    Login,
    Password,
}

/// Редактор записей одной сессии. Меняется только через методы `AppModel`.
#[derive(Debug, Clone)]
pub struct CredentialEditor {
    session: CredentialSession,
    saved: Vec<Credential>,
    new_record: Option<Credential>,
    edits: HashMap<Uuid, Credential>,
    shows_login: bool,
    shows_password: bool,
    selected: Option<Uuid>,
}

impl CredentialEditor {
    fn new(session: CredentialSession, records: Vec<Credential>) -> Self {
        Self {
            selected: records.first().map(|r| r.id),
            session,
            saved: records,
            new_record: None,
            edits: HashMap::new(),
            shows_login: false,
            shows_password: false,
        }
    }

    pub fn session(&self) -> &CredentialSession {
        &self.session
    }

    /// Сохранённые записи (без правок и новой записи).
    pub fn saved_records(&self) -> &[Credential] {
        &self.saved
    }

    /// Сохранённые записи и, последней, новая.
    pub fn choices(&self) -> Vec<CredentialChoice> {
        let mut choices: Vec<CredentialChoice> = self
            .saved
            .iter()
            .map(|r| CredentialChoice {
                id: r.id,
                name: r.name.clone(),
                is_new: false,
            })
            .collect();
        if let Some(new) = &self.new_record {
            choices.push(CredentialChoice {
                id: new.id,
                name: new.name.clone(),
                is_new: true,
            });
        }
        choices
    }

    pub fn selected_id(&self) -> Option<Uuid> {
        self.selected
    }

    /// Выбрана новая, ещё не сохранённая запись.
    pub fn is_creating(&self) -> bool {
        self.new_record.as_ref().is_some_and(|n| Some(n.id) == self.selected)
    }

    /// Выбранная запись с несохранёнными правками.
    pub fn selected_record(&self) -> Option<&Credential> {
        if self.is_creating() {
            return self.new_record.as_ref();
        }
        let id = self.selected?;
        self.edits.get(&id).or_else(|| self.saved.iter().find(|r| r.id == id))
    }

    pub fn shows_login(&self) -> bool {
        self.shows_login
    }

    pub fn shows_password(&self) -> bool {
        self.shows_password
    }

    fn conceal(&mut self) {
        self.shows_login = false;
        self.shows_password = false;
    }

    fn select(&mut self, id: Option<Uuid>) {
        if self.selected != id {
            self.selected = id;
            self.conceal();
        }
    }

    fn start_adding(&mut self) {
        let draft = self.new_record.get_or_insert_with(Credential::default);
        let id = draft.id;
        self.select(Some(id));
    }

    fn update_selection(&mut self, updated: Credential) {
        if self.selected != Some(updated.id) {
            return;
        }
        if self.is_creating() {
            self.new_record = Some(updated);
        } else {
            self.edits.insert(updated.id, updated);
        }
    }

    /// Записи сессии для сохранения: выбранная запись с правками, остальные как были.
    fn records_with_selection(&self) -> Option<Vec<Credential>> {
        let record = self.selected_record()?.clone();
        Some(if self.is_creating() {
            let mut all = self.saved.clone();
            all.push(record);
            all
        } else {
            self.saved
                .iter()
                .map(|r| if r.id == record.id { record.clone() } else { r.clone() })
                .collect()
        })
    }

    fn did_save_selection(&mut self, records: Vec<Credential>) {
        let Some(selected) = self.selected else { return };
        if self.is_creating() {
            self.new_record = None;
        }
        self.edits.remove(&selected);
        self.saved = records;
        self.conceal();
    }

    fn did_remove(&mut self, id: Uuid, records: Vec<Credential>) {
        let Some(index) = self.choices().iter().position(|c| c.id == id) else {
            return;
        };
        if self.new_record.as_ref().is_some_and(|n| n.id == id) {
            self.new_record = None;
        }
        self.edits.remove(&id);
        self.saved = records;
        if self.selected == Some(id) {
            let remaining = self.choices();
            let next = remaining
                .get(index.min(remaining.len().saturating_sub(1)))
                .map(|c| c.id);
            self.select(next);
        }
    }
}

/// Ключ шифрования из службы бэкенда для `CredentialStore`.
pub(crate) struct BackendKey(Arc<dyn SecretKeyStore>);

impl KeyProvider for BackendKey {
    fn key(&self, create: bool) -> Result<[u8; 32], KeyError> {
        self.0.key(create).map_err(|e| Box::new(e) as KeyError)
    }
}

/// Состояние доступа и редактор. Выключено (нет хранилища) — пустая оболочка.
pub struct Credentials {
    store: Option<CredentialStore<BackendKey>>,
    unlocked: bool,
    /// Копия `unlocked` для проверки фокуса, которая зовётся не на главном потоке.
    unlocked_flag: Arc<AtomicBool>,
    auth_op: Option<OpId>,
    pending_authentication: HashSet<CredentialAuthenticationEvent>,
    editor: Option<CredentialEditor>,
    last_activity: Option<Date>,
    was_typing: bool,
}

impl Credentials {
    /// Без возможности: нет файла или бэкенд не умеет хранить ключ и подтверждать доступ.
    pub(crate) fn disabled() -> Self {
        Self::with_store(None)
    }

    pub(crate) fn open(path: PathBuf, keys: Arc<dyn SecretKeyStore>) -> Self {
        Self::with_store(Some(CredentialStore::open(path, BackendKey(keys))))
    }

    fn with_store(store: Option<CredentialStore<BackendKey>>) -> Self {
        Self {
            store,
            unlocked: false,
            unlocked_flag: Arc::new(AtomicBool::new(false)),
            auth_op: None,
            pending_authentication: HashSet::from([CredentialAuthenticationEvent::ApplicationOpen]),
            editor: None,
            last_activity: None,
            was_typing: false,
        }
    }

    /// Сессии с сохранёнными записями: их чаты не удаляются при очистке.
    pub fn retained_sessions(&self) -> HashSet<CredentialSession> {
        self.store.as_ref().map_or_default(CredentialStore::sessions)
    }

    /// Сколько записей у заголовка сессии.
    pub fn count(&self, session: &CredentialSession) -> usize {
        self.store.as_ref().map_or(0, |s| s.count(session))
    }

    pub(crate) fn unlocked_flag(&self) -> Arc<AtomicBool> {
        self.unlocked_flag.clone()
    }

    fn set_unlocked(&mut self, unlocked: bool) {
        self.unlocked = unlocked;
        self.unlocked_flag.store(unlocked, Ordering::SeqCst);
    }

    /// Хранилище для тестов: заполнить записи напрямую, как в Swift-тестах.
    #[cfg(test)]
    pub(crate) fn store_mut(&mut self) -> &mut CredentialStore<BackendKey> {
        self.store.as_mut().expect("учётные данные выключены")
    }
}

/// Набор записи учётных данных вместо обычного текста.
#[derive(Debug, Clone)]
pub struct CredentialInput {
    pub chat_id: Uuid,
    pub session: CredentialSession,
    pub steps: Vec<TypingStep>,
    /// Имя записи для отметки в истории; `None` — не отмечать.
    pub history_name: Option<String>,
}

impl AppModel {
    // MARK: Состояние

    /// Учётные данные работают на этой ОС (хранилище ключа и подтверждение доступа есть).
    pub fn credentials_available(&self) -> bool {
        self.credentials.store.is_some()
    }

    pub fn credential_access(&self) -> CredentialAccessState {
        if !self.credentials_available() {
            CredentialAccessState::Unavailable
        } else if self.credentials.auth_op.is_some() {
            CredentialAccessState::Authenticating
        } else if self.credentials.unlocked {
            CredentialAccessState::Unlocked
        } else {
            CredentialAccessState::Locked
        }
    }

    pub fn credential_editor(&self) -> Option<&CredentialEditor> {
        self.credentials.editor.as_ref()
    }

    /// Идёт набор записи (подъём окна или набор): простой не считается.
    pub(crate) fn is_typing_credentials(&self) -> bool {
        match &self.phase {
            Phase::Idle => false,
            Phase::Focusing { delivery, .. } | Phase::Typing { delivery, .. } => delivery.credential.is_some(),
        }
    }

    // MARK: Доступ

    /// Открывает доступ: по политике подтверждение запрашивается или нет.
    pub fn unlock_credentials(&mut self) -> UnlockStart {
        if !self.credentials_available() {
            return UnlockStart::Unavailable;
        }
        if self.credentials.auth_op.is_some() {
            return UnlockStart::Busy;
        }
        self.lock_credentials_if_idle();
        let requires_prompt = self.settings.credential_authentication.requires_prompt(
            &self
                .credentials
                .pending_authentication
                .iter()
                .copied()
                .collect::<Vec<_>>(),
        );
        if self.credentials.unlocked && !requires_prompt {
            self.renew_credential_activity();
            return UnlockStart::Unlocked;
        }
        if !requires_prompt {
            return self.finish_unlock(false);
        }
        let op = self.next_op();
        self.credentials.auth_op = Some(op);
        let sink = self.sink.clone();
        let reason = self.localizer.credential_auth_reason();
        self.backend.user_auth.authenticate(
            &reason,
            Box::new(move |result| sink(ModelEvent::CredentialAuthFinished { op, result })),
        );
        UnlockStart::Prompting
    }

    /// Итог запроса подтверждения. Устаревший (после блокировки) игнорируется.
    pub(crate) fn credential_auth_finished(&mut self, op: OpId, result: Result<AuthOutcome, AuthError>) {
        if self.credentials.auth_op != Some(op) {
            return;
        }
        self.credentials.auth_op = None;
        match result {
            Ok(AuthOutcome::Granted) => {
                self.finish_unlock(true);
            }
            Ok(AuthOutcome::Cancelled) => {}
            Err(error) => self.error = Some(ModelError::Credential(CredentialError::Auth(error))),
        }
    }

    fn finish_unlock(&mut self, prompted: bool) -> UnlockStart {
        let Some(store) = self.credentials.store.as_mut() else {
            return UnlockStart::Unavailable;
        };
        if let Err(error) = store.unlock() {
            self.error = Some(ModelError::Credential(error.into()));
            return UnlockStart::Failed;
        }
        if prompted {
            self.credentials.pending_authentication.clear();
        } else {
            self.credentials
                .pending_authentication
                .remove(&CredentialAuthenticationEvent::Inactivity);
        }
        self.credentials.set_unlocked(true);
        self.renew_credential_activity();
        if prompted {
            self.ui_requests.push(UiRequest::CredentialAccessGranted);
            UnlockStart::Prompting
        } else {
            UnlockStart::Unlocked
        }
    }

    /// Закрывает доступ: забывает ключ, прячет поля, останавливает набор записи.
    /// Правки в редакторе остаются.
    pub fn lock_credentials(&mut self, event: CredentialAuthenticationEvent) {
        if !self.credentials_available() {
            return;
        }
        self.credentials.pending_authentication.insert(event);
        self.credentials.set_unlocked(false);
        if self.credentials.auth_op.take().is_some() {
            self.backend.user_auth.cancel();
        }
        if let Some(store) = self.credentials.store.as_mut() {
            store.lock();
        }
        if let Some(editor) = self.credentials.editor.as_mut() {
            editor.conceal();
        }
        if self.is_typing_credentials() {
            self.stop();
        }
        self.ui_requests.push(UiRequest::CredentialAccessLocked);
    }

    /// Действие пользователя с учётными данными: продлевает простой.
    /// `false` — доступ закрыт (в том числе только что по простою).
    pub fn note_credential_activity(&mut self) -> bool {
        self.lock_credentials_if_idle();
        if !self.credentials.unlocked {
            return false;
        }
        self.renew_credential_activity();
        true
    }

    fn idle_deadline(&self) -> Option<Date> {
        let policy = self.settings.credential_authentication;
        if policy.mode != CredentialAuthenticationMode::Events || !policy.after_inactivity {
            return None;
        }
        let minutes = i64::from(CredentialAuthenticationSettings::INACTIVITY_MINUTES);
        self.credentials.last_activity.map(|t| t + TimeDelta::minutes(minutes))
    }

    /// Простой истёк: закрыть доступ. Набор записи простоем не считается.
    pub(crate) fn lock_credentials_if_idle(&mut self) {
        if self.is_typing_credentials() {
            return;
        }
        if let Some(deadline) = self.idle_deadline()
            && self.clock.now() >= deadline
        {
            self.credentials.last_activity = None;
            self.lock_credentials(CredentialAuthenticationEvent::Inactivity);
        }
    }

    fn renew_credential_activity(&mut self) {
        self.credentials.last_activity = Some(self.clock.now());
    }

    /// После каждого события и действия: набор записи кончился — простой считается заново.
    pub(crate) fn track_credential_typing(&mut self) {
        let typing = self.is_typing_credentials();
        if self.credentials.was_typing && !typing && self.credentials.unlocked {
            self.renew_credential_activity();
        }
        self.credentials.was_typing = typing;
    }

    // MARK: Список и редактор

    /// Записи сессии для меню; ошибка — в полосе над историей.
    pub fn credential_choices(&mut self, session: &CredentialSession) -> Option<Vec<CredentialChoice>> {
        match self.credential_records(session) {
            Ok(records) => Some(
                records
                    .into_iter()
                    .map(|r| CredentialChoice {
                        id: r.id,
                        name: r.name,
                        is_new: false,
                    })
                    .collect(),
            ),
            Err(CredentialError::Unavailable) => None,
            Err(error) => {
                self.error = Some(ModelError::Credential(error));
                None
            }
        }
    }

    fn credential_records(&mut self, session: &CredentialSession) -> Result<Vec<Credential>, CredentialError> {
        let store = self.credentials.store.as_mut().ok_or(CredentialError::Unavailable)?;
        if !self.credentials.unlocked {
            return Err(CredentialError::Locked);
        }
        Ok(store.records(session)?)
    }

    /// Открывает редактор сессии (или тот, что уже открыт для неё) и просит
    /// интерфейс показать окно: `UiRequest::OpenCredentialEditor`.
    pub fn open_credential_editor(&mut self, session: &CredentialSession) {
        if !self.note_credential_activity() {
            return;
        }
        let result = self.try_open_editor(session);
        match result {
            Ok(()) => self.ui_requests.push(UiRequest::OpenCredentialEditor),
            Err(error) => self.error = Some(ModelError::Credential(error)),
        }
    }

    fn try_open_editor(&mut self, session: &CredentialSession) -> Result<(), CredentialError> {
        if let Some(editor) = &self.credentials.editor {
            return if editor.session == *session {
                Ok(())
            } else {
                Err(CredentialError::EditorInUse)
            };
        }
        let records = self.credential_records(session)?;
        self.credentials.editor = Some(CredentialEditor::new(session.clone(), records));
        Ok(())
    }

    /// Закрывает редактор вместе с несохранёнными правками.
    pub fn close_credential_editor(&mut self) {
        self.credentials.editor = None;
    }

    /// Закрывает редактор и просит интерфейс закрыть его окно.
    fn dismiss_credential_editor(&mut self) {
        self.close_credential_editor();
        self.ui_requests.push(UiRequest::CloseCredentialEditor);
    }

    pub fn select_credential(&mut self, id: Option<Uuid>) {
        if let Some(editor) = self.credentials.editor.as_mut() {
            editor.select(id);
        }
    }

    pub fn start_adding_credential(&mut self) {
        if let Some(editor) = self.credentials.editor.as_mut() {
            editor.start_adding();
        }
    }

    /// Правка выбранной записи (чужой `id` игнорируется).
    pub fn update_credential(&mut self, updated: Credential) {
        if let Some(editor) = self.credentials.editor.as_mut() {
            editor.update_selection(updated);
        }
    }

    pub fn set_credential_revealed(&mut self, field: CredentialField, shown: bool) {
        if let Some(editor) = self.credentials.editor.as_mut() {
            match field {
                CredentialField::Login => editor.shows_login = shown,
                CredentialField::Password => editor.shows_password = shown,
            }
        }
    }

    /// Сохраняет выбранную запись, остальные правки не трогает. Редактор остаётся открытым.
    pub fn save_credential_selection(&mut self) -> Result<(), CredentialError> {
        if !self.credentials_available() {
            return Err(CredentialError::Unavailable);
        }
        if !self.note_credential_activity() {
            return Err(CredentialError::Locked);
        }
        let (Some(editor), Some(store)) = (self.credentials.editor.as_mut(), self.credentials.store.as_mut()) else {
            return Err(CredentialError::Locked);
        };
        let Some(records) = editor.records_with_selection() else {
            return Ok(());
        };
        let saved = store.replace(&records, &editor.session)?;
        editor.did_save_selection(saved);
        self.sync_sessions();
        Ok(())
    }

    /// Удаляет запись: сохранённую из файла, новую из черновика.
    pub fn remove_credential(&mut self, id: Uuid) -> Result<(), CredentialError> {
        if !self.credentials_available() {
            return Err(CredentialError::Unavailable);
        }
        if !self.note_credential_activity() {
            return Err(CredentialError::Locked);
        }
        let (Some(editor), Some(store)) = (self.credentials.editor.as_mut(), self.credentials.store.as_mut()) else {
            return Err(CredentialError::Locked);
        };
        let mut records = editor.saved.clone();
        if let Some(index) = records.iter().position(|r| r.id == id) {
            records.remove(index);
            records = store.replace(&records, &editor.session)?;
        }
        editor.did_remove(id, records);
        self.sync_sessions();
        Ok(())
    }

    // MARK: Очистка и удаление

    /// Удаляет учётные данные заголовка. `expected_*` — то, что видел пользователь в диалоге.
    pub fn delete_credentials(&mut self, chat_id: Uuid, expected_session: &CredentialSession, expected_count: usize) {
        let same = self
            .row(chat_id)
            .is_some_and(|r| CredentialSession::of_chat(&r.chat) == *expected_session);
        if !self.can_manage_chat_data() || !same || self.credentials.count(expected_session) != expected_count {
            self.error = Some(ModelError::SessionOrCredentialsChanged);
            return;
        }
        self.remove_session_credentials(expected_session, false);
        self.sync_sessions();
    }

    /// Удаляет записи сессии и закрывает их редактор. `false` — не удалось (ошибка в полосе).
    pub(crate) fn remove_session_credentials(&mut self, session: &CredentialSession, history_deleted: bool) -> bool {
        if self.credentials.count(session) > 0
            && let Some(store) = self.credentials.store.as_mut()
            && let Err(error) = store.remove(session)
        {
            let error = CredentialError::from(error);
            self.error = Some(if history_deleted {
                ModelError::HistoryDeletedCredentialsKept(error)
            } else {
                ModelError::Credential(error)
            });
            return false;
        }
        if self.credentials.editor.as_ref().is_some_and(|e| e.session == *session) {
            self.dismiss_credential_editor();
        }
        true
    }

    // MARK: Набор

    /// Набирает запись в окно сессии чата вместо текста.
    pub fn send_credential(&mut self, id: Uuid, chat_id: Uuid, session: &CredentialSession) {
        self.try_send_credential(id, chat_id, session);
        self.track_credential_typing();
    }

    fn try_send_credential(&mut self, id: Uuid, chat_id: Uuid, session: &CredentialSession) {
        if self.pending.is_some() || self.is_typing() || !self.credentials_available() {
            return;
        }
        let Some(row) = self.row(chat_id) else { return };
        if CredentialSession::of_chat(&row.chat) != *session {
            return;
        }
        let Some(window) = row.session.clone() else { return };
        let chat_settings = row.chat.settings;
        if let Some(reason) = self.send_block_reason(chat_id) {
            self.error = Some(ModelError::NotSent(reason));
            return;
        }
        if !self.note_credential_activity() {
            return;
        }
        let record = match self.credential_records(session) {
            Ok(records) => records.into_iter().find(|r| r.id == id),
            Err(error) => {
                self.error = Some(ModelError::Credential(error));
                return;
            }
        };
        let Some(record) = record else { return };
        let target = Target::Raise(window);
        let delivery = Delivery {
            text: String::new(),
            settings: chat_settings,
            client: self.client_for(&session.client_id),
            target: target.clone(),
            confirmed_target: target.clone(),
            switch_keyboard_mode: self.settings.switch_keyboard_mode,
            wait_for_modifier_release: false,
            history: None,
            draft_chat_id: None,
            credential: Some(CredentialInput {
                chat_id,
                session: session.clone(),
                steps: record.typing_steps(),
                history_name: record.records_history.then(|| record.name.clone()),
            }),
        };
        self.perform(delivery, target);
    }

    /// Итог набора записи: отметка в истории при успехе, ошибка при остановке.
    pub(crate) fn finish_credential_input(&mut self, input: &CredentialInput, outcome: &TypingOutcome) {
        match outcome {
            TypingOutcome::Finished => {
                if let Some(name) = &input.history_name {
                    let date = self.clock.now();
                    let text = self.localizer.credential_entered(name);
                    let message =
                        Message::new(date, Some(text), 0, MessageSource::Credential, DeliveryResult::Finished);
                    self.chats
                        .append(message, input.chat_id, self.settings.history_limit, date);
                    self.refresh_rows();
                }
            }
            TypingOutcome::Stopped { reason, .. } => {
                self.error = Some(ModelError::CredentialInputStopped(*reason));
            }
            TypingOutcome::Failed(_) => {}
        }
    }
}
