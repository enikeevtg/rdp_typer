//! Глобальные сочетания через `RegisterHotKey`.
//!
//! Сочетание привязано к потоку, который его зарегистрировал, и приходит ему
//! сообщением `WM_HOTKEY`. Поэтому у службы свой поток с циклом сообщений,
//! а `register` отправляет ему команду и ждёт ответа.

use std::collections::BTreeSet;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use typer_core::{HotKey, HotKeyAction, HotKeyBindings, Modifier};
use typer_platform::{HotKeyError, HotKeys};
use windows::Win32::Foundation::ERROR_HOTKEY_ALREADY_REGISTERED;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::WM_HOTKEY;

use crate::msgloop::{self, WM_WAKE};
use crate::win::lock;

type Handler = Arc<dyn Fn(HotKeyAction) + Send + Sync>;
type Errors = Vec<(HotKeyAction, HotKeyError)>;

/// Таблица имён клавиш 0.2.0 → виртуальные коды Windows (`VK_*`).
/// Имена — те же, что в `typer-store::keycodes`.
pub fn virtual_key(name: &str) -> Option<u32> {
    let bytes = name.as_bytes();
    if let [letter] = bytes
        && letter.is_ascii_uppercase()
    {
        return Some(u32::from(*letter));
    }
    if let [digit] = bytes
        && digit.is_ascii_digit()
    {
        return Some(u32::from(*digit));
    }
    if let Some(number) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok())
        && (1..=20).contains(&number)
    {
        return Some(0x6F + number);
    }
    if let Some(digit) = name.strip_prefix("Numpad").and_then(|n| n.parse::<u32>().ok())
        && digit <= 9
    {
        return Some(0x60 + digit);
    }
    Some(match name {
        "Backspace" => 0x08,
        "Tab" => 0x09,
        // Основной Enter; Enter цифрового блока у RegisterHotKey не отличается.
        "Enter" | "NumpadEnter" => 0x0D,
        "Escape" => 0x1B,
        "Space" => 0x20,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "End" => 0x23,
        "Home" => 0x24,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "Delete" => 0x2E,
        "Help" => 0x2F,
        "NumpadMultiply" => 0x6A,
        "NumpadAdd" => 0x6B,
        "NumpadComma" | "NumpadDecimal" => 0x6E,
        "NumpadSubtract" => 0x6D,
        "NumpadDivide" => 0x6F,
        "Semicolon" => 0xBA,
        "Equal" => 0xBB,
        "Comma" => 0xBC,
        "Minus" => 0xBD,
        "Period" => 0xBE,
        "Slash" => 0xBF,
        "Grave" => 0xC0,
        "LeftBracket" => 0xDB,
        "Backslash" => 0xDC,
        "RightBracket" => 0xDD,
        "Quote" => 0xDE,
        "IntlBackslash" => 0xE2,
        _ => return None,
    })
}

pub fn modifiers(set: &BTreeSet<Modifier>) -> HOT_KEY_MODIFIERS {
    let mut mask = MOD_NOREPEAT;
    for modifier in set {
        mask |= match modifier {
            Modifier::Ctrl => MOD_CONTROL,
            Modifier::Alt => MOD_ALT,
            Modifier::Shift => MOD_SHIFT,
            Modifier::Super => MOD_WIN,
        };
    }
    mask
}

/// Идентификаторы сочетаний — номера действий с единицы (0 для `RegisterHotKey` допустим, но неудобен).
fn action_id(index: usize) -> i32 {
    i32::try_from(index + 1).unwrap_or(1)
}

fn action_of(id: usize) -> Option<HotKeyAction> {
    id.checked_sub(1)
        .and_then(|index| HotKeyAction::ALL.get(index).copied())
}

fn register_one(id: i32, key: &HotKey) -> Result<(), HotKeyError> {
    let vk = virtual_key(&key.key).ok_or_else(|| HotKeyError::UnknownKey(key.key.clone()))?;
    // SAFETY: окно не задано — сочетание привязано к текущему потоку (потоку цикла).
    unsafe { RegisterHotKey(None, id, modifiers(&key.modifiers), vk) }.map_err(|error| {
        if error.code() == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() {
            HotKeyError::Occupied
        } else {
            HotKeyError::Failed(error.message())
        }
    })
}

/// Команда потоку сочетаний.
struct Command {
    bindings: HotKeyBindings,
    handler: Handler,
    reply: Sender<Errors>,
}

