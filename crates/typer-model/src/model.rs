//! Состояние приложения: чаты, выбор, настройки, разрешения. Отправка — в
//! `send`, запуск подключений — в `session`, история — в `history`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use typer_core::{
    ChatRow, ChatSettings, ConnectionMethod, CredentialSession, Date, GlobalSettings, RdpClient, WINDOWS_APP_CLIENT_ID,
};
use typer_platform::{
    AppInfo, Backend, Capabilities, HotKeyAction, HotKeyError, LoginItemError, PermissionState, StatusLabels,
    TypingHandle, TypingProgress,
};
use typer_store::{ChatStore, MigrationOutcome, MigrationReport, SettingsStore, migrate, paths};
use uuid::Uuid;

use crate::clock::{Clock, SystemClock};
use crate::credentials::Credentials;
use crate::delivery::{Delivery, LongTextConfirmation};
use crate::error::{BlockReason, ModelError, StartupIssue, StorageIssue};
use crate::event::{EventSink, ModelEvent, OpId, UiRequest};
use crate::localizer::{Localizer, RussianReasons};
use crate::settings_edit::{SettingsProblem, has_invalid_clients, settings_problems};
use crate::ui_store::UiStore;
use crate::views::{
    Banners, ChatHeader, ChatMenu, SidebarEmpty, SidebarFilter, SidebarRow, SidebarView, TypingBanner, UiPrefs,
    WindowStatus,
};

/// Как часто приложение зовёт `AppModel::tick`.
pub const TICK_INTERVAL: Duration = Duration::from_secs(5);

/// Сколько ждать окно после запуска подключения.
pub const CONNECT_TIMEOUT: chrono::TimeDelta = chrono::TimeDelta::seconds(60);

/// Параметры запуска, которые задаёт приложение.
#[derive(Clone)]
pub struct StartOptions {
    /// Надписи меню значка в трее.
    pub status_labels: StatusLabels,
    /// Тексты причин для истории (`DeliveryResult`).
    pub localizer: Arc<dyn Localizer>,
    pub clock: Arc<dyn Clock>,
    /// Прежние значения фильтра и боковой колонки.
    pub ui_prefs: UiPrefs,
    /// Файл учётных данных. `None` или бэкенд без хранилища ключа и подтверждения
    /// доступа — учётные данные выключены. `AppModel::start` задаёт его сам.
    pub credentials_file: Option<PathBuf>,
}

impl Default for StartOptions {
    fn default() -> Self {
        Self {
            status_labels: StatusLabels::default(),
            localizer: Arc::new(RussianReasons),
            clock: Arc::new(SystemClock),
            ui_prefs: UiPrefs::default(),
            credentials_file: None,
        }
    }
}

/// Идёт отправка. Подъём окна и набор — одна блокировка, как `isTyping` в Swift.
pub(crate) enum Phase {
    Idle,
    /// Окно выходит вперёд.
    Focusing {
        op: OpId,
        delivery: Delivery,
        session: typer_core::SessionWindow,
    },
    Typing {
        op: OpId,
        delivery: Delivery,
        handle: Option<TypingHandle>,
    },
}

/// Переход к окну или запуск подключения: одновременно одна такая операция.
pub(crate) enum Showing {
    Raise {
        op: OpId,
        session: typer_core::SessionWindow,
    },
    Launch {
        op: OpId,
        chat_id: Uuid,
        title: String,
    },
}

/// Запуск, для которого окно клиента ещё не обнаружено.
pub(crate) struct Connect {
    pub attempt: OpId,
    pub title: String,
    /// До какого времени ждать окно; `None` — запуск ещё идёт.
    pub deadline: Option<Date>,
}

pub(crate) struct Pending {
    pub confirmation: LongTextConfirmation,
    pub delivery: Delivery,
}

