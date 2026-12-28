//! Текст → шаги Unicode-набора. Перевод строки и табуляция — настоящие
//! клавиши, остальное — символы целыми графемами.

use unicode_segmentation::UnicodeSegmentation;

use crate::models::{ChatSettings, Newline};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TypingStep {
    /// Символ (графема) Unicode-строкой.
    Text(String),
    Return {
        shift: bool,
    },
    Tab,
}

/// Длина в графемах, как `String.count` в Swift.
pub fn grapheme_len(text: &str) -> usize {
    text.graphemes(true).count()
}

/// Переводы строк к `\n` и, если нужно, без начальных отступов.
pub fn prepare(text: &str, settings: &ChatSettings) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if !settings.strip_indent {
        return text;
    }
    text.split('\n')
        .map(strip_leading_blanks)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Убирает начальные пробелы и табуляции целыми графемами.
fn strip_leading_blanks(line: &str) -> &str {
    let mut rest = line;
    for grapheme in line.graphemes(true) {
        if grapheme != " " && grapheme != "\t" {
            break;
        }
        rest = &rest[grapheme.len()..];
    }
    rest
}

pub fn make(text: &str, settings: &ChatSettings) -> Vec<TypingStep> {
    prepare(text, settings)
        .graphemes(true)
        .map(|grapheme| match grapheme {
            "\n" => TypingStep::Return {
                shift: settings.newline == Newline::ShiftEnter,
            },
            "\t" => TypingStep::Tab,
            other => TypingStep::Text(other.to_owned()),
        })
        .collect()
}

/// Оценка времени набора: прогон прототипа — 173 символа за 0,2 с при
/// паузе 0 и удержании 1 мс, ~0,2 мс сверх пауз на символ.
pub fn estimated_seconds(characters: usize, settings: &ChatSettings) -> f64 {
    characters as f64 * (f64::from(settings.delay_ms) + f64::from(settings.hold_ms) + 0.2) / 1000.0
}

/// Шаги для готовых строк-символов (логин и пароль): по графемам.
pub(crate) fn text_steps(text: &str) -> impl Iterator<Item = TypingStep> + '_ {
    text.graphemes(true).map(|g| TypingStep::Text(g.to_owned()))
}
