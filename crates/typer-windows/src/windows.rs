//! Окна сессий `mstsc` и подъём окна (`EnumWindows`, `SetForegroundWindow`).
//!
//! Клиент определяет имя исполняемого файла (`RdpClient::client_id`, для
//! `mstsc` — `mstsc.exe`). Окно сессии `mstsc` дополнительно проверяется по
//! классу `TscShellContainerClass`: окно «Подключение к удалённому рабочему
//! столу» и панель подключения в полноэкранном режиме — не сессии.
//! Ссылка на окно (`WindowRef`) — само значение `HWND`, поэтому у каждой
//! найденной сессии она есть сразу и «посетить» окно не нужно.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use typer_core::{RdpClient, SessionWindow, WindowRef};
use typer_platform::{AppInfo, Callback, Notify, WindowLookupError, WindowService};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_MENU,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, BringWindowToTop, FLASHW_ALL, FLASHW_TIMERNOFG, FLASHWINFO, FlashWindowEx,
    IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
};

use crate::win::{self, EXTRA_INFO, WindowInfo, lock};

/// Класс окна сессии `mstsc`.
pub const MSTSC_CLASS: &str = "TscShellContainerClass";
const MSTSC_EXE: &str = "mstsc.exe";

/// Период опроса списка окон: событий создания и закрытия окон чужих
/// процессов без хуков и цикла сообщений нет, а раз в полсекунды дёшево.
const POLL_PERIOD: Duration = Duration::from_millis(500);
/// Сколько ждать, пока фокус перейдёт на окно после одной попытки.
const SETTLE: Duration = Duration::from_millis(400);

fn normalized(title: &str) -> &str {
    title.trim()
}

/// Окно сессии клиента: чистая логика выбора, без обращений к ОС.
pub fn is_session(client: &RdpClient, exe: &str, class: &str, title: &str) -> bool {
    if !exe.eq_ignore_ascii_case(&client.client_id) {
        return false;
    }
    if client.client_id.eq_ignore_ascii_case(MSTSC_EXE) && class != MSTSC_CLASS {
        return false;
    }
    let title = normalized(title);
    !title.is_empty()
        && !client
            .service_window_titles
            .iter()
            .any(|service| normalized(service).eq_ignore_ascii_case(title))
}

fn session_of(clients: &[RdpClient], info: &WindowInfo) -> Option<SessionWindow> {
    clients
        .iter()
        .find(|client| is_session(client, &info.exe, &info.class, &info.title))
        .map(|client| {
            SessionWindow::new(
                &client.client_id,
                normalized(&info.title),
                Some(win::window_ref(info.hwnd)),
            )
        })
}

/// Сессии, упорядоченные так, чтобы порядок не зависел от порядка окон по оси Z.
fn find_sessions(clients: &[RdpClient]) -> Vec<SessionWindow> {
    if clients.is_empty() {
        return Vec::new();
    }
    let mut sessions: Vec<SessionWindow> = win::top_level_windows()
        .into_iter()
        .filter_map(|hwnd| session_of(clients, &WindowInfo::read(hwnd)))
        .collect();
    sessions.sort_by(|a, b| {
        (&a.client_id, &a.title, a.window.map(|w| w.0)).cmp(&(&b.client_id, &b.title, b.window.map(|w| w.0)))
    });
    sessions
}

fn app_info(info: &WindowInfo) -> Option<AppInfo> {
    (!info.exe.is_empty()).then(|| AppInfo {
        process: info.pid,
        client_id: info.exe.clone(),
        name: win::file_stem(&info.exe).to_owned(),
    })
}

struct Inner {
    clients: Mutex<Vec<RdpClient>>,
    on_change: Mutex<Option<Notify>>,
    last: Mutex<Vec<SessionWindow>>,
    stop: AtomicBool,
}

impl Inner {
    fn clients(&self) -> Vec<RdpClient> {
        lock(&self.clients).clone()
    }

    /// Перечитывает окна и сообщает, если список изменился.
    fn refresh(&self) {
        let sessions = find_sessions(&self.clients());
        let changed = {
            let mut last = lock(&self.last);
            let changed = *last != sessions;
            *last = sessions;
            changed
        };
        if changed {
            let handler = lock(&self.on_change).clone();
            if let Some(handler) = handler {
                handler();
            }
        }
    }
}

