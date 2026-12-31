//! Чтение текста из буфера обмена (`CF_UNICODETEXT`).

use std::thread::sleep;
use std::time::Duration;

use typer_platform::Clipboard;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;

#[derive(Debug, Default)]
pub struct WinClipboard {}

impl WinClipboard {
    pub fn new() -> Self {
        Self {}
    }
}

/// Текст до первого нуля (или весь срез, если нуля нет).
fn text_until_nul(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

/// Буфер обмена открывает один процесс за раз: при занятости пробуем ещё.
fn open_clipboard() -> bool {
    for _ in 0..10 {
        // SAFETY: окно не задано — буфер привязывается к текущей задаче.
        if unsafe { OpenClipboard(None) }.is_ok() {
            return true;
        }
        sleep(Duration::from_millis(10));
    }
    false
}

impl Clipboard for WinClipboard {
    fn read_string(&self) -> Option<String> {
        if !open_clipboard() {
            return None;
        }
        let text = read_text();
        // SAFETY: буфер открыт выше этим потоком.
        let _ = unsafe { CloseClipboard() };
        text
    }
}

/// Только при открытом буфере.
fn read_text() -> Option<String> {
    // SAFETY: буфер открыт вызывающим.
    let data: HANDLE = unsafe { GetClipboardData(u32::from(CF_UNICODETEXT.0)) }.ok()?;
    let global = HGLOBAL(data.0);
    // SAFETY: память принадлежит буферу обмена и остаётся действительной до CloseClipboard.
    let size = unsafe { GlobalSize(global) } / size_of::<u16>();
    // SAFETY: блокировка памяти буфера; снимается ниже.
    let pointer = unsafe { GlobalLock(global) }.cast::<u16>();
    if pointer.is_null() {
        return None;
    }
    // SAFETY: заблокированный блок содержит `size` единиц UTF-16.
    let text = text_until_nul(unsafe { std::slice::from_raw_parts(pointer, size) });
    // SAFETY: парная разблокировка; результат (остаток счётчика) не важен.
    let _ = unsafe { GlobalUnlock(global) };
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_at_nul() {
        let units: Vec<u16> = "абв".encode_utf16().chain([0, 65, 66]).collect();
        assert_eq!(text_until_nul(&units), "абв");
        assert_eq!(text_until_nul(&[]), "");
        assert_eq!(text_until_nul(&[72, 73]), "HI");
    }
}
