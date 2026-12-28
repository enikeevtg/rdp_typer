//! Разбор командной строки.

pub const USAGE: &str = "\
typer-mac-check — пошаговая проверка бэкенда macOS на живом Windows App.

Использование: typer-mac-check <проверка> [параметры]

Проверки:
  permissions [--request]   разрешения; --request показывает запрос и открывает настройки
  windows [--seconds N]     окна сессий, запомненные окна, процесс, смена списка (20 с)
  mode                      режим клавиатуры Windows App (Unicode / Scancode)
  raise <заголовок>         вывести окно сессии вперёд
  type [<заголовок>]        набрать контрольную строку; без заголовка — через 3 с в окно впереди
      --delay-ms <мс>         пауза между символами, по умолчанию 0
      --hold-ms <мс>          удержание клавиши, по умолчанию 1
      --shift-enter           переводы строк через Shift+Enter
      --no-switch-mode        не переключать режим клавиатуры
      --text <строка>         свой текст вместо контрольного
  stop-test [<заголовок>]   длинный набор; нажмите клавишу или кликните — набор должен остановиться
  hotkeys [--seconds N]     глобальные сочетания по умолчанию (30 с)
  clipboard                 строка из буфера обмена (длина и начало)
  status [--seconds N]      значок в строке меню: проценты и пункты меню (10 с)
  keychain                  только чтение: ключ в Связке ключей и файл учётных данных
  auth                      Touch ID или пароль
  launch-device <имя>       открыть сохранённое устройство Windows App
  launch-file <путь.rdp>    открыть файл подключения
  all                       все проверки по порядку, между шагами ждёт Enter

Код выхода: 0 — проверка пройдена, 1 — не пройдена, 2 — ошибка параметров.
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeOpts {
    pub title: Option<String>,
    pub delay_ms: u32,
    pub hold_ms: u32,
    pub shift_enter: bool,
    pub no_switch_mode: bool,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Permissions { request: bool },
    Windows { seconds: u64 },
    Mode,
    Raise { title: String },
    Type(TypeOpts),
    StopTest { title: Option<String> },
    Hotkeys { seconds: u64 },
    Clipboard,
    Status { seconds: u64 },
    Keychain,
    Auth,
    LaunchDevice { name: String },
    LaunchFile { path: String },
    All,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Help,
    Run(Command),
}

/// Параметры одной проверки: флаги, значения и позиционные аргументы.
struct Rest<'a> {
    items: &'a [String],
    pos: usize,
    positional: Vec<String>,
}

impl<'a> Rest<'a> {
    fn value(&mut self, flag: &str) -> Result<String, String> {
        self.pos += 1;
        self.items
            .get(self.pos)
            .cloned()
            .ok_or_else(|| format!("у {flag} нет значения"))
    }

    fn number<T: std::str::FromStr>(&mut self, flag: &str) -> Result<T, String> {
        let text = self.value(flag)?;
        text.parse().map_err(|_| format!("{flag}: «{text}» — не число"))
    }

    /// Разбирает аргументы; `flag` обрабатывает известные флаги и возвращает `false` для чужих.
    fn run(
        items: &'a [String],
        mut flag: impl FnMut(&mut Self, &str) -> Result<bool, String>,
    ) -> Result<Vec<String>, String> {
        let mut rest = Self {
            items,
            pos: 0,
            positional: Vec::new(),
        };
        while rest.pos < items.len() {
            let arg = items[rest.pos].clone();
            if arg.starts_with("--") {
                if !flag(&mut rest, &arg)? {
                    return Err(format!("неизвестный параметр {arg}"));
                }
            } else {
                rest.positional.push(arg);
            }
            rest.pos += 1;
        }
        Ok(rest.positional)
    }
}

fn no_args(items: &[String]) -> Result<(), String> {
    match items.first() {
        None => Ok(()),
        Some(extra) => Err(format!("лишний аргумент «{extra}»")),
    }
}

/// Единственный обязательный позиционный аргумент.
fn one(mut positional: Vec<String>, what: &str) -> Result<String, String> {
    if positional.len() > 1 {
        return Err(format!("лишний аргумент «{}»", positional[1]));
    }
    positional.pop().ok_or_else(|| format!("не указан {what}"))
}

/// Необязательный позиционный аргумент.
fn optional(mut positional: Vec<String>) -> Result<Option<String>, String> {
    if positional.len() > 1 {
        return Err(format!("лишний аргумент «{}»", positional[1]));
    }
    Ok(positional.pop())
}

fn seconds_only(items: &[String], default: u64) -> Result<u64, String> {
    let mut seconds = default;
    let positional = Rest::run(items, |rest, flag| match flag {
        "--seconds" => {
            seconds = rest.number(flag)?;
            Ok(true)
        }
        _ => Ok(false),
    })?;
    no_args(&positional)?;
    Ok(seconds)
}