pub struct WinWindows {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for WinWindows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinWindows").finish_non_exhaustive()
    }
}

impl Default for WinWindows {
    fn default() -> Self {
        Self::new()
    }
}

impl WinWindows {
    pub fn new() -> Self {
        let inner = Arc::new(Inner {
            clients: Mutex::new(Vec::new()),
            on_change: Mutex::new(None),
            last: Mutex::new(Vec::new()),
            stop: AtomicBool::new(false),
        });
        let weak: Weak<Inner> = Arc::downgrade(&inner);
        // Если поток не запустился, список всё равно читается по запросу.
        let _ = thread::Builder::new().name("typer-windows-poll".into()).spawn(move || {
            while let Some(inner) = weak.upgrade() {
                if inner.stop.load(Ordering::SeqCst) {
                    break;
                }
                inner.refresh();
                drop(inner);
                thread::sleep(POLL_PERIOD);
            }
        });
        Self { inner }
    }
}

impl Drop for WinWindows {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::SeqCst);
    }
}

impl WindowService for WinWindows {
    fn configure(&self, clients: Vec<RdpClient>) {
        *lock(&self.inner.clients) = clients;
        self.inner.refresh();
    }

    fn sessions(&self) -> Vec<SessionWindow> {
        find_sessions(&self.inner.clients())
    }

    fn set_on_change(&self, on_change: Notify) {
        *lock(&self.inner.on_change) = Some(on_change);
    }

    fn frontmost_session(&self) -> Option<SessionWindow> {
        let hwnd = win::foreground()?;
        session_of(&self.inner.clients(), &WindowInfo::read(hwnd))
    }

    fn frontmost_application(&self) -> Option<AppInfo> {
        app_info(&WindowInfo::read(win::foreground()?))
    }

    fn running_applications(&self) -> Vec<AppInfo> {
        let own = std::process::id();
        let mut apps: Vec<AppInfo> = Vec::new();
        for hwnd in win::top_level_windows() {
            let info = WindowInfo::read(hwnd);
            if info.pid == own || info.title.trim().is_empty() {
                continue;
            }
            if let Some(app) = app_info(&info)
                && !apps.iter().any(|a| a.client_id.eq_ignore_ascii_case(&app.client_id))
            {
                apps.push(app);
            }
        }
        apps.sort_by_key(|a| a.name.to_lowercase());
        apps
    }

    fn process_of(&self, window: WindowRef) -> Option<u32> {
        let hwnd = win::window_of(window);
        win::is_window(hwnd)
            .then(|| win::process_id(hwnd))
            .filter(|&pid| pid != 0)
    }

    fn raise(&self, window: WindowRef, done: Callback<Result<(), WindowLookupError>>) {
        // Ожидание фокуса занимает до секунды: не задерживаем вызывающего.
        thread::spawn(move || done(raise_blocking(win::window_of(window))));
    }

    fn raise_window_titled(&self, title: &str, client_id: &str, done: Callback<Result<WindowRef, WindowLookupError>>) {
        let wanted = normalized(title).to_owned();
        let matches: Vec<SessionWindow> = self
            .sessions()
            .into_iter()
            .filter(|s| s.client_id.eq_ignore_ascii_case(client_id) && s.title.eq_ignore_ascii_case(&wanted))
            .collect();
        match matches.as_slice() {
            [] => done(Err(WindowLookupError::Unavailable)),
            [only] => match only.window {
                Some(window) => {
                    thread::spawn(move || done(raise_blocking(win::window_of(window)).map(|()| window)));
                }
                None => done(Err(WindowLookupError::Unavailable)),
            },
            _ => done(Err(WindowLookupError::Ambiguous)),
        }
    }
}

/// Выводит окно вперёд и ждёт фокуса; при неудаче мигает кнопкой на панели задач.
pub fn raise_blocking(hwnd: HWND) -> Result<(), WindowLookupError> {
    if !win::is_window(hwnd) {
        return Err(WindowLookupError::Unavailable);
    }
    if bring_to_front(hwnd) {
        return Ok(());
    }
    flash(hwnd);
    Err(WindowLookupError::FocusFailed)
}

