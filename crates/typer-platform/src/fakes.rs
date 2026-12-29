//! Службы в памяти для тестов (аналог `Stubs.swift`). Включаются
//! возможностью `fakes`. Долгие операции не завершаются сами: тест забирает
//! `Callback` и вызывает его (`finish_*`), как `StubTyping.finish`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::backend::{Backend, Capabilities};
use crate::error::{
    AuthError, HotKeyError, KeyboardModeError, LaunchError, LoginItemError, SecretKeyError, WindowLookupError,
};
use crate::services::{
    AppInfo, AuthOutcome, Callback, Clipboard, ConnectionLauncher, HotKeys, KeyboardMode, KeyboardModeKind, LoginItem,
    Notify, PermissionState, Permissions, SecretKeyStore, StatusIndicator, StatusLabels, SystemEvents, UserAuth,
    WindowService,
};
use crate::typing::{TypingHandle, TypingOutcome, TypingProgress, TypingRequest, Typist};
use typer_core::{HotKeyAction, HotKeyBindings, RdpClient, SessionWindow, WindowRef};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Бэкенд из фейков и сами фейки для проверок.
pub struct Fakes {
    pub backend: Backend,
    pub windows: Arc<FakeWindows>,
    pub typist: Arc<FakeTypist>,
    pub keyboard_mode: Arc<FakeKeyboardMode>,
    pub hotkeys: Arc<FakeHotKeys>,
    pub clipboard: Arc<FakeClipboard>,
    pub launcher: Arc<FakeLauncher>,
    pub secret_keys: Arc<FakeSecretKeys>,
    pub user_auth: Arc<FakeUserAuth>,
    pub permissions: Arc<FakePermissions>,
    pub login_item: Arc<FakeLoginItem>,
    pub status: Arc<FakeStatus>,
    pub system_events: Arc<FakeSystemEvents>,
}

impl Fakes {
    pub fn new() -> Self {
        let windows = Arc::new(FakeWindows::default());
        let typist = Arc::new(FakeTypist::default());
        let keyboard_mode = Arc::new(FakeKeyboardMode::default());
        let hotkeys = Arc::new(FakeHotKeys::default());
        let clipboard = Arc::new(FakeClipboard::default());
        let launcher = Arc::new(FakeLauncher::default());
        let secret_keys = Arc::new(FakeSecretKeys::default());
        let user_auth = Arc::new(FakeUserAuth::default());
        let permissions = Arc::new(FakePermissions::new());
        let login_item = Arc::new(FakeLoginItem::default());
        let status = Arc::new(FakeStatus::default());
        let system_events = Arc::new(FakeSystemEvents::default());
        let backend = Backend {
            capabilities: Capabilities {
                windows: true,
                typing: true,
                keyboard_mode: true,
                hotkeys: true,
                clipboard: true,
                launch_file: true,
                launch_saved_device: true,
                secret_key_store: true,
                user_auth: true,
                permissions: true,
                login_item: true,
                status_indicator: true,
            },
            windows: windows.clone(),
            typist: typist.clone(),
            keyboard_mode: keyboard_mode.clone(),
            hotkeys: hotkeys.clone(),
            clipboard: clipboard.clone(),
            launcher: launcher.clone(),
            secret_keys: secret_keys.clone(),
            user_auth: user_auth.clone(),
            permissions: permissions.clone(),
            login_item: login_item.clone(),
            status: status.clone(),
        };
        Self {
            backend,
            windows,
            typist,
            keyboard_mode,
            hotkeys,
            clipboard,
            launcher,
            secret_keys,
            user_auth,
            permissions,
            login_item,
            status,
            system_events,
        }
    }
}

impl Default for Fakes {
    fn default() -> Self {
        Self::new()
    }
}

type RaiseDone = Callback<Result<(), WindowLookupError>>;
type LookupDone = Callback<Result<WindowRef, WindowLookupError>>;

#[derive(Default)]
struct WindowsState {
    sessions: Vec<SessionWindow>,
    frontmost: Option<SessionWindow>,
    on_change: Option<Notify>,
    configured: Vec<Vec<RdpClient>>,
    raised: Vec<WindowRef>,
    title_requests: Vec<SessionWindow>,
    lookup_done: Option<LookupDone>,
    raise_fails: bool,
    processes: Vec<(WindowRef, u32)>,
    frontmost_app: Option<AppInfo>,
    running_apps: Vec<AppInfo>,
}

