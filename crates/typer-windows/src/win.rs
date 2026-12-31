//! Мелкие помощники Win32: окна, процессы, строки.

use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard};

use typer_core::WindowRef;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, MAX_PATH, TRUE};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongW,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

/// Метка своих синтетических событий в `dwExtraInfo`, "RDPT" (как на macOS).
pub const EXTRA_INFO: usize = 0x5244_5054;

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Строка в UTF-16 с завершающим нулём.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Ссылка на окно для остальных частей приложения: само значение `HWND`.
/// Окна могут исчезнуть, поэтому перед использованием проверяется `is_window`.
pub fn window_ref(hwnd: HWND) -> WindowRef {
    WindowRef(hwnd.0 as usize as u64)
}

pub fn window_of(reference: WindowRef) -> HWND {
    HWND(usize::try_from(reference.0).unwrap_or(0) as *mut c_void)
}

pub fn is_window(hwnd: HWND) -> bool {
    // SAFETY: функция принимает любое значение дескриптора.
    unsafe { IsWindow(Some(hwnd)) }.as_bool()
}

pub fn foreground() -> Option<HWND> {
    // SAFETY: функция без аргументов; нулевой результат — «нет окна».
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.0.is_null()).then_some(hwnd)
}

fn from_buffer(buffer: &[u16], length: i32) -> String {
    let length = usize::try_from(length).unwrap_or(0).min(buffer.len());
    String::from_utf16_lossy(&buffer[..length])
}

pub fn class_name(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    // SAFETY: буфер живёт на время вызова.
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    from_buffer(&buffer, length)
}

pub fn title(hwnd: HWND) -> String {
    // SAFETY: простой запрос длины.
    let length = unsafe { GetWindowTextLengthW(hwnd) };
    let capacity = usize::try_from(length).unwrap_or(0) + 1;
    let mut buffer = vec![0u16; capacity];
    // SAFETY: буфер живёт на время вызова.
    let copied = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    from_buffer(&buffer, copied)
}

/// Идентификатор процесса и потока окна.
pub fn owner_ids(hwnd: HWND) -> (u32, u32) {
    let mut pid = 0u32;
    // SAFETY: `pid` живёт на время вызова.
    let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    (pid, thread)
}

pub fn process_id(hwnd: HWND) -> u32 {
    owner_ids(hwnd).0
}

/// Путь к exe процесса; `None` — нет доступа или процесса нет.
pub fn process_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    // SAFETY: обычный вызов; дескриптор закрывается ниже.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = vec![0u16; MAX_PATH as usize * 4];
    let mut length = u32::try_from(buffer.len()).ok()?;
    // SAFETY: буфер и длина живут на время вызова, `length` — ёмкость буфера.
    let result =
        unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &raw mut length) };
    // SAFETY: дескриптор получен от OpenProcess и закрывается один раз.
    let _ = unsafe { CloseHandle(handle) };
    result.ok()?;
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

/// Имя исполняемого файла из пути: `C:\Windows\System32\mstsc.exe` → `mstsc.exe`.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Имя без расширения: `mstsc.exe` → `mstsc`.
pub fn file_stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// Сведения об окне верхнего уровня.
#[derive(Debug, Clone)]
pub struct WindowInfo {
    pub hwnd: HWND,
    pub class: String,
    pub title: String,
    pub pid: u32,
    /// Имя exe процесса (`mstsc.exe`); пусто, если не удалось узнать.
    pub exe: String,
}

impl WindowInfo {
    pub fn read(hwnd: HWND) -> Self {
        let pid = process_id(hwnd);
        let exe = process_path(pid).map_or_default(|p| file_name(&p).to_owned());
        Self {
            hwnd,
            class: class_name(hwnd),
            title: title(hwnd),
            pid,
            exe,
        }
    }
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` живёт на время вызова, размер — размер u32.
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast::<c_void>(),
            u32::try_from(size_of::<u32>()).unwrap_or(4),
        )
    };
    result.is_ok() && cloaked != 0
}

/// Окно, которое пользователь видит как отдельное приложение: видимое, без
/// владельца, не служебное и не скрытое оболочкой (окна UWP в фоне).
fn is_user_window(hwnd: HWND) -> bool {
    // SAFETY: функции принимают любое значение дескриптора.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        if GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.0.is_null()) {
            return false;
        }
        let style = u32::try_from(GetWindowLongW(hwnd, GWL_EXSTYLE)).unwrap_or(0);
        if style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 {
            return false;
        }
    }
    !is_cloaked(hwnd)
}

unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` — указатель на `Vec<HWND>` из `top_level_windows`, живой на время EnumWindows.
    let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
    if is_user_window(hwnd) {
        list.push(hwnd);
    }
    TRUE
}

/// Окна верхнего уровня для пользователя, от переднего к заднему.
pub fn top_level_windows() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    // SAFETY: указатель на `list` живёт до конца вызова; callback только пополняет вектор.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut list as isize)) };
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        assert_eq!(file_name(r"C:\Windows\System32\mstsc.exe"), "mstsc.exe");
        assert_eq!(file_name("mstsc.exe"), "mstsc.exe");
        assert_eq!(file_stem("mstsc.exe"), "mstsc");
        assert_eq!(file_stem("noext"), "noext");
    }

    #[test]
    fn wide_has_terminator() {
        assert_eq!(wide("ab"), vec![97, 98, 0]);
    }

    #[test]
    fn window_ref_roundtrip() {
        let hwnd = HWND(0x1234 as *mut c_void);
        assert_eq!(window_of(window_ref(hwnd)), hwnd);
    }
}
