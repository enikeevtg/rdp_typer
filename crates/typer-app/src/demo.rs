//! Режим `--demo`: фейковый бэкенд и временная папка данных с файлами 0.1.0.
//!
//! Настоящая папка данных не трогается. Файлы фикстур вшиты в бинарь, поэтому
//! при запуске проходит и миграция 0.1.0 → 0.2.0.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use gpui::{App, Entity, WindowHandle};
use gpui_component::Root;
use tempfile::TempDir;
use typer_core::{SessionWindow, WINDOWS_APP_CLIENT_ID, WindowRef};
use typer_platform::fakes::Fakes;
use typer_platform::{TypingOutcome, Typist as _};

use crate::host::ModelHost;
use crate::launch::{DEMO_OPEN_ENV, DemoOpen, Launch};
use crate::ui::{dialogs, settings};
use crate::windows;

const FIXTURES: [(&str, &[u8]); 3] = [
    (
        "chats.json",
        include_bytes!("../../typer-store/tests/fixtures/0.1.0/chats.json"),
    ),
    (
        "settings.json",
        include_bytes!("../../typer-store/tests/fixtures/0.1.0/settings.json"),
    ),
    (
        "credentials.json",
        include_bytes!("../../typer-store/tests/fixtures/0.1.0/credentials.json"),
    ),
];
const KEY_HEX: &str = include_str!("../../typer-store/tests/fixtures/0.1.0/key.hex");

/// Заголовки сессий, которые считаются открытыми (совпадают с чатами фикстуры).
const OPEN_SESSIONS: [&str; 2] = ["Сервер 1", "Сервер 2"];
/// Шагов в «наборе» фейкового набирающего и пауза между ними.
const DEMO_TYPING_STEPS: usize = 12;
const DEMO_TYPING_PAUSE: Duration = Duration::from_millis(250);

/// Собирает демо: временная папка, фейки, окна сессий, имитация набора.
pub fn prepare() -> Launch {
    let dir = TempDir::with_prefix("rdp-typer-demo-").expect("временная папка");
    for (name, bytes) in FIXTURES {
        std::fs::write(dir.path().join(name), bytes).expect("запись фикстуры");
    }

    let fakes = Fakes::new();
    if let Some(key) = parse_key(KEY_HEX) {
        fakes.secret_keys.set_key(Some(key));
    }
    let sessions = OPEN_SESSIONS
        .iter()
        .zip(1u64..)
        .map(|(title, id)| SessionWindow::new(WINDOWS_APP_CLIENT_ID, *title, Some(WindowRef(id))))
        .collect();
    fakes.windows.open(sessions);
    spawn_typing_driver(&fakes);

    Launch {
        backend: fakes.backend.clone(),
        directory: dir.path().to_path_buf(),
        temp: Some(dir),
    }
}

/// Фейковый набор сам не завершается: двигаем прогресс и завершаем, чтобы
/// экраны видели полосу хода и итог.
fn spawn_typing_driver(fakes: &Fakes) {
    let typist = Arc::clone(&fakes.typist);
    thread::spawn(move || {
        let mut done = 0;
        loop {
            thread::sleep(DEMO_TYPING_PAUSE);
            if !typist.is_typing() {
                done = 0;
                continue;
            }
            typist.report(done, DEMO_TYPING_STEPS);
            if done >= DEMO_TYPING_STEPS {
                typist.finish(TypingOutcome::Finished);
                done = 0;
            } else {
                done += 1;
            }
        }
    });
}

/// Поверхность из `RDP_TYPER_DEMO_OPEN`, если она задана и распознана.
pub fn requested_surface() -> Option<DemoOpen> {
    std::env::var(DEMO_OPEN_ENV).ok().as_deref().and_then(DemoOpen::parse)
}

/// Открывает поверхность поверх главного окна демо для проверки глазами.
pub fn open_surface(open: DemoOpen, host: &Entity<ModelHost>, main: WindowHandle<Root>, cx: &mut App) {
    if open == DemoOpen::Settings {
        windows::open_settings(host, cx).detach();
        return;
    }
    // Чат с открытым окном сессии и историей: «Сервер 1» из фикстуры.
    let chat = host
        .read(cx)
        .model()
        .rows()
        .iter()
        .find(|row| row.session.is_some() && !row.chat.messages.is_empty())
        .map(|row| (row.id(), row.chat.messages.iter().map(|m| m.id).collect::<Vec<_>>()));
    let Some((chat_id, messages)) = chat else { return };
    host.update(cx, |host, cx| {
        host.act(cx, |model| {
            model.select(Some(chat_id));
            match open {
                DemoOpen::Pinned => {
                    for id in messages.iter().take(2) {
                        model.set_message_pinned(true, *id, chat_id);
                    }
                }
                DemoOpen::Confirm => {
                    let threshold = model.settings().confirm_threshold;
                    model.set_draft(
                        &"Пример длинного текста для подтверждения. ".repeat(threshold / 20 + 1),
                        chat_id,
                    );
                    model.send(chat_id, false);
                }
                DemoOpen::Settings | DemoOpen::ChatSettings => {}
            }
        });
    });
    let host = host.clone();
    let _ = main.update(cx, |_, window, cx| match open {
        DemoOpen::ChatSettings => settings::open_chat_settings(&host, chat_id, window, cx),
        DemoOpen::Pinned => {
            let on_jump: dialogs::JumpToMessage = std::rc::Rc::new(|_, _, _| {});
            dialogs::open_pinned_list(&host, chat_id, on_jump, window, cx);
        }
        DemoOpen::Settings | DemoOpen::Confirm => {}
    });
}

fn parse_key(hex: &str) -> Option<[u8; 32]> {
    let hex = hex.trim();
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut key = [0u8; 32];
    for (byte, pair) in key.iter_mut().zip(hex.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_key_parses() {
        assert!(parse_key(KEY_HEX).is_some());
        assert!(parse_key("zz").is_none());
    }

    #[test]
    fn demo_seeds_fixture_files() {
        let launch = prepare();
        for (name, _) in FIXTURES {
            assert!(launch.directory.join(name).is_file());
        }
    }
}