#[derive(Default)]
pub struct FakeWindows(Mutex<WindowsState>);

impl FakeWindows {
    /// Меняет список сессий и извещает, как настоящая служба.
    pub fn open(&self, sessions: Vec<SessionWindow>) {
        let notify = {
            let mut s = lock(&self.0);
            s.sessions = sessions;
            s.on_change.clone()
        };
        if let Some(notify) = notify {
            notify();
        }
    }
    pub fn set_frontmost(&self, session: Option<SessionWindow>) {
        lock(&self.0).frontmost = session;
    }
    /// Выйдет ли окно вперёд при `raise`.
    pub fn set_raise_fails(&self, fails: bool) {
        lock(&self.0).raise_fails = fails;
    }
    pub fn set_frontmost_application(&self, app: Option<AppInfo>) {
        lock(&self.0).frontmost_app = app;
    }
    pub fn set_running_applications(&self, apps: Vec<AppInfo>) {
        lock(&self.0).running_apps = apps;
    }
    /// Процесс, которому принадлежит окно (`process_of`).
    pub fn set_process(&self, window: WindowRef, pid: u32) {
        lock(&self.0).processes.push((window, pid));
    }
    pub fn configured(&self) -> Vec<Vec<RdpClient>> {
        lock(&self.0).configured.clone()
    }
    pub fn raised(&self) -> Vec<WindowRef> {
        lock(&self.0).raised.clone()
    }
    pub fn title_requests(&self) -> Vec<SessionWindow> {
        lock(&self.0).title_requests.clone()
    }
    /// Завершает отложенный поиск окна по заголовку.
    pub fn finish_title_lookup(&self, result: Result<WindowRef, WindowLookupError>) {
        let done = lock(&self.0).lookup_done.take();
        if let Some(done) = done {
            done(result);
        }
    }
}

impl WindowService for FakeWindows {
    fn configure(&self, clients: Vec<RdpClient>) {
        lock(&self.0).configured.push(clients);
    }
    fn sessions(&self) -> Vec<SessionWindow> {
        lock(&self.0).sessions.clone()
    }
    fn set_on_change(&self, on_change: Notify) {
        lock(&self.0).on_change = Some(on_change);
    }
    fn frontmost_session(&self) -> Option<SessionWindow> {
        lock(&self.0).frontmost.clone()
    }
    fn frontmost_application(&self) -> Option<AppInfo> {
        lock(&self.0).frontmost_app.clone()
    }
    fn running_applications(&self) -> Vec<AppInfo> {
        lock(&self.0).running_apps.clone()
    }
    fn process_of(&self, window: WindowRef) -> Option<u32> {
        lock(&self.0)
            .processes
            .iter()
            .find(|(w, _)| *w == window)
            .map(|(_, p)| *p)
    }
    fn raise(&self, window: WindowRef, done: RaiseDone) {
        let fails = {
            let mut s = lock(&self.0);
            s.raised.push(window);
            s.raise_fails
        };
        done(if fails {
            Err(WindowLookupError::FocusFailed)
        } else {
            Ok(())
        });
    }
    fn raise_window_titled(&self, title: &str, client_id: &str, done: LookupDone) {
        let mut s = lock(&self.0);
        s.title_requests.push(SessionWindow::new(client_id, title, None));
        s.lookup_done = Some(done);
    }
}

#[derive(Default)]
struct TypistState {
    typing: bool,
    requests: Vec<TypingRequest>,
    progress: Option<Arc<dyn Fn(TypingProgress) + Send + Sync>>,
    done: Option<Callback<TypingOutcome>>,
    stop_count: usize,
}

#[derive(Default)]
pub struct FakeTypist(Arc<Mutex<TypistState>>);

