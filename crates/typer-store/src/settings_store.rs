//! Глобальные настройки в JSON-файле.

use std::path::PathBuf;

use typer_core::GlobalSettings;

use crate::documents::{decode_settings, encode_settings};
use crate::json_file::JsonFile;

#[derive(Debug)]
pub struct SettingsStore {
    settings: GlobalSettings,
    file: JsonFile,
}

impl SettingsStore {
    /// `path` = `None` — только в памяти. Нет файла или он битый — значения
    /// по умолчанию (битый файл переименовывается в `<имя>.broken`).
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut file = JsonFile::new(path);
        let settings = file.load(decode_settings).unwrap_or_default();
        Self { settings, file }
    }

    pub fn settings(&self) -> &GlobalSettings {
        &self.settings
    }

    pub fn storage_issue(&self) -> Option<String> {
        self.file.issue()
    }

    /// `false` — файл не записан, прежние настройки остались.
    pub fn update(&mut self, settings: GlobalSettings) -> bool {
        if !self.file.save(|| encode_settings(&settings)) {
            return false;
        }
        self.settings = settings;
        true
    }
}
