//! Сквозной тест набора на Windows: настоящие `SendInput`, хуки и окна.
//!
//! Тест создаёт собственное окно верхнего уровня с многострочным `EDIT`,
//! находит его через `WindowService` (клиент — exe самого теста, поэтому
//! `mstsc` не нужен), выводит вперёд, набирает контрольную строку через
//! `Typist` с проверкой фокуса и сравнивает текст, который прочитан из
//! `EDIT` сообщением `WM_GETTEXT`.
//!
//! Требует интерактивного рабочего стола (на `windows-latest` в GitHub Actions
//! он есть). Передний план получаем через `WindowService::raise` — там же
//! обходы запрета на смену фокуса (`AttachThreadInput`, нажатие Alt). Если
//! фокус не получен, тест падает с понятным сообщением, а не молча пропускается.
//! Тесты делят клавиатуру и передний план, поэтому идут строго по очереди.
#![cfg(windows)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard, Once};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use typer_core::{ChatSettings, CredentialSession, RdpClient, SessionWindow, WindowRef};
use typer_platform::{
    StopReason, TypingHandle, TypingOutcome, TypingProgress, TypingRequest, Typist, WindowLookupError, WindowService,
};
use typer_windows::typist::WinTypist;
use typer_windows::windows::WinWindows;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, SetFocus, VK_F15,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN,
    GW_CHILD, GetMessageW, GetWindow, MSG, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW,
    TranslateMessage, WINDOW_EX_STYLE, WM_CLOSE, WM_CREATE, WM_DESTROY, WM_GETTEXT, WM_GETTEXTLENGTH, WM_SETFOCUS,
    WM_SIZE, WNDCLASSW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::{PCWSTR, w};

// ---------- окно с EDIT ----------

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_CREATE => {
            // SAFETY: дочерний EDIT создаётся в оконной процедуре своего родителя.
            let edit = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("EDIT"),
                    PCWSTR::null(),
                    WS_CHILD
                        | WS_VISIBLE
                        | WS_VSCROLL
                        | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                            (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
                        ),
                    0,
                    0,
                    580,
                    360,
                    Some(hwnd),
                    None,
                    None,
                    None,
                )
            };
            // Без EDIT тест не имеет смысла: -1 отменяет создание окна.
            if edit.is_err() {
                return LRESULT(-1);
            }
            LRESULT(0)
        }
        WM_SIZE => {
            // SAFETY: дочернее окно принадлежит этому потоку.
            unsafe {
                if let Ok(edit) = GetWindow(hwnd, GW_CHILD) {
                    let width = i32::try_from(lparam.0 & 0xFFFF).unwrap_or(0);
                    let height = i32::try_from((lparam.0 >> 16) & 0xFFFF).unwrap_or(0);
                    let _ = MoveWindow(edit, 0, 0, width, height, true);
                }
            }
            LRESULT(0)
        }
        WM_SETFOCUS => {
            // Фокус ввода всегда у EDIT.
            // SAFETY: дочернее окно принадлежит этому потоку.
            unsafe {
                if let Ok(edit) = GetWindow(hwnd, GW_CHILD) {
                    let _ = SetFocus(Some(edit));
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // SAFETY: окно принадлежит этому потоку.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: завершает цикл сообщений этого потока.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: стандартная обработка по умолчанию с теми же аргументами.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn register_class() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: запрос дескриптора своего модуля.
        let module = unsafe { GetModuleHandleW(None) }.expect("дескриптор модуля");
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: HINSTANCE(module.0),
            lpszClassName: w!("RdpTyperE2eWindow"),
            ..WNDCLASSW::default()
        };
        // SAFETY: структура и имя класса живут на время вызова (имя — статический литерал).
        assert_ne!(unsafe { RegisterClassW(&raw const class) }, 0, "RegisterClassW");
    });
}

