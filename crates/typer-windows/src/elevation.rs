//! Повышенные права и UIPI: из процесса с обычными правами синтетический ввод
//! в окно администратора молча отбрасывается, поэтому набор в такое окно
//! не начинается, а пользователь получает понятную ошибку.

use std::ffi::c_void;

use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// Что известно о правах процесса.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rights {
    Elevated,
    Normal,
    /// Не удалось выяснить (процесса уже нет и т. п.): набор не блокируем.
    Unknown,
}

/// Блокирует ли UIPI ввод из процесса с правами `own` в процесс с правами `target`.
pub fn blocks_input(own: Rights, target: Rights) -> bool {
    own != Rights::Elevated && target == Rights::Elevated
}

fn token_rights(token: HANDLE) -> Rights {
    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    // SAFETY: буфер — `TOKEN_ELEVATION` указанного размера, живёт на время вызова.
    let result = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast::<c_void>()),
            u32::try_from(size_of::<TOKEN_ELEVATION>()).unwrap_or(4),
            &raw mut returned,
        )
    };
    match result {
        Ok(()) if elevation.TokenIsElevated != 0 => Rights::Elevated,
        Ok(()) => Rights::Normal,
        Err(_) => Rights::Unknown,
    }
}

/// Права нашего процесса.
pub fn own_rights() -> Rights {
    let mut token = HANDLE::default();
    // SAFETY: псевдодескриптор текущего процесса не закрывается; `token` закрываем ниже.
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) };
    if opened.is_err() {
        return Rights::Unknown;
    }
    let rights = token_rights(token);
    // SAFETY: токен получен выше и закрывается один раз.
    let _ = unsafe { CloseHandle(token) };
    rights
}

/// Права процесса `pid`. Отказ в доступе к токену из процесса с обычными
/// правами сам по себе признак более высокого уровня целостности.
pub fn process_rights(pid: u32) -> Rights {
    // SAFETY: обычный вызов; дескриптор закрывается ниже.
    let process = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(process) => process,
        Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => return Rights::Elevated,
        Err(_) => return Rights::Unknown,
    };
    let mut token = HANDLE::default();
    // SAFETY: `process` получен выше; `token` закрываем ниже.
    let opened = unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) };
    let rights = match opened {
        Ok(()) => {
            let rights = token_rights(token);
            // SAFETY: токен получен выше и закрывается один раз.
            let _ = unsafe { CloseHandle(token) };
            rights
        }
        Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => Rights::Elevated,
        Err(_) => Rights::Unknown,
    };
    // SAFETY: дескриптор получен от OpenProcess и закрывается один раз.
    let _ = unsafe { CloseHandle(process) };
    rights
}

/// Не пустит ли UIPI наш ввод в процесс `pid`.
pub fn input_blocked_for(pid: u32) -> bool {
    blocks_input(own_rights(), process_rights(pid))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uipi_blocks_only_normal_to_elevated() {
        assert!(blocks_input(Rights::Normal, Rights::Elevated));
        assert!(blocks_input(Rights::Unknown, Rights::Elevated));
        assert!(!blocks_input(Rights::Elevated, Rights::Elevated));
        assert!(!blocks_input(Rights::Normal, Rights::Normal));
        assert!(!blocks_input(Rights::Normal, Rights::Unknown));
    }

    #[test]
    fn own_process_is_known() {
        assert_ne!(own_rights(), Rights::Unknown);
        assert!(!input_blocked_for(std::process::id()));
    }
}
