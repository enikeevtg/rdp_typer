//! Вывод, ввод и ожидание обратных вызовов бэкенда.

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use typer_platform::Callback;

/// Итог одной проверки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail(String),
    /// Не проверялась (нет данных или пользователь пропустил).
    Skip(String),
}

impl Verdict {
    pub fn is_fail(&self) -> bool {
        matches!(self, Self::Fail(_))
    }
}

pub fn ok(text: impl std::fmt::Display) {
    println!("✓ {text}");
}

pub fn bad(text: impl std::fmt::Display) {
    println!("✗ {text}");
}

pub fn info(text: impl std::fmt::Display) {
    println!("  {text}");
}

pub fn flush() {
    let _ = std::io::stdout().flush();
}

/// Печатает итог проверки и возвращает его же.
pub fn report(name: &str, verdict: Verdict) -> Verdict {
    match &verdict {
        Verdict::Pass => ok(format!("{name}: пройдено")),
        Verdict::Fail(why) => bad(format!("{name}: НЕ ПРОЙДЕНО — {why}")),
        Verdict::Skip(why) => println!("– {name}: пропущено — {why}"),
    }
    verdict
}

/// Вызывает операцию с обратным вызовом и ждёт результат.
pub fn wait_for<T: Send + 'static>(start: impl FnOnce(Callback<T>), timeout: Duration) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    start(Box::new(move |value| {
        let _ = tx.send(value);
    }));
    rx.recv_timeout(timeout).ok()
}

pub fn sleep_secs(seconds: u64) {
    std::thread::sleep(Duration::from_secs(seconds));
}

/// Строка со стандартного ввода; `None` — ввод закрыт.
pub fn read_line() -> Option<String> {
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim().to_owned()),
    }
}

pub fn prompt(text: &str) -> Option<String> {
    print!("{text} ");
    flush();
    read_line()
}

pub fn wait_enter(text: &str) {
    let _ = prompt(&format!("\n▶ {text} Нажмите Enter."));
}

/// Вопрос «да/нет»; `None` — ввод закрыт.
pub fn ask_yes_no(text: &str) -> Option<bool> {
    let answer = prompt(&format!("{text} [y/n]"))?;
    Some(matches!(answer.to_lowercase().as_str(), "y" | "yes" | "д" | "да"))
}

pub fn countdown(seconds: u64, what: &str) {
    for left in (1..=seconds).rev() {
        println!("  {what} через {left}…");
        flush();
        sleep_secs(1);
    }
}
