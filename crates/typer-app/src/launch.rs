//! Откуда брать бэкенд и папку данных: настоящие, из `RDP_TYPER_DATA_DIR` или демо.

use std::path::PathBuf;

use tempfile::TempDir;
use typer_platform::Backend;

use crate::demo;

/// Переменная окружения со своей папкой данных (не в режиме `--demo`).
pub const DATA_DIR_ENV: &str = "RDP_TYPER_DATA_DIR";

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
    pub demo: bool,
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
            demo: false,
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

#[cfg(test)]
mod tests {
    use super::*;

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
