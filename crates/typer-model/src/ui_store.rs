//! Файл `ui.json`: фильтр и боковая колонка между запусками.
//! Ошибка чтения или записи не мешает работе: берутся значения по умолчанию.

use std::path::Path;

use serde_json::{Value, json};
use typer_store::json_file::{JsonFile, ParseFailure};

use crate::views::{SidebarFilter, UiPrefs};

pub const UI_FILE_NAME: &str = "ui.json";

#[derive(Debug)]
pub(crate) struct UiStore {
    file: JsonFile,
}

impl UiStore {
    /// Открывает файл в `directory` и читает значения.
    pub fn open(directory: &Path) -> (Self, UiPrefs) {
        let mut file = JsonFile::new(Some(directory.join(UI_FILE_NAME)));
        let prefs = file.load(decode).unwrap_or_default();
        (Self { file }, prefs)
    }

    pub fn save(&mut self, prefs: &UiPrefs) {
        // Ошибка записи не критична: настройки вида просто не сохранятся.
        let _ = self.file.save(|| encode(prefs));
    }
}

fn filter_name(filter: SidebarFilter) -> &'static str {
    match filter {
        SidebarFilter::All => "all",
        SidebarFilter::Open => "open",
        SidebarFilter::Closed => "closed",
    }
}

pub(crate) fn encode(prefs: &UiPrefs) -> Value {
    json!({
        "schemaVersion": 1,
        "filter": filter_name(prefs.filter),
        "sidebarCollapsed": prefs.sidebar_collapsed,
        "sidebarWidth": prefs.sidebar_width,
    })
}

/// Отсутствующие и неверные поля берутся по умолчанию.
pub(crate) fn decode(bytes: &[u8]) -> Result<UiPrefs, ParseFailure> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| ParseFailure::Broken(e.to_string()))?;
    if !value.is_object() {
        return Err(ParseFailure::Broken("ожидался объект".into()));
    }
    let defaults = UiPrefs::default();
    let range = UiPrefs::SIDEBAR_WIDTH_RANGE;
    Ok(UiPrefs {
        filter: match value.get("filter").and_then(Value::as_str) {
            Some("open") => SidebarFilter::Open,
            Some("closed") => SidebarFilter::Closed,
            _ => SidebarFilter::All,
        },
        sidebar_collapsed: value
            .get("sidebarCollapsed")
            .and_then(Value::as_bool)
            .unwrap_or(defaults.sidebar_collapsed),
        sidebar_width: value
            .get("sidebarWidth")
            .and_then(Value::as_f64)
            .map_or(defaults.sidebar_width, |w| w.clamp(*range.start(), *range.end())),
    })
}
