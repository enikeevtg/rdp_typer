//! Набор Unicode через CGEvent и остановка по физическому вводу (агент B).
//! Перенос `UnicodeTypist.swift`. Режим клавиатуры читает/переключает
//! `windows::MacKeyboardMode` (или напрямую `ax`).

use std::sync::Arc;

use typer_platform::{Callback, TypingError, TypingHandle, TypingOutcome, TypingProgress, TypingRequest, Typist};

#[derive(Debug, Default)]
pub struct MacTypist {}

impl MacTypist {
    pub fn new() -> Self {
        Self {}
    }
}

impl Typist for MacTypist {
    fn is_typing(&self) -> bool {
        false
    }
    fn start(
        &self,
        _request: TypingRequest,
        _progress: Arc<dyn Fn(TypingProgress) + Send + Sync>,
        done: Callback<TypingOutcome>,
    ) -> TypingHandle {
        done(TypingOutcome::Failed(TypingError::Unsupported));
        TypingHandle::inert()
    }
    fn stop(&self) {}
}