struct Worker {
    thread_id: u32,
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn start() -> Option<Self> {
        let (commands, inbox) = channel::<Command>();
        let (ready_tx, ready_rx) = channel();
        let thread = thread::Builder::new()
            .name("typer-hotkeys".into())
            .spawn(move || {
                let _ = ready_tx.send(msgloop::ensure_queue());
                serve(&inbox);
            })
            .ok()?;
        let thread_id = ready_rx.recv().ok()?;
        Some(Self {
            thread_id,
            commands,
            thread: Some(thread),
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        msgloop::post_quit(self.thread_id);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Тело потока: принимает команды (по `WM_WAKE`) и сообщения `WM_HOTKEY`.
fn serve(inbox: &std::sync::mpsc::Receiver<Command>) {
    let mut handler: Option<Handler> = None;
    let mut registered: Vec<i32> = Vec::new();
    msgloop::run(|msg| match msg.message {
        WM_HOTKEY => {
            if let (Some(handler), Some(action)) = (handler.as_ref(), action_of(msg.wParam.0)) {
                handler(action);
            }
        }
        WM_WAKE => {
            while let Ok(command) = inbox.try_recv() {
                for id in registered.drain(..) {
                    // SAFETY: идентификатор зарегистрирован этим потоком.
                    let _ = unsafe { UnregisterHotKey(None, id) };
                }
                let errors = register_all(&command.bindings, &mut registered);
                handler = Some(command.handler);
                let _ = command.reply.send(errors);
            }
        }
        _ => {}
    });
    for id in registered {
        // SAFETY: см. выше.
        let _ = unsafe { UnregisterHotKey(None, id) };
    }
}

fn register_all(bindings: &HotKeyBindings, registered: &mut Vec<i32>) -> Errors {
    let mut errors = Vec::new();
    let mut used: Vec<&HotKey> = Vec::new();
    for (index, action) in HotKeyAction::ALL.into_iter().enumerate() {
        let key = bindings.get(action);
        if used.contains(&key) {
            errors.push((
                action,
                HotKeyError::Failed("совпадает с другим сочетанием приложения".into()),
            ));
            continue;
        }
        let id = action_id(index);
        match register_one(id, key) {
            Ok(()) => {
                registered.push(id);
                used.push(key);
            }
            Err(error) => errors.push((action, error)),
        }
    }
    errors
}

#[derive(Default)]
pub struct WinHotKeys {
    worker: Mutex<Option<Worker>>,
}

impl std::fmt::Debug for WinHotKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinHotKeys").finish_non_exhaustive()
    }
}

impl WinHotKeys {
    pub fn new() -> Self {
        Self::default()
    }
}

impl HotKeys for WinHotKeys {
    fn register(&self, bindings: &HotKeyBindings, handler: Handler) -> Errors {
        let mut slot = lock(&self.worker);
        if slot.is_none() {
            *slot = Worker::start();
        }
        let Some(worker) = slot.as_ref() else {
            return HotKeyAction::ALL
                .into_iter()
                .map(|a| (a, HotKeyError::Failed("не удалось запустить поток сочетаний".into())))
                .collect();
        };
        let (reply, answer) = channel();
        let command = Command {
            bindings: bindings.clone(),
            handler,
            reply,
        };
        if worker.commands.send(command).is_err() {
            return Vec::new();
        }
        msgloop::post(worker.thread_id, WM_WAKE);
        // Ответ приходит за миллисекунды; таймаут — страховка от зависания.
        answer.recv_timeout(Duration::from_secs(5)).unwrap_or_else(|_| {
            HotKeyAction::ALL
                .into_iter()
                .map(|a| (a, HotKeyError::Failed("поток сочетаний не ответил".into())))
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_map_to_virtual_keys() {
        assert_eq!(virtual_key("V"), Some(0x56));
        assert_eq!(virtual_key("0"), Some(0x30));
        assert_eq!(virtual_key("F1"), Some(0x70));
        assert_eq!(virtual_key("F12"), Some(0x7B));
        assert_eq!(virtual_key("F20"), Some(0x83));
        assert_eq!(virtual_key("F21"), None);
        assert_eq!(virtual_key("Numpad0"), Some(0x60));
        assert_eq!(virtual_key("Numpad9"), Some(0x69));
        assert_eq!(virtual_key("Enter"), Some(0x0D));
        assert_eq!(virtual_key("Minus"), Some(0xBD));
        assert_eq!(virtual_key("v"), None);
        assert_eq!(virtual_key("Nope"), None);
        assert_eq!(virtual_key(""), None);
    }

    #[test]
    fn modifiers_map_to_mask() {
        let set: BTreeSet<Modifier> = [Modifier::Ctrl, Modifier::Alt, Modifier::Shift].into_iter().collect();
        let mask = modifiers(&set);
        assert!(mask.contains(MOD_CONTROL) && mask.contains(MOD_ALT) && mask.contains(MOD_SHIFT));
        assert!(!mask.contains(MOD_WIN));
        assert!(mask.contains(MOD_NOREPEAT));
    }

    #[test]
    fn action_ids_roundtrip() {
        for (index, action) in HotKeyAction::ALL.into_iter().enumerate() {
            assert_eq!(action_of(usize::try_from(action_id(index)).unwrap()), Some(action));
        }
        assert_eq!(action_of(0), None);
        assert_eq!(action_of(99), None);
    }

    #[test]
    fn default_bindings_have_known_keys() {
        let defaults = HotKeyBindings::defaults_for(typer_core::Platform::Windows);
        for action in HotKeyAction::ALL {
            assert!(virtual_key(&defaults.get(action).key).is_some());
        }
    }
}
