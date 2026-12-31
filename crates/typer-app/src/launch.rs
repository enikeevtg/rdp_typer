//! Откуда брать бэкенд и папку данных: настоящие, из `RDP_TYPER_DATA_DIR` или демо.

use std::path::PathBuf;
use std::sync::Arc;

use tempfile::TempDir;
use typer_platform::{Backend, SystemEvents};

use crate::demo;

/// Переменная окружения со своей папкой данных (не в режиме `--demo`).
pub const DATA_DIR_ENV: &str = "RDP_TYPER_DATA_DIR";

/// Переменная демо: какую поверхность открыть при старте (только с `--demo`).
pub const DEMO_OPEN_ENV: &str = "RDP_TYPER_DEMO_OPEN";
/// Переменная демо: `light` или `dark` вместо вида системы (только с `--demo`).
pub const DEMO_APPEARANCE_ENV: &str = "RDP_TYPER_APPEARANCE";

/// Поверхность, которую демо открывает сразу, для проверки глазами.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoOpen {
    Settings,
    ChatSettings,
    Pinned,
    Confirm,
    Credentials,
    CredentialsMenu,
}

impl DemoOpen {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "settings" => Some(Self::Settings),
            "chat-settings" => Some(Self::ChatSettings),
            "pinned" => Some(Self::Pinned),
            "confirm" => Some(Self::Confirm),
            "credentials" => Some(Self::Credentials),
            "credentials-menu" => Some(Self::CredentialsMenu),
            _ => None,
        }
    }
}

/// Приложение запущено при входе в систему. Swift смотрит на текущее событие
/// Apple Events: `oapp` со свойством `lgit` (`keyAELaunchedAsLogInItem`).
/// Звать надо из колбэка запуска, пока событие ещё текущее.
#[cfg(target_os = "macos")]
pub fn launched_at_login() -> bool {
    use objc2_foundation::NSAppleEventManager;
    // Четырёхсимвольные коды из AppleEvents.h.
    const OPEN_APPLICATION: u32 = u32::from_be_bytes(*b"oapp");
    const PROP_DATA: u32 = u32::from_be_bytes(*b"prdt");
    const LAUNCHED_AS_LOGIN_ITEM: u32 = u32::from_be_bytes(*b"lgit");
    let manager = NSAppleEventManager::sharedAppleEventManager();
    let Some(event) = manager.currentAppleEvent() else {
        return false;
    };
    event.eventID() == OPEN_APPLICATION
        && event
            .paramDescriptorForKeyword(PROP_DATA)
            .is_some_and(|data| data.enumCodeValue() == LAUNCHED_AS_LOGIN_ITEM)
}

/// На остальных ОС автозапуск не отличается от обычного: окно открывается всегда.
#[cfg(not(target_os = "macos"))]
pub fn launched_at_login() -> bool {
    false
}

/// Параметры командной строки.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Args {
    pub demo: bool,
    pub smoke_test: bool,
}

impl Args {
    pub fn parse(args: impl IntoIterator<Item = String>) -> Self {
        let mut parsed = Self::default();
        for arg in args {
            match arg.as_str() {
                "--demo" => parsed.demo = true,
                "--smoke-test" => parsed.smoke_test = true,
                _ => {}
            }
        }
        parsed
    }
}

/// Всё, что нужно модели при запуске.
pub struct Launch {
    pub backend: Backend,
    pub directory: PathBuf,
    /// Временная папка демо: живёт, пока жив `Launch`.
    pub temp: Option<TempDir>,
    /// Блокировка экрана и смена пользователя.
    pub system_events: Arc<dyn SystemEvents>,
}

impl Launch {
    pub fn prepare(args: Args) -> Self {
        if args.demo {
            // Демо никогда не читает `RDP_TYPER_DATA_DIR` и настоящую папку.
            return demo::prepare();
        }
        let directory = match std::env::var_os(DATA_DIR_ENV) {
            Some(path) if !path.is_empty() => {
                let path = PathBuf::from(path);
                // Ошибку создания увидит первая запись.
                let _ = std::fs::create_dir_all(&path);
                path
            }
            _ => typer_store::paths::default_directory(),
        };
        Self {
            backend: real_backend(),
            directory,
            temp: None,
            system_events: real_system_events(),
        }
    }
}

fn real_backend() -> Backend {
    #[cfg(target_os = "macos")]
    return typer_macos::backend();
    #[cfg(target_os = "windows")]
    return typer_windows::backend();
    #[cfg(target_os = "linux")]
    return typer_linux::backend();
}

fn real_system_events() -> Arc<dyn SystemEvents> {
    #[cfg(target_os = "macos")]
    return typer_macos::system_events();
    #[cfg(target_os = "windows")]
    return typer_windows::system_events();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return Arc::new(typer_platform::unsupported::UnsupportedSystemEvents);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_open_names() {
        assert_eq!(DemoOpen::parse("settings"), Some(DemoOpen::Settings));
        assert_eq!(DemoOpen::parse("chat-settings"), Some(DemoOpen::ChatSettings));
        assert_eq!(DemoOpen::parse(" pinned "), Some(DemoOpen::Pinned));
        assert_eq!(DemoOpen::parse("confirm"), Some(DemoOpen::Confirm));
        assert_eq!(DemoOpen::parse("credentials"), Some(DemoOpen::Credentials));
        assert_eq!(DemoOpen::parse("credentials-menu"), Some(DemoOpen::CredentialsMenu));
        assert_eq!(DemoOpen::parse("x"), None);
    }

    fn parse(list: &[&str]) -> Args {
        Args::parse(list.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn parses_flags() {
        assert_eq!(parse(&[]), Args::default());
        assert_eq!(
            parse(&["--demo", "--smoke-test"]),
            Args {
                demo: true,
                smoke_test: true
            }
        );
        assert!(!parse(&["--other"]).demo);
    }
}
