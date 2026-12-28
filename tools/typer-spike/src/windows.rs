//! Набор на Windows через `SendInput`.

use std::mem::size_of;
use std::thread::sleep;

use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
    MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_RETURN, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};
use windows::core::PWSTR;

use crate::{Options, Step};

/// Способы набора; первый — по умолчанию.
pub const METHODS: &[&str] = &["unicode", "unicode-batch"];

/// Метка «RTYP» в `dwExtraInfo`: по ней приложение отличит свои события от физических.
const EXTRA_INFO: usize = 0x5254_5950;

/// Класс окна сеанса `mstsc`.
const MSTSC_CLASS: &str = "TscShellContainerClass";

pub fn type_steps(steps: &[Step], options: &Options) -> Result<(), String> {
    let batch = match options.method.as_deref() {
        None | Some("unicode") => false,
        Some("unicode-batch") => true,
        Some(other) => {
            return Err(format!(
                "неизвестный способ «{other}», доступны: {}",
                METHODS.join(", ")
            ));
        }
    };
    print_foreground();
    for step in steps {
        match step {
            Step::Text(text) => type_text(text, options, batch)?,
            Step::Return { shift } => press_key(VK_RETURN, *shift, options)?,
            Step::Tab => press_key(VK_TAB, false, options)?,
        }
        if !options.delay.is_zero() {
            sleep(options.delay);
        }
    }
    Ok(())
}

/// Событие клавиатуры с общей меткой.
fn key_event(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: EXTRA_INFO,
            },
        },
    }
}

/// Отправляет события одним вызовом и проверяет, что приняты все.
fn send(events: &[INPUT]) -> Result<(), String> {
    if events.is_empty() {
        return Ok(());
    }
    let size = i32::try_from(size_of::<INPUT>()).expect("размер INPUT помещается в i32");
    // SAFETY: срез живёт на время вызова, `size` — размер `INPUT`.
    let sent = unsafe { SendInput(events, size) };
    if usize::try_from(sent).is_ok_and(|n| n == events.len()) {
        return Ok(());
    }
    let err = windows::core::Error::from_thread();
    Err(format!(
        "SendInput принял {sent} из {} событий: {err}. Если ошибка 5 (отказано в доступе), \
         окно, скорее всего, запущено с повышенными правами: UIPI блокирует ввод в него \
         из процесса с обычными правами — запустите typer-spike с тем же уровнем прав",
        events.len()
    ))
}

/// Графема как Unicode-события: нажатия и отпускания всех кодовых единиц UTF-16.
fn type_text(text: &str, options: &Options, batch: bool) -> Result<(), String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let downs: Vec<INPUT> = units
        .iter()
        .map(|&u| key_event(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE))
        .collect();
    let ups: Vec<INPUT> = units
        .iter()
        .map(|&u| key_event(VIRTUAL_KEY(0), u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP))
        .collect();
    if batch {
        let all: Vec<INPUT> = downs.into_iter().chain(ups).collect();
        return send(&all);
    }
    // Все нажатия подряд (старшая и младшая половины суррогата — по порядку), затем отпускания.
    send(&downs)?;
    if !options.hold.is_zero() {
        sleep(options.hold);
    }
    send(&ups)
}

/// Настоящая клавиша (Enter/Tab), при `shift` — внутри Shift.
fn press_key(vk: VIRTUAL_KEY, shift: bool, options: &Options) -> Result<(), String> {
    let scan_of = |vk: VIRTUAL_KEY| {
        // SAFETY: чистая функция без указателей.
        let scan = unsafe { MapVirtualKeyW(u32::from(vk.0), MAPVK_VK_TO_VSC) };
        u16::try_from(scan).unwrap_or(0)
    };
    let (key_scan, shift_scan) = (scan_of(vk), scan_of(VK_SHIFT));
    if shift {
        send(&[key_event(VK_SHIFT, shift_scan, KEYBD_EVENT_FLAGS(0))])?;
    }
    send(&[key_event(vk, key_scan, KEYBD_EVENT_FLAGS(0))])?;
    if !options.hold.is_zero() {
        sleep(options.hold);
    }
    send(&[key_event(vk, key_scan, KEYEVENTF_KEYUP)])?;
    if shift {
        send(&[key_event(VK_SHIFT, shift_scan, KEYEVENTF_KEYUP)])?;
    }
    Ok(())
}

/// Печатает сведения об активном окне и подсказку про `mstsc`.
fn print_foreground() {
    // SAFETY: функция без аргументов; вернуть может нулевой HWND.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        println!("Активное окно: нет (возможно, рабочий стол заблокирован)");
        return;
    }
    let mut class = [0u16; 256];
    // SAFETY: буфер живёт на время вызова.
    let n = unsafe { GetClassNameW(hwnd, &mut class) };
    let class = from_buf(&class, n);
    let mut title = [0u16; 512];
    // SAFETY: буфер живёт на время вызова.
    let n = unsafe { GetWindowTextW(hwnd, &mut title) };
    let title = from_buf(&title, n);
    println!("Активное окно: HWND {:?}", hwnd.0);
    println!("  класс:  {class}");
    println!("  заголовок: {title}");
    println!(
        "  процесс: {}",
        process_name(hwnd).unwrap_or_else(|| "неизвестно".into())
    );
    if class == MSTSC_CLASS {
        println!("  это сеанс mstsc (TscShellContainerClass) — то, что нужно");
    } else {
        println!("  это не сеанс mstsc (ожидался {MSTSC_CLASS}): набор пойдёт в это окно");
    }
}

fn from_buf(buf: &[u16], len: i32) -> String {
    let len = usize::try_from(len).unwrap_or(0).min(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Путь к exe процесса-владельца окна.
fn process_name(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    // SAFETY: `pid` живёт на время вызова.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    if pid == 0 {
        return None;
    }
    // SAFETY: обычный вызов; полученный дескриптор закрываем ниже.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 1024];
    let mut len = u32::try_from(buf.len()).ok()?;
    // SAFETY: `buf` и `len` живут на время вызова, `len` — ёмкость буфера.
    let res = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &raw mut len) };
    // SAFETY: `handle` получен из OpenProcess и закрывается один раз.
    let _ = unsafe { CloseHandle(handle) };
    res.ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}
