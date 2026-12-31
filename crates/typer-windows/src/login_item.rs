//! Автозапуск: значение в `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

use typer_platform::{LoginItem, LoginItemError};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

use crate::win::wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "RDP Typer";

#[derive(Debug, Default)]
pub struct WinLoginItem {}

impl WinLoginItem {
    pub fn new() -> Self {
        Self {}
    }
}

/// Команда запуска: путь к exe в кавычках (в пути бывают пробелы).
fn command_for(exe: &std::path::Path) -> String {
    format!("\"{}\"", exe.display())
}

fn current_command() -> Result<String, LoginItemError> {
    std::env::current_exe()
        .map(|exe| command_for(&exe))
        .map_err(|e| LoginItemError::Failed(e.to_string()))
}

fn failed(code: WIN32_ERROR) -> LoginItemError {
    LoginItemError::Failed(windows::core::Error::from_hresult(code.to_hresult()).message())
}

/// Открытый раздел `Run`; закрывается при уничтожении.
struct RunKey(HKEY);

impl RunKey {
    fn open(access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Result<Option<Self>, LoginItemError> {
        let path = wide(RUN_KEY);
        let mut key = HKEY::default();
        // SAFETY: строка и `key` живут на время вызова.
        let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr()), None, access, &raw mut key) };
        match status {
            ERROR_SUCCESS => Ok(Some(Self(key))),
            ERROR_FILE_NOT_FOUND => Ok(None),
            other => Err(failed(other)),
        }
    }

    /// Раздел создаётся, если его нет (на чистой учётной записи он есть всегда).
    fn create() -> Result<Self, LoginItemError> {
        let path = wide(RUN_KEY);
        let mut key = HKEY::default();
        // SAFETY: строка и `key` живут на время вызова.
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &raw mut key,
                None,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(Self(key))
        } else {
            Err(failed(status))
        }
    }
}

impl Drop for RunKey {
    fn drop(&mut self) {
        // SAFETY: раздел открыт нами и закрывается один раз.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn read_value() -> Option<String> {
    let key = RunKey::open(KEY_QUERY_VALUE).ok().flatten()?;
    let name = wide(VALUE_NAME);
    let mut size = 0u32;
    // SAFETY: первый вызов только узнаёт размер.
    let status = unsafe { RegQueryValueExW(key.0, PCWSTR(name.as_ptr()), None, None, None, Some(&raw mut size)) };
    if status != ERROR_SUCCESS || size == 0 {
        return None;
    }
    let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
    let mut capacity = u32::try_from(buffer.len() * 2).ok()?;
    // SAFETY: буфер вмещает `capacity` байт и живёт на время вызова.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name.as_ptr()),
            None,
            None,
            Some(buffer.as_mut_ptr().cast::<u8>()),
            Some(&raw mut capacity),
        )
    };
    (status == ERROR_SUCCESS).then(|| {
        let units = (capacity as usize / 2).min(buffer.len());
        String::from_utf16_lossy(&buffer[..units])
            .trim_end_matches('\0')
            .to_owned()
    })
}

impl LoginItem for WinLoginItem {
    /// Включён, если значение указывает на этот exe: после переноса программы
    /// старая запись считается выключенной, а повторное включение её исправит.
    fn is_enabled(&self) -> bool {
        match (read_value(), current_command()) {
            (Some(value), Ok(command)) => value.eq_ignore_ascii_case(&command),
            _ => false,
        }
    }

    fn set_enabled(&self, enabled: bool) -> Result<(), LoginItemError> {
        if enabled {
            let command = wide(&current_command()?);
            let key = RunKey::create()?;
            let name = wide(VALUE_NAME);
            // SAFETY: данные — UTF-16 с нулём, REG_SZ ожидает размер в байтах вместе с нулём.
            let bytes = unsafe { std::slice::from_raw_parts(command.as_ptr().cast::<u8>(), command.len() * 2) };
            // SAFETY: раздел открыт на запись, срез живёт на время вызова.
            let status = unsafe { RegSetValueExW(key.0, PCWSTR(name.as_ptr()), None, REG_SZ, Some(bytes)) };
            return if status == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(failed(status))
            };
        }
        let Some(key) = RunKey::open(KEY_SET_VALUE)? else {
            return Ok(());
        };
        let name = wide(VALUE_NAME);
        // SAFETY: раздел открыт на запись, строка живёт на время вызова.
        let status = unsafe { RegDeleteValueW(key.0, PCWSTR(name.as_ptr())) };
        match status {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            other => Err(failed(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_is_quoted() {
        assert_eq!(
            command_for(std::path::Path::new(r"C:\Program Files\RDP Typer\rdp-typer.exe")),
            r#""C:\Program Files\RDP Typer\rdp-typer.exe""#
        );
    }
}