pub fn parse(args: &[String]) -> Result<Parsed, String> {
    let Some(name) = args.first() else {
        return Ok(Parsed::Help);
    };
    if matches!(name.as_str(), "--help" | "-h" | "help") {
        return Ok(Parsed::Help);
    }
    let items = &args[1..];
    if items.iter().any(|a| a == "--help" || a == "-h") {
        return Ok(Parsed::Help);
    }
    let command = match name.as_str() {
        "permissions" => {
            let mut request = false;
            let positional = Rest::run(items, |_, flag| match flag {
                "--request" => {
                    request = true;
                    Ok(true)
                }
                _ => Ok(false),
            })?;
            no_args(&positional)?;
            Command::Permissions { request }
        }
        "windows" => Command::Windows {
            seconds: seconds_only(items, 20)?,
        },
        "mode" => {
            no_args(items)?;
            Command::Mode
        }
        "raise" => Command::Raise {
            title: one(Rest::run(items, |_, _| Ok(false))?, "заголовок окна")?,
        },
        "type" => {
            let mut opts = TypeOpts {
                title: None,
                delay_ms: 0,
                hold_ms: 1,
                shift_enter: false,
                no_switch_mode: false,
                text: None,
            };
            let positional = Rest::run(items, |rest, flag| {
                match flag {
                    "--delay-ms" => opts.delay_ms = rest.number(flag)?,
                    "--hold-ms" => opts.hold_ms = rest.number(flag)?,
                    "--shift-enter" => opts.shift_enter = true,
                    "--no-switch-mode" => opts.no_switch_mode = true,
                    "--text" => opts.text = Some(rest.value(flag)?),
                    _ => return Ok(false),
                }
                Ok(true)
            })?;
            opts.title = optional(positional)?;
            Command::Type(opts)
        }
        "stop-test" => Command::StopTest {
            title: optional(Rest::run(items, |_, _| Ok(false))?)?,
        },
        "hotkeys" => Command::Hotkeys {
            seconds: seconds_only(items, 30)?,
        },
        "clipboard" => {
            no_args(items)?;
            Command::Clipboard
        }
        "status" => Command::Status {
            seconds: seconds_only(items, 10)?,
        },
        "keychain" => {
            no_args(items)?;
            Command::Keychain
        }
        "auth" => {
            no_args(items)?;
            Command::Auth
        }
        "launch-device" => Command::LaunchDevice {
            name: one(Rest::run(items, |_, _| Ok(false))?, "имя устройства")?,
        },
        "launch-file" => Command::LaunchFile {
            path: one(Rest::run(items, |_, _| Ok(false))?, "путь к .rdp")?,
        },
        "all" => {
            no_args(items)?;
            Command::All
        }
        other => return Err(format!("неизвестная проверка «{other}»")),
    };
    Ok(Parsed::Run(command))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(line: &str) -> Result<Parsed, String> {
        let args: Vec<String> = line.split_whitespace().map(String::from).collect();
        parse(&args)
    }

    fn run(line: &str) -> Command {
        match p(line).unwrap() {
            Parsed::Run(command) => command,
            Parsed::Help => panic!("ожидалась команда"),
        }
    }

    #[test]
    fn help() {
        assert_eq!(p("").unwrap(), Parsed::Help);
        assert_eq!(p("--help").unwrap(), Parsed::Help);
        assert_eq!(p("type --help").unwrap(), Parsed::Help);
    }

    #[test]
    fn defaults() {
        assert_eq!(run("windows"), Command::Windows { seconds: 20 });
        assert_eq!(run("hotkeys"), Command::Hotkeys { seconds: 30 });
        assert_eq!(run("status --seconds 3"), Command::Status { seconds: 3 });
        assert_eq!(run("permissions --request"), Command::Permissions { request: true });
    }

    #[test]
    fn type_options() {
        let Command::Type(opts) = run("type Server --delay-ms 5 --hold-ms 2 --shift-enter --no-switch-mode --text abc")
        else {
            panic!()
        };
        assert_eq!(opts.title.as_deref(), Some("Server"));
        assert_eq!((opts.delay_ms, opts.hold_ms), (5, 2));
        assert!(opts.shift_enter && opts.no_switch_mode);
        assert_eq!(opts.text.as_deref(), Some("abc"));
        let Command::Type(bare) = run("type") else { panic!() };
        assert_eq!(bare.title, None);
        assert_eq!(bare.hold_ms, 1);
    }

    #[test]
    fn errors() {
        assert!(p("raise").is_err());
        assert!(p("raise a b").is_err());
        assert!(p("windows --seconds").is_err());
        assert!(p("windows --seconds x").is_err());
        assert!(p("mode extra").is_err());
        assert!(p("type --bogus").is_err());
        assert!(p("nope").is_err());
    }

    #[test]
    fn positional_commands() {
        assert_eq!(run("launch-device pc1"), Command::LaunchDevice { name: "pc1".into() });
        assert!(p("launch-device мой пк").is_err());
    }
}
