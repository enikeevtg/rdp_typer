//! Набор на windows. Заполняет агент этой ОС.

use crate::{Options, Step};

/// Способы набора; первый — по умолчанию.
pub const METHODS: &[&str] = &["unicode"];

pub fn type_steps(_steps: &[Step], _options: &Options) -> Result<(), String> {
    Err("не реализовано".into())
}