fn wait_foreground(hwnd: HWND, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if win::foreground() == Some(hwnd) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Windows разрешает `SetForegroundWindow` только процессу, который владеет
/// передним окном или недавно получил ввод. Пробуем по возрастанию навязчивости:
/// прямой вызов; присоединение к потоку переднего окна (общая очередь ввода);
/// нажатие Alt (система считает, что ввод только что был у нас).
fn bring_to_front(hwnd: HWND) -> bool {
    // SAFETY: функции принимают любые значения дескрипторов.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    for attempt in 0..3 {
        if win::foreground() == Some(hwnd) {
            return true;
        }
        match attempt {
            0 => {
                // SAFETY: см. выше.
                let _ = unsafe { SetForegroundWindow(hwnd) };
            }
            1 => set_foreground_attached(hwnd),
            _ => {
                tap_alt();
                // SAFETY: см. выше.
                let _ = unsafe { SetForegroundWindow(hwnd) };
            }
        }
        if wait_foreground(hwnd, SETTLE) {
            return true;
        }
    }
    false
}

fn set_foreground_attached(hwnd: HWND) {
    let Some(front) = win::foreground() else { return };
    let (_, front_thread) = win::owner_ids(front);
    // SAFETY: вызов без аргументов.
    let current = unsafe { GetCurrentThreadId() };
    // SAFETY: присоединение и отсоединение парные; ошибка присоединения
    // (поток чужой сессии, тот же поток) просто оставляет обычный вызов.
    unsafe {
        let attached =
            front_thread != 0 && front_thread != current && AttachThreadInput(current, front_thread, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        if attached {
            let _ = AttachThreadInput(current, front_thread, false);
        }
    }
}

/// Нажимает и отпускает Alt с нашей меткой: слежение за вводом свои события пропускает.
fn tap_alt() {
    let event = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_MENU,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: EXTRA_INFO,
            },
        },
    };
    let events = [
        event(windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(0)),
        event(KEYEVENTF_KEYUP),
    ];
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(40);
    // SAFETY: срез живёт на время вызова, `size` — размер `INPUT`.
    let _ = unsafe { SendInput(&events, size) };
}

fn flash(hwnd: HWND) {
    let info = FLASHWINFO {
        cbSize: u32::try_from(size_of::<FLASHWINFO>()).unwrap_or(0),
        hwnd,
        dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG,
        uCount: 3,
        dwTimeout: 0,
    };
    // SAFETY: структура живёт на время вызова.
    let _ = unsafe { FlashWindowEx(&raw const info) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(id: &str, service: &[&str]) -> RdpClient {
        RdpClient {
            client_id: id.into(),
            name: id.into(),
            service_window_titles: service.iter().map(|&s| s.into()).collect(),
            has_keyboard_modes: false,
        }
    }

    #[test]
    fn mstsc_needs_its_class() {
        let mstsc = client("mstsc.exe", &["Remote Desktop Connection"]);
        assert!(is_session(
            &mstsc,
            "mstsc.exe",
            MSTSC_CLASS,
            "server - Remote Desktop Connection"
        ));
        assert!(is_session(&mstsc, "MSTSC.EXE", MSTSC_CLASS, "server"));
        // Диалог выбора компьютера и панель подключения — другие классы.
        assert!(!is_session(&mstsc, "mstsc.exe", "#32770", "server"));
        assert!(!is_session(&mstsc, "mstsc.exe", "BBarWindowClass", "server"));
    }

    #[test]
    fn service_titles_and_blank_are_not_sessions() {
        let mstsc = client("mstsc.exe", &["Remote Desktop Connection"]);
        assert!(!is_session(
            &mstsc,
            "mstsc.exe",
            MSTSC_CLASS,
            "Remote Desktop Connection"
        ));
        assert!(!is_session(
            &mstsc,
            "mstsc.exe",
            MSTSC_CLASS,
            " remote desktop connection "
        ));
        assert!(!is_session(&mstsc, "mstsc.exe", MSTSC_CLASS, "  "));
    }

    #[test]
    fn other_clients_match_by_exe_only() {
        let other = client("custom.exe", &[]);
        assert!(is_session(&other, "custom.exe", "AnyClass", "title"));
        assert!(!is_session(&other, "mstsc.exe", MSTSC_CLASS, "title"));
        assert!(!is_session(&other, "", "AnyClass", "title"));
    }
}