pub struct AppModel {
    pub(crate) backend: Backend,
    pub(crate) sink: EventSink,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) localizer: Arc<dyn Localizer>,
    pub(crate) chats: ChatStore,
    pub(crate) settings_store: SettingsStore,
    pub(crate) settings: GlobalSettings,
    pub(crate) credentials: Credentials,

    pub(crate) rows: Vec<ChatRow>,
    selected: Option<Uuid>,
    has_cleared_selection: bool,
    pub(crate) drafts: HashMap<Uuid, String>,
    pub(crate) secret_locks: HashSet<Uuid>,
    /// Показанное сейчас закреплённое сообщение по чатам.
    pub(crate) pinned_cursor: HashMap<Uuid, Uuid>,

    pub(crate) phase: Phase,
    pub(crate) showing: Option<Showing>,
    pub(crate) connecting: HashMap<Uuid, Connect>,
    pub(crate) cancelled_while_focusing: bool,
    pub(crate) progress: Option<TypingProgress>,
    pub(crate) error: Option<ModelError>,
    pub(crate) pending: Option<Pending>,
    pub(crate) permissions: PermissionState,
    pub(crate) hot_key_errors: Vec<(HotKeyAction, HotKeyError)>,
    pub(crate) login_item_error: Option<LoginItemError>,
    pub(crate) recording_hot_key: bool,
    pub(crate) ui_requests: Vec<UiRequest>,
    ui_prefs: UiPrefs,
    ui_store: Option<UiStore>,
    startup_issues: Vec<StartupIssue>,
    migration_report: Option<MigrationReport>,
    op_counter: u64,
    confirmation_counter: u64,
}

impl AppModel {
    /// Запуск: перенос данных 0.1.0, открытие хранилищ и подключение служб.
    ///
    /// Не удалась миграция — хранилища открываются в памяти (файлы остаются как
    /// были), причина — в `startup_issues`. Не паникует.
    pub fn start(directory: &Path, backend: Backend, sink: EventSink, options: StartOptions) -> Self {
        let mut issues = Vec::new();
        let mut report = None;
        let (chats, settings) = match migrate(directory) {
            Ok(outcome) => {
                if let MigrationOutcome::Migrated(r) = outcome {
                    report = Some(r);
                }
                (
                    ChatStore::open(Some(paths::chats_file(directory))),
                    SettingsStore::open(Some(paths::settings_file(directory))),
                )
            }
            Err(error) => {
                issues.push(StartupIssue::MigrationFailed {
                    backup_dir: error.backup_dir.clone(),
                    message: error.to_string(),
                });
                (ChatStore::open(None), SettingsStore::open(None))
            }
        };
        let mut options = options;
        let (ui_store, ui_prefs) = UiStore::open(directory);
        options.ui_prefs = ui_prefs;
        options.credentials_file = Some(paths::credentials_file(directory));
        let mut model = Self::with_stores(chats, settings, backend, sink, options);
        model.ui_store = Some(ui_store);
        model.startup_issues = issues;
        model.migration_report = report;
        model
    }

    /// Запуск с готовыми хранилищами (тесты, свои пути).
    pub fn with_stores(
        chats: ChatStore,
        settings_store: SettingsStore,
        backend: Backend,
        sink: EventSink,
        options: StartOptions,
    ) -> Self {
        let settings = settings_store.settings().clone();
        let permissions = backend.permissions.state();
        let capabilities = backend.capabilities;
        let credentials = match options.credentials_file {
            Some(path) if capabilities.secret_key_store && capabilities.user_auth => {
                Credentials::open(path, backend.secret_keys.clone())
            }
            _ => Credentials::disabled(),
        };
        let mut model = Self {
            backend,
            sink,
            clock: options.clock,
            localizer: options.localizer,
            chats,
            settings_store,
            settings,
            credentials,
            rows: Vec::new(),
            selected: None,
            has_cleared_selection: false,
            drafts: HashMap::new(),
            secret_locks: HashSet::new(),
            pinned_cursor: HashMap::new(),
            phase: Phase::Idle,
            showing: None,
            connecting: HashMap::new(),
            cancelled_while_focusing: false,
            progress: None,
            error: None,
            pending: None,
            permissions,
            hot_key_errors: Vec::new(),
            login_item_error: None,
            recording_hot_key: false,
            ui_requests: Vec::new(),
            ui_prefs: options.ui_prefs,
            ui_store: None,
            startup_issues: Vec::new(),
            migration_report: None,
            op_counter: 0,
            confirmation_counter: 0,
        };
        model.rows = model.chats.rows();
        model.connect_services(options.status_labels);
        model
    }

