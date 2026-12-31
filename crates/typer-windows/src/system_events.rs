//! Блокировка сессии и смена пользователя: `WTSRegisterSessionNotification`.
//!
//! Уведомления приходят окну, поэтому у службы свой поток со скрытым окном
//! только для сообщений (`HWND_MESSAGE`) и циклом сообщений. Поток
//! запускается при первом `set_on_session_lock`; обработчик можно заменить
//! в любой момент.

use std::sync::{Mutex, Once};
use std::thread;

use typer_platform::{Notify, SystemEvents};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, HWND_MESSAGE, RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_WTSSESSION_CHANGE,
    WNDCLASSW,
};
use windows::core::PCWSTR;

use crate::msgloop;
use crate::win::{lock, wide};

/// Коды `wParam` у `WM_WTSSESSION_CHANGE`.
const WTS_CONSOLE_DISCONNECT: usize = 0x2;
const WTS_REMOTE_DISCONNECT: usize = 0x4;
const WTS_SESSION_LOGOFF: usize = 0x6;
const WTS_SESSION_LOCK: usize = 0x7;

/// Обработчик один на процесс: у оконной процедуры нет пользовательских данных.
static HANDLER: Mutex<Option<Notify>> = Mutex::new(None);

/// Какие изменения сессии требуют закрыть учётные данные: блокировка экрана,
/// отключение (смена пользователя) и выход из системы.
fn closes_access(event: usize) -> bool {
    matches!(
        event,
        WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT | WTS_SESSION_LOGOFF
    )
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_WTSSESSION_CHANGE && closes_access(wparam.0) {
        let handler = lock(&HANDLER).clone();
        if let Some(handler) = handler {
            handler();
        }
        return LRESULT(0);
    }
    // SAFETY: стандартная обработка по умолчанию с теми же аргументами.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Тело потока: окно, регистрация уведомлений, цикл. Окно и поток живут до конца процесса.
fn run() {
    let class_name = wide("RdpTyperSessionEvents");
    // SAFETY: запрос дескриптора своего модуля.
    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: windows::Win32::Foundation::HINSTANCE(module.0),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..WNDCLASSW::default()
    };
    // SAFETY: структура и имя класса живут на время вызова.
    if unsafe { RegisterClassW(&raw const class) } == 0 {
        return;
    }
    // SAFETY: класс зарегистрирован выше; окно только для сообщений.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR::null(),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(class.hInstance),
            None,
        )
    };
    let Ok(hwnd) = hwnd else { return };
    // SAFETY: окно создано этим потоком и будет получать сообщения в цикле ниже.
    if unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) }.is_err() {
        return;
    }
    msgloop::run(|_| {});
}

#[derive(Default)]
pub struct WinSystemEvents {
    start: Once,
}

impl std::fmt::Debug for WinSystemEvents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinSystemEvents").finish_non_exhaustive()
    }
}

impl WinSystemEvents {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SystemEvents for WinSystemEvents {
    fn set_on_session_lock(&self, handler: Notify) {
        *lock(&HANDLER) = Some(handler);
        self.start.call_once(|| {
            // Без потока уведомлений просто не будет: закрытие учётных данных по таймеру остаётся.
            let _ = thread::Builder::new().name("typer-session-events".into()).spawn(run);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_and_disconnect_close_access() {
        assert!(closes_access(WTS_SESSION_LOCK));
        assert!(closes_access(WTS_CONSOLE_DISCONNECT));
        assert!(closes_access(WTS_REMOTE_DISCONNECT));
        assert!(closes_access(WTS_SESSION_LOGOFF));
        // Разблокировка (0x8) и вход (0x5) — не повод.
        assert!(!closes_access(0x8));
        assert!(!closes_access(0x5));
    }
}
