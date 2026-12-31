//! Общее для потоков с циклом сообщений.

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, TranslateMessage, WM_APP,
    WM_QUIT,
};

/// Сообщение «проверь очередь команд» для потоков, которым команды шлют снаружи.
pub const WM_WAKE: u32 = WM_APP + 1;

/// Создаёт очередь сообщений потока (она заводится первым обращением): без
/// неё `PostThreadMessageW` с другого потока не сработает.
pub fn ensure_queue() -> u32 {
    let mut msg = MSG::default();
    // SAFETY: `msg` живёт на время вызова; PM_NOREMOVE ничего не извлекает.
    let _ = unsafe { PeekMessageW(&raw mut msg, None, 0, 0, PM_NOREMOVE) };
    // SAFETY: вызов без аргументов.
    unsafe { GetCurrentThreadId() }
}

/// Отправляет потоку сообщение (будит его или, с `WM_QUIT`, останавливает).
pub fn post(thread_id: u32, message: u32) {
    // Ошибка значит, что потока уже нет, — будить некого.
    // SAFETY: простая отправка сообщения потоку по идентификатору.
    let _ = unsafe { PostThreadMessageW(thread_id, message, WPARAM(0), LPARAM(0)) };
}

pub fn post_quit(thread_id: u32) {
    post(thread_id, WM_QUIT);
}

/// Крутит сообщения, пока не придёт `WM_QUIT`. `on_thread_message` получает
/// сообщения без окна (`WM_WAKE`, `WM_HOTKEY`); остальные уходят окнам потока.
pub fn run(mut on_thread_message: impl FnMut(&MSG)) {
    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` живёт на время вызова.
        let result = unsafe { GetMessageW(&raw mut msg, None, 0, 0) };
        // 0 — WM_QUIT, -1 — ошибка: в обоих случаях цикл заканчивается.
        if result.0 <= 0 {
            break;
        }
        if msg.hwnd.0.is_null() {
            on_thread_message(&msg);
        } else {
            // SAFETY: `msg` получено от GetMessageW.
            unsafe {
                let _ = TranslateMessage(&raw const msg);
                DispatchMessageW(&raw const msg);
            }
        }
    }
}
