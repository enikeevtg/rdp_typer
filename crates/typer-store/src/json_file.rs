//! Общее для хранилищ: JSON, атомарная запись, битый файл, ошибка чтения.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;
use uuid::Uuid;

/// Почему файл не разобран.
#[derive(Debug)]
pub enum ParseFailure {
    /// Не JSON или не та форма: файл откладывается в `<имя>.broken`.
    Broken(String),
    /// Файл другой версии: не трогаем и блокируем запись.
    Unsupported(String),
}

#[derive(Debug)]
enum Issue {
    Recovered(PathBuf),
    Read { path: PathBuf, message: String },
    Write { path: PathBuf, message: String },
}

impl Issue {
    fn describe(&self) -> String {
        match self {
            Self::Recovered(backup) => format!("Повреждённый файл сохранён как «{}».", file_name(backup)),
            Self::Read { path, message } => format!(
                "Не удалось прочитать «{}». После устранения ошибки перезапустите приложение. {message}",
                file_name(path)
            ),
            Self::Write { path, message } => format!("Не удалось сохранить «{}». {message}", file_name(path)),
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

#[derive(Debug)]
pub struct JsonFile {
    path: Option<PathBuf>,
    read_issue: Option<Issue>,
    write_issue: Option<Issue>,
}

impl JsonFile {
    /// `None` — только в памяти.
    pub fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            read_issue: None,
            write_issue: None,
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Описание проблемы для показа пользователю: ошибка записи важнее ошибки чтения.
    pub fn issue(&self) -> Option<String> {
        self.write_issue
            .as_ref()
            .or(self.read_issue.as_ref())
            .map(Issue::describe)
    }

    /// Нет файла — `None`. Не прочитан — `None` и блокировка записи. Не
    /// разобран — файл переименовывается в `<имя>.broken`, результат `None`.
    pub fn load<T>(&mut self, parse: impl FnOnce(&[u8]) -> Result<T, ParseFailure>) -> Option<T> {
        let path = self.path.clone()?;
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            Err(error) => {
                self.read_issue = Some(Issue::Read {
                    path,
                    message: error.to_string(),
                });
                return None;
            }
        };
        match parse(&bytes) {
            Ok(value) => Some(value),
            Err(ParseFailure::Unsupported(message)) => {
                self.read_issue = Some(Issue::Read { path, message });
                None
            }
            Err(ParseFailure::Broken(_)) => {
                self.read_issue = Some(match move_aside(&path) {
                    Ok(backup) => Issue::Recovered(backup),
                    Err(error) => Issue::Read {
                        path,
                        message: error.to_string(),
                    },
                });
                None
            }
        }
    }

    /// Пишет документ; при ошибке чтения при открытии не пишет. `false` —
    /// не записано (причина в `issue`).
    pub fn save(&mut self, make: impl FnOnce() -> Value) -> bool {
        let Some(path) = self.path.clone() else { return true };
        if matches!(self.read_issue, Some(Issue::Read { .. })) {
            return false;
        }
        match write_json(&path, &make()) {
            Ok(()) => {
                self.write_issue = None;
                true
            }
            Err(error) => {
                self.write_issue = Some(Issue::Write {
                    path,
                    message: error.to_string(),
                });
                false
            }
        }
    }
}

fn move_aside(path: &Path) -> io::Result<PathBuf> {
    let directory = path.parent().unwrap_or_else(|| Path::new("."));
    let name = file_name(path);
    let mut broken = directory.join(format!("{name}.broken"));
    if broken.exists() {
        let id = Uuid::new_v4()
            .hyphenated()
            .encode_upper(&mut Uuid::encode_buffer())
            .to_owned();
        broken = directory.join(format!("{name}.{id}.broken"));
    }
    fs::rename(path, &broken)?;
    Ok(broken)
}

/// Красивый JSON с отсортированными ключами, как у Swift (`prettyPrinted`, `sortedKeys`).
pub fn to_pretty_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec_pretty(&sorted(value.clone())).expect("Value всегда сериализуется")
}

/// Рекурсивная сортировка ключей: порядок не зависит от возможностей `serde_json`.
fn sorted(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().map(|(key, value)| (key, sorted(value))).collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        other => other,
    }
}

pub fn write_json(path: &Path, value: &Value) -> io::Result<()> {
    write_atomic(path, &to_pretty_bytes(value))
}

/// Временный файл в той же папке и переименование поверх целевого.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(directory)?;
    let temp = directory.join(format!(".{}.{}.tmp", file_name(path), Uuid::new_v4().simple()));
    let result = (|| {
        let mut file = fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