    fn connect_services(&mut self, labels: StatusLabels) {
        let sink = self.sink.clone();
        self.backend
            .windows
            .set_on_change(Arc::new(move || sink(ModelEvent::SessionsChanged)));
        self.backend.windows.configure(self.settings.clients.clone());

        let status = self.backend.status.clone();
        status.set_labels(labels);
        let sink = self.sink.clone();
        status.set_on_open_window(Arc::new(move || sink(ModelEvent::StatusOpenWindow)));
        let sink = self.sink.clone();
        status.set_on_open_settings(Arc::new(move || sink(ModelEvent::StatusOpenSettings)));
        let sink = self.sink.clone();
        status.set_on_stop(Arc::new(move || sink(ModelEvent::StatusStop)));
        status.show_idle();

        let sink = self.sink.clone();
        self.backend
            .permissions
            .set_on_change(Arc::new(move || sink(ModelEvent::PermissionsChanged)));
        self.permissions = self.backend.permissions.state();

        self.register_hot_keys();
        self.apply_login_item();
        self.sync_sessions();
    }

    // MARK: События и время

    /// Применяет событие бэкенда. Вызывать только на потоке интерфейса.
    pub fn handle(&mut self, event: ModelEvent) {
        match event {
            ModelEvent::SessionsChanged => self.sync_sessions(),
            ModelEvent::PermissionsChanged => self.permissions = self.backend.permissions.state(),
            ModelEvent::HotKey(action) => self.handle_hot_key(action),
            ModelEvent::StatusOpenWindow => self.ui_requests.push(UiRequest::OpenMainWindow),
            ModelEvent::StatusOpenSettings => self.ui_requests.push(UiRequest::OpenSettings),
            ModelEvent::StatusStop => self.stop(),
            ModelEvent::TypingProgress { op, progress } => self.typing_progress(op, progress),
            ModelEvent::TypingFinished { op, outcome } => self.finish_typing(op, outcome),
            ModelEvent::WindowRaised { op, result } => self.window_raised(op, result),
            ModelEvent::LaunchFinished { op, result } => self.launch_finished(op, result),
            ModelEvent::CredentialAuthFinished { op, result } => self.credential_auth_finished(op, result),
        }
        self.track_credential_typing();
    }

