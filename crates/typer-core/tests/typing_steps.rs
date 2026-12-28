//! Порт `TypingStepsTests.swift`.

#![allow(clippy::assert_is_empty)]

use typer_core::typing::{estimated_seconds, make, prepare};
use typer_core::{ChatSettings, Newline, TypingStep};

fn text(s: &str) -> TypingStep {
    TypingStep::Text(s.to_owned())
}

const ENTER: TypingStep = TypingStep::Return { shift: false };

#[test]
fn newline_enter() {
    let steps = make(
        "a\nb",
        &ChatSettings {
            newline: Newline::Enter,
            ..ChatSettings::default()
        },
    );
    assert_eq!(steps, [text("a"), ENTER, text("b")]);
}

#[test]
fn newline_shift_enter() {
    let steps = make(
        "a\nb",
        &ChatSettings {
            newline: Newline::ShiftEnter,
            ..ChatSettings::default()
        },
    );
    assert_eq!(steps, [text("a"), TypingStep::Return { shift: true }, text("b")]);
}

#[test]
fn crlf_and_cr_become_one_newline() {
    let settings = ChatSettings::default();
    assert_eq!(make("a\r\nb", &settings), [text("a"), ENTER, text("b")]);
    assert_eq!(make("a\rb", &settings), [text("a"), ENTER, text("b")]);
    assert_eq!(make("a\r\n\r\nb", &settings).iter().filter(|s| **s == ENTER).count(), 2);
    assert_eq!(prepare("a\r\nb\rc", &settings), "a\nb\nc");
}

#[test]
fn tab_is_key() {
    assert_eq!(
        make("a\tb", &ChatSettings::default()),
        [text("a"), TypingStep::Tab, text("b")]
    );
}

#[test]
fn strip_indent_removes_leading_spaces_and_tabs() {
    let settings = ChatSettings {
        strip_indent: true,
        ..ChatSettings::default()
    };
    assert_eq!(prepare("  a\n\t\tb\n \t c  ", &settings), "a\nb\nc  ");
    assert_eq!(make("\tx", &settings), [text("x")]);
    assert_eq!(make("  a\r\n    b", &settings), [text("a"), ENTER, text("b")]);
}

#[test]
fn indent_kept_by_default() {
    let settings = ChatSettings {
        strip_indent: false,
        ..ChatSettings::default()
    };
    assert_eq!(make("  a", &settings), [text(" "), text(" "), text("a")]);
    assert_eq!(make("\ta", &ChatSettings::default()), [TypingStep::Tab, text("a")]);
}

#[test]
fn empty_lines_survive_strip_indent() {
    let settings = ChatSettings {
        strip_indent: true,
        ..ChatSettings::default()
    };
    assert_eq!(make("a\n\n  b", &settings), [text("a"), ENTER, ENTER, text("b")]);
}

#[test]
fn grapheme_clusters_stay_whole() {
    let family = "👨‍👩‍👧";
    let flag = "🇷🇺";
    let combined = "е\u{0301}";
    let steps = make(&format!("{family}{flag}{combined}я"), &ChatSettings::default());
    assert_eq!(steps, [text(family), text(flag), text(combined), text("я")]);
}

#[test]
fn empty_text() {
    assert!(make("", &ChatSettings::default()).is_empty());
}

#[test]
fn estimated_time() {
    let fast = ChatSettings {
        delay_ms: 0,
        hold_ms: 1,
        ..ChatSettings::default()
    };
    assert!((estimated_seconds(173, &fast) - 0.2076).abs() < 0.0001);
    let slow = ChatSettings {
        delay_ms: 5,
        hold_ms: 5,
        ..ChatSettings::default()
    };
    assert!((estimated_seconds(1000, &slow) - 10.2).abs() < 0.0001);
    assert!(estimated_seconds(0, &slow).abs() < f64::EPSILON);
}