impl FakeTypist {
    pub fn requests(&self) -> Vec<TypingRequest> {
        lock(&self.0).requests.clone()
    }
    pub fn stop_count(&self) -> usize {
        lock(&self.0).stop_count
    }
    /// Сообщает прогресс текущего набора.
    pub fn report(&self, typed: usize, total: usize) {
        let progress = lock(&self.0).progress.clone();
        if let Some(progress) = progress {
            progress(TypingProgress { typed, total });
        }
    }
    /// Завершает текущий набор.
    pub fn finish(&self, result: TypingOutcome) {
        let done = {
            let mut s = lock(&self.0);
            s.typing = false;
            s.done.take()
        };
        if let Some(done) = done {
            done(result);
        }
    }
}

impl Typist for FakeTypist {
    fn is_typing(&self) -> bool {
        lock(&self.0).typing
    }
    fn start(
        &self,
        request: TypingRequest,
        progress: Arc<dyn Fn(TypingProgress) + Send + Sync>,
        done: Callback<TypingOutcome>,
    ) -> TypingHandle {
        {
            let mut s = lock(&self.0);
            s.requests.push(request);
            s.typing = true;
            s.progress = Some(progress);
            s.done = Some(done);
        }
        let state = self.0.clone();
        TypingHandle::new(move || lock(&state).stop_count += 1)
    }
    fn stop(&self) {
        lock(&self.0).stop_count += 1;
    }
}

#[derive(Default)]
pub struct FakeKeyboardMode(Mutex<(Option<KeyboardModeKind>, Vec<KeyboardModeKind>)>);

impl FakeKeyboardMode {
    pub fn set_current(&self, mode: Option<KeyboardModeKind>) {
        lock(&self.0).0 = mode;
    }
    pub fn switched(&self) -> Vec<KeyboardModeKind> {
        lock(&self.0).1.clone()
    }
}

impl KeyboardMode for FakeKeyboardMode {
    fn current(&self, _client: &RdpClient) -> Option<KeyboardModeKind> {
        lock(&self.0).0
    }
    fn set(&self, _client: &RdpClient, mode: KeyboardModeKind) -> Result<(), KeyboardModeError> {
        let mut s = lock(&self.0);
        s.0 = Some(mode);
        s.1.push(mode);
        Ok(())
    }
}

#[derive(Default)]
struct HotKeysState {
    errors: Vec<(HotKeyAction, HotKeyError)>,
    handler: Option<Arc<dyn Fn(HotKeyAction) + Send + Sync>>,
    registered: Vec<HotKeyBindings>,
}

#[derive(Default)]
pub struct FakeHotKeys(Mutex<HotKeysState>);

impl FakeHotKeys {
    pub fn set_errors(&self, errors: Vec<(HotKeyAction, HotKeyError)>) {
        lock(&self.0).errors = errors;
    }
    pub fn registered(&self) -> Vec<HotKeyBindings> {
        lock(&self.0).registered.clone()
    }
    /// Имитирует нажатие сочетания.
    pub fn press(&self, action: HotKeyAction) {
        let handler = lock(&self.0).handler.clone();
        if let Some(handler) = handler {
            handler(action);
        }
    }
}

impl HotKeys for FakeHotKeys {
    fn register(
        &self,
        bindings: &HotKeyBindings,
        handler: Arc<dyn Fn(HotKeyAction) + Send + Sync>,
    ) -> Vec<(HotKeyAction, HotKeyError)> {
        let mut s = lock(&self.0);
        s.registered.push(bindings.clone());
        s.handler = Some(handler);
        s.errors.clone()
    }
}

#[derive(Default)]
pub struct FakeClipboard(Mutex<Option<String>>);

impl FakeClipboard {
    pub fn set_text(&self, text: Option<&str>) {
        *lock(&self.0) = text.map(str::to_owned);
    }
}

impl Clipboard for FakeClipboard {
    fn read_string(&self) -> Option<String> {
        lock(&self.0).clone()
    }
}

type LaunchDone = Callback<Result<(), LaunchError>>;

#[derive(Default)]
struct LauncherState {
    files: Vec<(PathBuf, String)>,
    devices: Vec<String>,
    done: Option<LaunchDone>,
}

#[derive(Default)]
pub struct FakeLauncher(Mutex<LauncherState>);

