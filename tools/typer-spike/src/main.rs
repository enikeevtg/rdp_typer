//! Одноразовая проверка: через несколько секунд набирает контрольную строку
//! в активное окно. Нужна, чтобы до основной работы убедиться, что `mstsc`,
//! Remmina и FreeRDP пропускают Unicode-набор без потерь.

use std::process::ExitCode;
use std::time::Duration;

use unicode_segmentation::UnicodeSegmentation as _;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(target_os = "windows")]
use windows as platform;

/// Контрольная строка: латиница и ASCII-знаки, кириллица с «ё», типографика,
/// символы вне BMP (эмодзи с модификатором, флаг), табуляция, отступы.
pub const CONTROL_TEXT: &str = "\
1 Latin: The quick brown fox jumps over the lazy dog 0123456789
2 ASCII: !@#$%^&*()_+-=[]{};':\",./<>?\\|`~
3 Кириллица: Съешь же ещё этих мягких французских булок, ЁЛКА
4 Типографика: «ёлки» — „палки“ … №5 ±10 °C € ½ ≠ →
5 Эмодзи: 👍🏽 🇷🇺 😀
\t6 Таб в начале строки
    7 Четыре пробела в начале
8 Конец";

/// Шаг набора, как в `TypingSteps` приложения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Одна графема: может состоять из нескольких кодовых точек.
    Text(String),
    /// Перевод строки — настоящая клавиша Enter (или Shift+Enter).
    Return { shift: bool },
    /// Табуляция — настоящая клавиша Tab.
    Tab,
}

/// Параметры набора.
#[derive(Debug, Clone)]
pub struct Options {
    /// Пауза между шагами.
    pub delay: Duration,
    /// Удержание клавиши между нажатием и отпусканием.
    pub hold: Duration,
    /// Переводы строк через Shift+Enter.
    pub shift_enter: bool,
    /// Способ набора, если у ОС их несколько (см. `platform::METHODS`).
    pub method: Option<String>,
}

/// Разбивает текст на шаги: перевод строки и табуляция — клавиши, остальное — графемы.
pub fn steps(text: &str, shift_enter: bool) -> Vec<Step> {
    text.graphemes(true)
        .map(|g| match g {
            "\n" | "\r\n" => Step::Return { shift: shift_enter },
            "\t" => Step::Tab,
            other => Step::Text(other.to_owned()),
        })
        .collect()
}

const USAGE: &str = "\
typer-spike — набирает контрольную строку в активное окно.

Использование: typer-spike [параметры]
  --wait <с>        пауза перед набором, по умолчанию 3
  --delay-ms <мс>   пауза между символами, по умолчанию 0
  --hold-ms <мс>    удержание клавиши, по умолчанию 1
  --shift-enter     переводы строк через Shift+Enter
  --method <имя>    способ набора, если у ОС их несколько
  --text <строка>   набрать свою строку вместо контрольной
  --print           только показать контрольную строку и способы набора
  -h, --help        эта справка";

struct Args {
    wait: Duration,
    options: Options,
    text: String,
    print_only: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        wait: Duration::from_secs(3),
        options: Options {
            delay: Duration::ZERO,
            hold: Duration::from_millis(1),
            shift_enter: false,
            method: None,
        },
        text: CONTROL_TEXT.to_owned(),
        print_only: false,
    };
    let mut it = std::env::args().skip(1);
    let number = |name: &str, value: Option<String>| -> Result<u64, String> {
        value
            .ok_or_else(|| format!("{name}: нужно значение"))?
            .parse()
            .map_err(|_| format!("{name}: нужно целое число"))
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--wait" => args.wait = Duration::from_secs(number(&arg, it.next())?),
            "--delay-ms" => args.options.delay = Duration::from_millis(number(&arg, it.next())?),
            "--hold-ms" => args.options.hold = Duration::from_millis(number(&arg, it.next())?),
            "--shift-enter" => args.options.shift_enter = true,
            "--method" => args.options.method = Some(it.next().ok_or("--method: нужно имя")?),
            "--text" => args.text = it.next().ok_or("--text: нужна строка")?,
            "--print" => args.print_only = true,
            "-h" | "--help" => return Err(USAGE.to_owned()),
            other => return Err(format!("неизвестный параметр {other}\n\n{USAGE}")),
        }
    }
    Ok(args)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    println!("Способы набора: {}", platform::METHODS.join(", "));
    println!("--- контрольная строка ---\n{}\n--------------------------", args.text);
    if args.print_only {
        return ExitCode::SUCCESS;
    }
    let steps = steps(&args.text, args.options.shift_enter);
    println!(
        "Через {} с наберу {} шагов в активное окно. Переключитесь в окно RDP и поставьте курсор.",
        args.wait.as_secs(),
        steps.len()
    );
    std::thread::sleep(args.wait);
    match platform::type_steps(&steps, &args.options) {
        Ok(()) => {
            println!("Готово.");
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Ошибка набора: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_keys_and_graphemes() {
        let s = steps("a\tб\n👍🏽", false);
        assert_eq!(
            s,
            vec![
                Step::Text("a".into()),
                Step::Tab,
                Step::Text("б".into()),
                Step::Return { shift: false },
                Step::Text("👍🏽".into()),
            ]
        );
    }

    #[test]
    fn control_text_has_all_kinds() {
        let s = steps(CONTROL_TEXT, true);
        assert!(s.contains(&Step::Tab));
        assert!(s.contains(&Step::Return { shift: true }));
        assert!(s.contains(&Step::Text("🇷🇺".into())));
    }
}