    /// Периодическая работа: разрешения, срок ожидания окна, сведение чатов с
    /// окнами (удаление старых неактивных чатов, `lastSeenAt`). Приложение
    /// зовёт раз в [`TICK_INTERVAL`].
    pub fn tick(&mut self) {
        self.permissions = self.backend.permissions.state();
        self.lock_credentials_if_idle();
        let now = self.clock.now();
        let expired: Vec<Uuid> = self
            .connecting
            .iter()
            .filter(|(_, c)| c.deadline.is_some_and(|d| now >= d))
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            if let Some(connect) = self.connecting.remove(&id) {
                self.error = Some(ModelError::WindowNotAppeared { title: connect.title });
            }
        }
        self.sync_sessions();
    }

    /// Запросы к приложению, накопленные с прошлого вызова.
    pub fn take_ui_requests(&mut self) -> Vec<UiRequest> {
        std::mem::take(&mut self.ui_requests)
    }

    pub(crate) fn next_op(&mut self) -> OpId {
        self.op_counter += 1;
        OpId(self.op_counter)
    }

    pub(crate) fn next_confirmation_id(&mut self) -> u64 {
        self.confirmation_counter += 1;
        self.confirmation_counter
    }

    // MARK: Чаты

    pub fn rows(&self) -> &[ChatRow] {
        &self.rows
    }

    pub fn row(&self, chat_id: Uuid) -> Option<&ChatRow> {
        self.rows.iter().find(|r| r.id() == chat_id)
    }

    pub fn selected_chat_id(&self) -> Option<Uuid> {
        self.selected
    }

    pub fn selected_row(&self) -> Option<&ChatRow> {
        self.selected.and_then(|id| self.row(id))
    }

    pub fn select(&mut self, chat_id: Option<Uuid>) {
        self.selected = chat_id;
        if chat_id.is_some() {
            self.has_cleared_selection = false;
        }
    }

    /// Сброс выбора: после обновления списка чат сам не выбирается.
    pub fn clear_chat_selection(&mut self) {
        self.has_cleared_selection = true;
        self.selected = None;
    }

    pub fn client_name(&self, client_id: &str) -> String {
        self.settings
            .clients
            .iter()
            .find(|c| c.client_id == client_id)
            .map_or_else(|| client_id.to_owned(), |c| c.name.clone())
    }

    pub(crate) fn client_for(&self, client_id: &str) -> RdpClient {
        self.settings
            .clients
            .iter()
            .find(|c| c.client_id == client_id)
            .cloned()
            .unwrap_or_else(|| RdpClient {
                client_id: client_id.to_owned(),
                name: client_id.to_owned(),
                service_window_titles: Vec::new(),
                has_keyboard_modes: false,
            })
    }

    pub fn set_pinned(&mut self, pinned: bool, chat_id: Uuid) {
        self.chats.set_pinned(pinned, chat_id);
        self.refresh_rows();
    }

    /// Очистка, удаление и смена учётных данных не идут во время набора и подтверждения.
    pub fn can_manage_chat_data(&self) -> bool {
        !self.is_typing() && self.pending.is_none()
    }

    pub fn clear_history(&mut self, chat_id: Uuid, expected_session: &CredentialSession) {
        let same = self
            .row(chat_id)
            .is_some_and(|r| CredentialSession::of_chat(&r.chat) == *expected_session);
        if !self.can_manage_chat_data() || !same {
            self.error = Some(ModelError::SessionChanged);
            return;
        }
        self.chats.clear_history(chat_id);
        self.refresh_rows();
    }

    /// Удаляет чат с историей. Окно открыто — чат тут же появится пустым.
    /// `expected_*` — то, что видел пользователь в диалоге; расхождение — ошибка.
    pub fn delete_chat(
        &mut self,
        chat_id: Uuid,
        expected_session: Option<&CredentialSession>,
        expected_credential_count: Option<usize>,
    ) {
        if !self.can_manage_chat_data() {
            return;
        }
        let Some(row) = self.row(chat_id) else { return };
        let session = CredentialSession::of_chat(&row.chat);
        let count = self.credentials.count(&session);
        if expected_session.is_some_and(|s| *s != session) || expected_credential_count.is_some_and(|c| c != count) {
            self.error = Some(ModelError::SessionOrCredentialsChanged);
            return;
        }
        if !self.chats.delete_chat(chat_id) {
            self.refresh_rows();
            return;
        }
        if !self.remove_session_credentials(&session, true) {
            self.sync_sessions();
            return;
        }
        self.drafts.remove(&chat_id);
        self.secret_locks.remove(&chat_id);
        self.sync_sessions();
    }

    pub fn update_chat_settings(&mut self, settings: ChatSettings, chat_id: Uuid) {
        self.chats.update_settings(settings, chat_id);
        self.refresh_rows();
    }

    /// Кнопка отступов в поле ввода.
    pub fn toggle_indent(&mut self, chat_id: Uuid) {
        let Some(mut settings) = self.row(chat_id).map(|r| r.chat.settings) else {
            return;
        };
        settings.strip_indent = !settings.strip_indent;
        self.update_chat_settings(settings, chat_id);
    }

    /// Привязка файла `.rdp`; `None` — убрать. Не `.rdp` — ошибка.
    pub fn update_connection_file(&mut self, path: Option<&Path>, chat_id: Uuid) {
        if let Some(path) = path
            && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rdp"))
        {
            self.error = Some(ModelError::NotRdpFile);
            return;
        }
        let text = path.map(|p| p.to_string_lossy().into_owned());
        if self.chats.update_connection_file(text, chat_id) {
            self.connecting.remove(&chat_id);
        }
        self.refresh_rows();
    }

    pub fn update_connection_method(&mut self, method: ConnectionMethod, device_name: Option<&str>, chat_id: Uuid) {
        let Some(row) = self.row(chat_id) else { return };
        if method == ConnectionMethod::SavedDevice && row.chat.client_id != WINDOWS_APP_CLIENT_ID {
            return;
        }
        let name = device_name.filter(|n| !n.trim().is_empty()).map(str::to_owned);
        if self.chats.update_connection_method(method, name, chat_id) {
            self.connecting.remove(&chat_id);
        }
        self.refresh_rows();
    }

    pub(crate) fn sync_sessions(&mut self) {
        let sessions = self.backend.windows.sessions();
        let preferring: HashSet<Uuid> = self.connecting.keys().copied().collect();
        let now = self.clock.now();
        self.chats.sync(
            &sessions,
            &self.settings,
            now,
            &self.credentials.retained_sessions(),
            &preferring,
        );
        self.refresh_rows();
    }

    pub(crate) fn refresh_rows(&mut self) {
        self.rows = self.chats.rows();
        let ids: HashSet<Uuid> = self.rows.iter().map(ChatRow::id).collect();
        let rows = &self.rows;
        self.connecting
            .retain(|id, _| rows.iter().any(|r| r.id() == *id && !r.is_active()));
        self.drafts.retain(|id, _| ids.contains(id));
        self.secret_locks.retain(|id| ids.contains(id));
        self.pinned_cursor.retain(|id, _| ids.contains(id));
        if !self.selected.is_some_and(|s| ids.contains(&s)) && !self.has_cleared_selection {
            self.selected = self.rows.first().map(ChatRow::id);
        }
        self.reconcile_selection();
    }

    /// Выбранный чат скрыт фильтром — выбирается первый видимый.
    fn reconcile_selection(&mut self) {
        let filter = self.ui_prefs.filter;
        if let Some(selected) = self.selected
            && !self.rows.iter().any(|r| r.id() == selected && filter.includes(r))
        {
            self.selected = self.rows.iter().find(|r| filter.includes(r)).map(ChatRow::id);
        }
    }

    // MARK: Внешний вид

    pub fn ui_prefs(&self) -> UiPrefs {
        self.ui_prefs
    }

    pub fn set_filter(&mut self, filter: SidebarFilter) {
        self.ui_prefs.filter = filter;
        self.save_ui_prefs();
        if self.selected.is_none() {
            let first = self.rows.iter().find(|r| filter.includes(r)).map(ChatRow::id);
            self.select(first);
        }
        self.reconcile_selection();
    }

    pub fn set_sidebar_collapsed(&mut self, collapsed: bool) {
        self.ui_prefs.sidebar_collapsed = collapsed;
        self.save_ui_prefs();
    }

    pub fn set_sidebar_width(&mut self, width: f64) {
        let range = UiPrefs::SIDEBAR_WIDTH_RANGE;
        self.ui_prefs.sidebar_width = width.clamp(*range.start(), *range.end());
        self.save_ui_prefs();
    }

    fn save_ui_prefs(&mut self) {
        let prefs = self.ui_prefs;
        if let Some(store) = &mut self.ui_store {
            store.save(&prefs);
        }
    }

    pub(crate) fn window_status(&self, row: &ChatRow) -> WindowStatus {
        if self.is_connecting(row.id()) {
            WindowStatus::Connecting
        } else if !row.is_active() {
            WindowStatus::Closed
        } else if row.needs_visit() {
            WindowStatus::NeedsVisit
        } else {
            WindowStatus::Open
        }
    }

    pub fn sidebar(&self) -> SidebarView {
        let prefs = self.ui_prefs;
        let rows: Vec<SidebarRow> = self
            .rows
            .iter()
            .filter(|r| prefs.filter.includes(r))
            .map(|row| SidebarRow {
                chat_id: row.id(),
                title: row.chat.title.clone(),
                client_name: self.client_name(&row.chat.client_id),
                pinned: row.chat.pinned,
                active: row.is_active(),
                status: self.window_status(row),
                selected: self.selected == Some(row.id()),
            })
            .collect();
        let empty = if !rows.is_empty() {
            None
        } else if prefs.filter == SidebarFilter::Closed {
            Some(SidebarEmpty::NoClosed)
        } else {
            Some(SidebarEmpty::NoOpen {
                client_names: self.settings.clients.iter().map(|c| c.name.clone()).collect(),
            })
        };
        SidebarView {
            filter: prefs.filter,
            collapsed: prefs.sidebar_collapsed,
            width: if prefs.sidebar_collapsed {
                UiPrefs::SIDEBAR_COLLAPSED_WIDTH
            } else {
                prefs.sidebar_width
            },
            rows,
            empty,
        }
    }

    pub fn chat_menu(&self, chat_id: Uuid) -> Option<ChatMenu> {
        let row = self.row(chat_id)?;
        let count = self.credential_count(&CredentialSession::of_chat(&row.chat));
        let manage = self.can_manage_chat_data();
        Some(ChatMenu {
            active: row.is_active(),
            pinned: row.chat.pinned,
            can_open_session: self.can_open_session(chat_id),
            can_clear_history: !row.chat.messages.is_empty() && manage,
            can_delete_credentials: count > 0 && manage,
            can_delete_chat: manage,
            credential_count: count,
        })
    }

    pub fn header(&self, chat_id: Uuid) -> Option<ChatHeader> {
        let row = self.row(chat_id)?;
        Some(ChatHeader {
            chat_id,
            title: row.chat.title.clone(),
            pinned: row.chat.pinned,
            client_name: self.client_name(&row.chat.client_id),
            status: self.window_status(row),
            active: row.is_active(),
            can_open_session: self.can_open_session(chat_id),
        })
    }

    pub fn banners(&self) -> Banners {
        Banners {
            missing_permissions: (!self.permissions.all_granted()).then_some(self.permissions),
            startup: self.startup_issues.clone(),
            chat_storage_issue: self.chats.storage_issue(),
            settings_storage_issue: self.settings_store.storage_issue(),
            error: self.error.clone(),
            typing: match &self.phase {
                Phase::Idle => None,
                Phase::Focusing { .. } => Some(TypingBanner::Focusing),
                Phase::Typing { .. } => Some(self.progress.map_or(TypingBanner::Focusing, TypingBanner::Progress)),
            },
        }
    }

    pub fn dismiss_error(&mut self) {
        self.error = None;
    }

    pub fn error(&self) -> Option<&ModelError> {
        self.error.as_ref()
    }

    pub fn startup_issues(&self) -> &[StartupIssue] {
        &self.startup_issues
    }

    /// Отчёт о переносе данных 0.1.0, если он был в этом запуске.
    pub fn migration_report(&self) -> Option<&MigrationReport> {
        self.migration_report.as_ref()
    }

    /// Запущенные приложения, которых ещё нет в списке клиентов
    /// («Добавить из запущенных приложений» в настройках).
    pub fn running_applications(&self) -> Vec<AppInfo> {
        self.backend
            .windows
            .running_applications()
            .into_iter()
            .filter(|app| !self.settings.clients.iter().any(|c| c.client_id == app.client_id))
            .collect()
    }

    pub fn capabilities(&self) -> Capabilities {
        self.backend.capabilities
    }

    // MARK: Учётные данные

    pub fn credential_count(&self, session: &CredentialSession) -> usize {
        self.credentials.count(session)
    }

    // MARK: Настройки

    /// Проблема файла настроек (Swift `settingsStorageIssue`).
    pub fn settings_storage_issue(&self) -> Option<StorageIssue> {
        self.settings_store
            .storage_issue()
            .map(|text| StorageIssue::parse(&text))
    }

    pub fn settings(&self) -> &GlobalSettings {
        &self.settings
    }

    /// Сохраняет и применяет настройки. Не записались — работающая настройка не меняется.
    pub fn save_settings(&mut self, new: GlobalSettings) {
        let previous = self.settings.clone();
        if !self.settings_store.update(new) {
            return;
        }
        self.settings = self.settings_store.settings().clone();
        if previous.credential_authentication != self.settings.credential_authentication {
            self.lock_credentials_if_idle();
        }
        if previous.hot_keys != self.settings.hot_keys {
            self.register_hot_keys();
        }
        let clients_changed = previous.clients != self.settings.clients;
        if clients_changed {
            self.backend.windows.configure(self.settings.clients.clone());
        }
        if previous.launch_at_login != self.settings.launch_at_login {
            self.apply_login_item();
        }
        if clients_changed || previous.inactive_chat_days != self.settings.inactive_chat_days {
            self.sync_sessions();
        }
    }

    /// Применение черновика экрана настроек: без клиентов, пока их поля
    /// правятся, и без совпавших сочетаний.
    pub fn apply_settings_edit(&mut self, draft: GlobalSettings, includes_clients: bool) {
        let mut changes = draft;
        if !includes_clients || has_invalid_clients(&changes.clients) {
            changes.clients.clone_from(&self.settings.clients);
        }
        if settings_problems(&changes).contains(&SettingsProblem::HotKeysCollide) {
            changes.hot_keys = self.settings.hot_keys.clone();
        }
        if changes != self.settings {
            self.save_settings(changes);
        }
    }

    pub fn login_item_error(&self) -> Option<&LoginItemError> {
        self.login_item_error.as_ref()
    }

    fn apply_login_item(&mut self) {
        self.login_item_error = None;
        let wanted = self.settings.launch_at_login;
        if self.backend.login_item.is_enabled() == wanted {
            return;
        }
        if let Err(error) = self.backend.login_item.set_enabled(wanted) {
            self.login_item_error = Some(error);
        }
    }

    // MARK: Сочетания

    pub fn hot_key_errors(&self) -> &[(HotKeyAction, HotKeyError)] {
        &self.hot_key_errors
    }

    /// Идёт запись нового сочетания — глобальные сочетания не срабатывают.
    pub fn set_recording_hot_key(&mut self, recording: bool) {
        self.recording_hot_key = recording;
    }

    pub fn is_recording_hot_key(&self) -> bool {
        self.recording_hot_key
    }

    fn register_hot_keys(&mut self) {
        let sink = self.sink.clone();
        self.hot_key_errors = self.backend.hotkeys.register(
            &self.settings.hot_keys,
            Arc::new(move |action| sink(ModelEvent::HotKey(action))),
        );
    }

    // MARK: Разрешения

    pub fn permissions(&self) -> PermissionState {
        self.permissions
    }

    pub fn request_permissions(&mut self) {
        self.backend.permissions.request();
        self.permissions = self.backend.permissions.state();
    }

    pub fn open_permission_settings(&self) {
        self.backend.permissions.open_system_settings();
    }

    pub fn open_settings(&mut self) {
        self.ui_requests.push(UiRequest::OpenSettings);
    }

    /// Причина, по которой в чат сейчас нельзя отправить; `None` — можно.
    pub fn send_block_reason(&self, chat_id: Uuid) -> Option<BlockReason> {
        let Some(row) = self.row(chat_id) else {
            return Some(BlockReason::ChatRemoved);
        };
        if self.is_typing() {
            Some(BlockReason::Typing)
        } else if self.showing.is_some() {
            Some(BlockReason::ShowingSessionWindow)
        } else if self.pending.is_some() {
            Some(BlockReason::PendingConfirmation)
        } else if !self.permissions.accessibility {
            Some(BlockReason::NoAccessibility)
        } else if !row.is_active() {
            Some(BlockReason::SessionClosed)
        } else {
            None
        }
    }

    pub fn can_send(&self, chat_id: Uuid) -> bool {
        self.send_block_reason(chat_id).is_none()
    }
}