impl FakeLauncher {
    pub fn files(&self) -> Vec<(PathBuf, String)> {
        lock(&self.0).files.clone()
    }
    pub fn devices(&self) -> Vec<String> {
        lock(&self.0).devices.clone()
    }
    pub fn finish(&self, result: Result<(), LaunchError>) {
        let done = lock(&self.0).done.take();
        if let Some(done) = done {
            done(result);
        }
    }
}

impl ConnectionLauncher for FakeLauncher {
    fn launch_file(&self, path: &Path, client_id: &str, done: LaunchDone) {
        let mut s = lock(&self.0);
        s.files.push((path.to_owned(), client_id.to_owned()));
        s.done = Some(done);
    }
    fn launch_saved_device(&self, name: &str, done: LaunchDone) {
        let mut s = lock(&self.0);
        s.devices.push(name.to_owned());
        s.done = Some(done);
    }
}

/// Ключ создаётся при первом `key(true)`; `fail_with` задаёт ошибку.
#[derive(Default)]
pub struct FakeSecretKeys {
    key: Mutex<Option<[u8; 32]>>,
    error: Mutex<Option<SecretKeyError>>,
}

impl FakeSecretKeys {
    pub fn set_key(&self, key: Option<[u8; 32]>) {
        *lock(&self.key) = key;
    }
    pub fn fail_with(&self, error: Option<SecretKeyError>) {
        *lock(&self.error) = error;
    }
}

impl SecretKeyStore for FakeSecretKeys {
    fn key(&self, create: bool) -> Result<[u8; 32], SecretKeyError> {
        if let Some(error) = lock(&self.error).clone() {
            return Err(error);
        }
        let mut key = lock(&self.key);
        match (*key, create) {
            (Some(k), _) => Ok(k),
            (None, true) => Ok(*key.insert([7; 32])),
            (None, false) => Err(SecretKeyError::NotFound),
        }
    }
}

type AuthDone = Callback<Result<AuthOutcome, AuthError>>;

#[derive(Default)]
struct AuthState {
    reasons: Vec<String>,
    done: Option<AuthDone>,
    cancel_count: usize,
}

/// Подтверждение завершает тест: `finish`.
#[derive(Default)]
pub struct FakeUserAuth(Mutex<AuthState>);

impl FakeUserAuth {
    pub fn reasons(&self) -> Vec<String> {
        lock(&self.0).reasons.clone()
    }
    pub fn cancel_count(&self) -> usize {
        lock(&self.0).cancel_count
    }
    pub fn finish(&self, result: Result<AuthOutcome, AuthError>) {
        let done = lock(&self.0).done.take();
        if let Some(done) = done {
            done(result);
        }
    }
}

impl UserAuth for FakeUserAuth {
    fn authenticate(&self, reason: &str, done: AuthDone) {
        let mut s = lock(&self.0);
        s.reasons.push(reason.to_owned());
        s.done = Some(done);
    }
    fn cancel(&self) {
        lock(&self.0).cancel_count += 1;
    }
}

pub struct FakePermissions {
    state: Mutex<PermissionState>,
    on_change: Mutex<Option<Notify>>,
}

impl FakePermissions {
    fn new() -> Self {
        Self {
            state: Mutex::new(PermissionState::ALL_GRANTED),
            on_change: Mutex::new(None),
        }
    }
    /// Меняет состояние и извещает.
    pub fn set_state(&self, state: PermissionState) {
        *lock(&self.state) = state;
        let notify = lock(&self.on_change).clone();
        if let Some(notify) = notify {
            notify();
        }
    }
}

impl Permissions for FakePermissions {
    fn state(&self) -> PermissionState {
        *lock(&self.state)
    }
    fn set_on_change(&self, on_change: Notify) {
        *lock(&self.on_change) = Some(on_change);
    }
    fn request(&self) {}
    fn open_system_settings(&self) {}
}

#[derive(Default)]
pub struct FakeLoginItem {
    enabled: Mutex<bool>,
    fails: Mutex<bool>,
}

impl FakeLoginItem {
    pub fn set_fails(&self, fails: bool) {
        *lock(&self.fails) = fails;
    }
}

