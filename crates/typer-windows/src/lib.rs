//! Бэкенд Windows; на других ОС крейт пуст.
#![cfg(target_os = "windows")]

use typer_platform::Backend;

/// Каркас: все службы «не поддерживаются» до этапа 6.
pub fn backend() -> Backend {
    typer_platform::unsupported::backend()
}
