//! Запуск файла `.rdp` и сохранённого устройства Windows App (агент C).
//! Перенос `launchConnection` из `AXWindowService.swift`; сохранённые
//! устройства — `crate::devices` (агент A, общий код AX).

use std::path::Path;
use std::sync::Mutex;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{NSArray, NSError, NSString, NSURL};
use typer_platform::{Callback, ConnectionLauncher, LaunchError};

#[derive(Debug, Default)]
pub struct MacLauncher {}

impl MacLauncher {
    pub fn new() -> Self {
        Self {}
    }
}

/// Файл `.rdp`, обычный и читаемый (как проверка в Swift).
fn is_launchable_file(path: &Path) -> bool {
    let is_rdp = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rdp"));
    is_rdp
        && std::fs::canonicalize(path)
            .and_then(|real| std::fs::File::open(&real).and_then(|f| f.metadata()))
            .is_ok_and(|m| m.is_file())
}

impl ConnectionLauncher for MacLauncher {
    fn launch_file(&self, path: &Path, client_id: &str, done: Callback<Result<(), LaunchError>>) {
        if !is_launchable_file(path) {
            done(Err(LaunchError::Failed("файл подключения недоступен".into())));
            return;
        }
        let path = path.to_path_buf();
        let client_id = client_id.to_owned();
        // Как в Swift: вызов с главного потока.
        DispatchQueue::main().exec_async(move || open_file(&path, &client_id, done));
    }

    fn launch_saved_device(&self, name: &str, done: Callback<Result<(), LaunchError>>) {
        crate::devices::launch_saved_device(name, done);
    }
}

fn open_file(path: &Path, client_id: &str, done: Callback<Result<(), LaunchError>>) {
    let workspace = NSWorkspace::sharedWorkspace();
    let bundle_id = NSString::from_str(client_id);
    let Some(application) = workspace.URLForApplicationWithBundleIdentifier(&bundle_id) else {
        done(Err(LaunchError::ClientNotInstalled {
            client_id: client_id.to_owned(),
        }));
        return;
    };
    let Some(file) = NSURL::from_file_path(path) else {
        done(Err(LaunchError::Failed("путь к файлу не разобран".into())));
        return;
    };
    let configuration = NSWorkspaceOpenConfiguration::configuration();
    configuration.setActivates(true);
    let done = Mutex::new(Some(done));
    let handler = RcBlock::new(move |app: *mut NSRunningApplication, error: *mut NSError| {
        // SAFETY: указатели действительны на время вызова блока.
        let result = match unsafe { error.as_ref() } {
            Some(error) => Err(LaunchError::Failed(error.localizedDescription().to_string())),
            None if app.is_null() => Err(LaunchError::Failed("клиент не запустился".into())),
            None => Ok(()),
        };
        if let Some(done) = done.lock().unwrap().take() {
            done(result);
        }
    });
    let urls = NSArray::from_retained_slice(&[file]);
    workspace.openURLs_withApplicationAtURL_configuration_completionHandler(
        &urls,
        &application,
        &configuration,
        Some(&handler),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_extension_and_missing_files() {
        assert!(!is_launchable_file(Path::new("/nonexistent/a.rdp")));
        assert!(!is_launchable_file(Path::new("/etc/hosts")));
        assert!(!is_launchable_file(Path::new("/tmp")));
    }

    #[test]
    fn accepts_regular_rdp_file() {
        let dir = std::env::temp_dir().join(format!("typer-launcher-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("A.RDP");
        std::fs::write(&file, b"full address:s:x").unwrap();
        assert!(is_launchable_file(&file));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