impl LoginItem for FakeLoginItem {
    fn is_enabled(&self) -> bool {
        *lock(&self.enabled)
    }
    fn set_enabled(&self, enabled: bool) -> Result<(), LoginItemError> {
        if *lock(&self.fails) {
            return Err(LoginItemError::Failed("тест".into()));
        }
        *lock(&self.enabled) = enabled;
        Ok(())
    }
}

#[derive(Default)]
struct StatusState {
    labels: StatusLabels,
    on_open_window: Option<Notify>,
    on_open_settings: Option<Notify>,
    on_stop: Option<Notify>,
    progress: Vec<(usize, usize)>,
    idle_count: usize,
}

#[derive(Default)]
pub struct FakeStatus(Mutex<StatusState>);

impl FakeStatus {
    pub fn progress(&self) -> Vec<(usize, usize)> {
        lock(&self.0).progress.clone()
    }
    pub fn idle_count(&self) -> usize {
        lock(&self.0).idle_count
    }
    pub fn labels(&self) -> StatusLabels {
        lock(&self.0).labels.clone()
    }
    /// Нажатие «Стоп» в меню.
    pub fn press_stop(&self) {
        let handler = lock(&self.0).on_stop.clone();
        if let Some(handler) = handler {
            handler();
        }
    }
    pub fn press_open_window(&self) {
        let handler = lock(&self.0).on_open_window.clone();
        if let Some(handler) = handler {
            handler();
        }
    }
    pub fn press_open_settings(&self) {
        let handler = lock(&self.0).on_open_settings.clone();
        if let Some(handler) = handler {
            handler();
        }
    }
}

impl StatusIndicator for FakeStatus {
    fn set_labels(&self, labels: StatusLabels) {
        lock(&self.0).labels = labels;
    }
    fn set_on_open_window(&self, handler: Notify) {
        lock(&self.0).on_open_window = Some(handler);
    }
    fn set_on_open_settings(&self, handler: Notify) {
        lock(&self.0).on_open_settings = Some(handler);
    }
    fn set_on_stop(&self, handler: Notify) {
        lock(&self.0).on_stop = Some(handler);
    }
    fn show_progress(&self, typed: usize, total: usize) {
        lock(&self.0).progress.push((typed, total));
    }
    fn show_idle(&self) {
        lock(&self.0).idle_count += 1;
    }
}

#[derive(Default)]
pub struct FakeSystemEvents(Mutex<Option<Notify>>);

impl FakeSystemEvents {
    /// Экран заблокирован.
    pub fn lock_session(&self) {
        let handler = lock(&self.0).clone();
        if let Some(handler) = handler {
            handler();
        }
    }
}

impl SystemEvents for FakeSystemEvents {
    fn set_on_session_lock(&self, handler: Notify) {
        *lock(&self.0) = Some(handler);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn typing_flow() {
        let fakes = Fakes::new();
        let settings = typer_core::ChatSettings::default();
        let request = TypingRequest::new("a", settings, RdpClient::windows_app());
        let result = Arc::new(Mutex::new(None));
        let r = result.clone();
        let handle = fakes
            .backend
            .typist
            .start(request, Arc::new(|_| {}), Box::new(move |res| *lock(&r) = Some(res)));
        assert!(fakes.typist.is_typing());
        handle.stop();
        assert_eq!(fakes.typist.stop_count(), 1);
        fakes.typist.finish(TypingOutcome::Finished);
        assert_eq!(*lock(&result), Some(TypingOutcome::Finished));
    }

    #[test]
    fn raise_session_by_title_uses_lookup() {
        let fakes = Fakes::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let session = SessionWindow::new("c", "t", None);
        fakes.backend.windows.raise_session(
            &session,
            Box::new(move |r| {
                assert_eq!(r, Ok(WindowRef(3)));
                c.fetch_add(1, Ordering::SeqCst);
            }),
        );
        fakes.windows.finish_title_lookup(Ok(WindowRef(3)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn secret_key_created_once() {
        let fakes = Fakes::new();
        assert_eq!(fakes.secret_keys.key(false), Err(SecretKeyError::NotFound));
        let k = fakes.secret_keys.key(true).unwrap();
        assert_eq!(fakes.secret_keys.key(false), Ok(k));
    }
}
