//! Бэкенд Linux (X11); на других ОС крейт пуст.
#![cfg(target_os = "linux")]

use typer_platform::Backend;

/// Каркас: все службы «не поддерживаются» до этапа 7.
pub fn backend() -> Backend {
    typer_platform::unsupported::backend()
}