/// Окно верхнего уровня с `EDIT` и собственным потоком сообщений.
struct TestWindow {
    hwnd: usize,
    edit: usize,
    title: String,
    thread: Option<JoinHandle<()>>,
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

impl TestWindow {
    fn open(label: &str) -> Self {
        register_class();
        let title = format!(
            "RDP Typer e2e {label} {} {}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        );
        let (ready_tx, ready_rx) = channel();
        let window_title = title.clone();
        let thread = thread::spawn(move || {
            let wide: Vec<u16> = window_title.encode_utf16().chain([0]).collect();
            // SAFETY: класс зарегистрирован, заголовок живёт на время вызова.
            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("RdpTyperE2eWindow"),
                    PCWSTR(wide.as_ptr()),
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    100,
                    100,
                    600,
                    400,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .expect("окно теста");
            // SAFETY: дочернее окно принадлежит этому потоку.
            let edit = unsafe { GetWindow(hwnd, GW_CHILD) }.expect("EDIT");
            ready_tx
                .send((hwnd.0 as usize, edit.0 as usize))
                .expect("готовность окна");
            let mut msg = MSG::default();
            // SAFETY: обычный цикл сообщений своего потока.
            while unsafe { GetMessageW(&raw mut msg, None, 0, 0) }.0 > 0 {
                unsafe {
                    let _ = TranslateMessage(&raw const msg);
                    DispatchMessageW(&raw const msg);
                }
            }
        });
        let (hwnd, edit) = ready_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("окно не создалось");
        Self {
            hwnd,
            edit,
            title,
            thread: Some(thread),
        }
    }

    fn edit_text(&self) -> String {
        let edit = HWND(self.edit as *mut c_void);
        // SAFETY: сообщения чтения текста; EDIT обрабатывает их на своём потоке, мы ждём ответа.
        unsafe {
            let length = usize::try_from(SendMessageW(edit, WM_GETTEXTLENGTH, None, None).0).unwrap_or(0);
            let mut buffer = vec![0u16; length + 1];
            let copied = SendMessageW(
                edit,
                WM_GETTEXT,
                Some(WPARAM(buffer.len())),
                Some(LPARAM(buffer.as_mut_ptr() as isize)),
            )
            .0;
            String::from_utf16_lossy(&buffer[..usize::try_from(copied).unwrap_or(0)])
        }
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: окно принадлежит потоку, который закроется сам.
        let _ = unsafe { PostMessageW(Some(HWND(self.hwnd as *mut c_void)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

// ---------- окружение ----------

/// Тесты делят клавиатуру и передний план.
fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Env {
    windows: Arc<WinWindows>,
    typist: WinTypist,
    client: RdpClient,
}

impl Env {
    fn new() -> Self {
        // Клиент — exe теста: так окна теста становятся «сессиями» без `mstsc`.
        let exe = std::env::current_exe().expect("путь к тесту");
        let client = RdpClient {
            client_id: exe.file_name().expect("имя exe").to_string_lossy().into_owned(),
            name: "e2e".into(),
            service_window_titles: Vec::new(),
            has_keyboard_modes: false,
        };
        let windows = Arc::new(WinWindows::new());
        windows.configure(vec![client.clone()]);
        Self {
            windows,
            typist: WinTypist::new(),
            client,
        }
    }

    /// Сессия с заголовком окна; ждёт, пока окно появится в списке.
    fn session(&self, window: &TestWindow) -> SessionWindow {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(found) = self.windows.sessions().into_iter().find(|s| s.title == window.title) {
                return found;
            }
            assert!(
                Instant::now() < deadline,
                "окно «{}» не найдено службой окон",
                window.title
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn raise(&self, session: &SessionWindow) {
        let window = session.window.expect("у сессии есть ссылка на окно");
        let (tx, rx) = channel();
        self.windows.raise(
            window,
            Box::new(move |result: Result<(), WindowLookupError>| {
                let _ = tx.send(result);
            }),
        );
        let result = rx.recv_timeout(Duration::from_secs(15)).expect("raise не завершился");
        assert_eq!(
            result,
            Ok(()),
            "окно не стало передним: на CI нужен интерактивный рабочий стол"
        );
        assert!(
            self.windows.is_focused(window, &identity(session)),
            "is_focused после raise"
        );
    }

    fn start(
        &self,
        session: &SessionWindow,
        text: &str,
        settings: ChatSettings,
    ) -> (TypingHandle, Receiver<TypingOutcome>, Arc<Mutex<Vec<TypingProgress>>>) {
        let window: WindowRef = session.window.expect("у сессии есть ссылка на окно");
        let mut request = TypingRequest::new(text, settings, self.client.clone());
        request.target_process = self.windows.process_of(window);
        assert_eq!(request.target_process, Some(std::process::id()), "process_of");
        let windows = Arc::clone(&self.windows);
        let who = identity(session);
        request.verify_focus = Some(Arc::new(move || windows.is_focused(window, &who)));
        let (tx, rx) = channel();
        let steps = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&steps);
        let handle = self.typist.start(
            request,
            Arc::new(move |p| sink.lock().unwrap().push(p)),
            Box::new(move |outcome| {
                let _ = tx.send(outcome);
            }),
        );
        (handle, rx, steps)
    }
}

fn identity(session: &SessionWindow) -> CredentialSession {
    CredentialSession::new(&session.client_id, &session.title)
}

fn finish(rx: &Receiver<TypingOutcome>) -> TypingOutcome {
    rx.recv_timeout(Duration::from_secs(60)).expect("набор не завершился")
}

fn settings(delay_ms: u32) -> ChatSettings {
    ChatSettings {
        delay_ms,
        ..ChatSettings::default()
    }
}

/// Нажатие клавиши без нашей метки: для хука это «физический» ввод.
fn foreign_key_press() {
    let event = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_F15,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let events = [event(KEYBD_EVENT_FLAGS(0)), event(KEYEVENTF_KEYUP)];
    // SAFETY: срез живёт на время вызова, размер — размер `INPUT`.
    let sent = unsafe { SendInput(&events, i32::try_from(size_of::<INPUT>()).unwrap()) };
    assert_eq!(sent, 2, "SendInput принял не всё");
}

// ---------- сценарии ----------

#[test]
fn types_control_string_into_edit() {
    let _guard = serial();
    let env = Env::new();
    let window = TestWindow::open("main");
    let session = env.session(&window);
    env.raise(&session);

    // Кириллица, эмодзи (суррогатная пара), ZWJ-последовательность, Tab, переводы строк.
    let text = "Привет, мир! 😀 κόσμε\tтаб\nвторая строка 👨‍👩‍👧 ok\n\nконец";
    let (_handle, rx, steps) = env.start(&session, text, settings(0));
    assert_eq!(finish(&rx), TypingOutcome::Finished);
    assert!(!env.typist.is_typing());

    // Многострочный EDIT хранит перевод строки как CR LF.
    assert_eq!(window.edit_text(), text.replace('\n', "\r\n"));

    let steps = steps.lock().unwrap();
    let last = steps.last().expect("был прогресс");
    assert_eq!(last.typed, last.total);
    assert_eq!(steps.first().map(|p| p.typed), Some(0));
}

#[test]
fn focus_loss_stops_typing() {
    let _guard = serial();
    let env = Env::new();
    let target = TestWindow::open("target");
    let other = TestWindow::open("other");
    let target_session = env.session(&target);
    let other_session = env.session(&other);
    env.raise(&target_session);

    // 300 символов с паузой 15 мс — около 4,5 с: хватает времени уйти с окна.
    let text = "a".repeat(300);
    let (_handle, rx, _steps) = env.start(&target_session, &text, settings(15));
    thread::sleep(Duration::from_millis(600));
    env.raise(&other_session);

    match finish(&rx) {
        TypingOutcome::Stopped { typed, reason } => {
            assert_eq!(reason, StopReason::FocusLost);
            assert!(typed > 0 && typed < 300, "typed = {typed}");
        }
        other => panic!("ожидалась остановка по потере фокуса, получено {other:?}"),
    }
    assert!(target.edit_text().len() < 300);
}

#[test]
fn stop_handle_stops_typing() {
    let _guard = serial();
    let env = Env::new();
    let window = TestWindow::open("stop");
    let session = env.session(&window);
    env.raise(&session);

    let text = "b".repeat(300);
    let (handle, rx, _steps) = env.start(&session, &text, settings(15));
    thread::sleep(Duration::from_millis(500));
    handle.stop();
    match finish(&rx) {
        TypingOutcome::Stopped { typed, reason } => {
            assert_eq!(reason, StopReason::StopRequested);
            assert!(typed < 300);
        }
        other => panic!("ожидалась остановка по запросу, получено {other:?}"),
    }
}

#[test]
fn foreign_keystroke_stops_typing() {
    let _guard = serial();
    let env = Env::new();
    let window = TestWindow::open("keys");
    let session = env.session(&window);
    env.raise(&session);

    let text = "c".repeat(300);
    let (_handle, rx, _steps) = env.start(&session, &text, settings(15));
    // К этому времени хуки давно стоят. Нажатие без нашей метки для них неотличимо от физического.
    thread::sleep(Duration::from_millis(800));
    foreign_key_press();
    match finish(&rx) {
        TypingOutcome::Stopped { typed, reason } => {
            assert_eq!(reason, StopReason::UserKey);
            assert!(typed < 300);
        }
        other => panic!("ожидалась остановка по клавише, получено {other:?}"),
    }
}

#[test]
fn raise_unknown_window_is_unavailable() {
    let _guard = serial();
    let env = Env::new();
    let (tx, rx) = channel();
    env.windows.raise(
        WindowRef(0xDEAD_BEEF),
        Box::new(move |result| {
            let _ = tx.send(result);
        }),
    );
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(5)).unwrap(),
        Err(WindowLookupError::Unavailable)
    );
}
