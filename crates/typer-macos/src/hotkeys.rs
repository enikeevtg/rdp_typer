//! Глобальные сочетания через Carbon `RegisterEventHotKey` (агент B).
//! Перенос `CarbonHotKeyService.swift`: перехватывается ровно зарегистрированная
//! комбинация, работает и при полноэкранном клиенте.

use std::collections::{BTreeSet, HashMap};
use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Mutex, MutexGuard};

use typer_core::{HotKey, HotKeyAction, HotKeyBindings, Modifier};
use typer_platform::{HotKeyError, HotKeys};

type OsStatus = i32;
type EventRef = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

type EventHandlerProc = extern "C" fn(*mut c_void, EventRef, *mut c_void) -> OsStatus;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: *mut c_void,
        options: u32,
        out_ref: *mut *mut c_void,
    ) -> OsStatus;
    fn UnregisterEventHotKey(hot_key: *mut c_void) -> OsStatus;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: EventHandlerProc,
        count: usize,
        types: *const EventTypeSpec,
        user_data: *mut c_void,
        out_ref: *mut *mut c_void,
    ) -> OsStatus;
    fn GetEventParameter(
        event: EventRef,
        name: u32,
        desired_type: u32,
        actual_type: *mut u32,
        size: usize,
        actual_size: *mut usize,
        data: *mut c_void,
    ) -> OsStatus;
}

/// Подпись своих сочетаний ("RDPT").
const SIGNATURE: u32 = 0x5244_5054;
const EVENT_CLASS_KEYBOARD: u32 = 0x6B65_7962; // 'keyb'
const EVENT_HOT_KEY_PRESSED: u32 = 5;
const EVENT_PARAM_DIRECT_OBJECT: u32 = 0x2D2D_2D2D; // '----'
const TYPE_EVENT_HOT_KEY_ID: u32 = 0x686B_6964; // 'hkid'
const NO_ERR: OsStatus = 0;
const EVENT_NOT_HANDLED_ERR: OsStatus = -9874;
const EVENT_HOT_KEY_EXISTS_ERR: OsStatus = -9878;
const EVENT_HOT_KEY_INVALID_ERR: OsStatus = -9879;

const CMD_KEY: u32 = 0x100;
const SHIFT_KEY: u32 = 0x200;
const OPTION_KEY: u32 = 0x800;
const CONTROL_KEY: u32 = 0x1000;

/// Имена клавиш 0.2.0 → коды `kVK_*` (обратная таблица к `typer-store::keycodes`).
const KEY_CODES: &[(&str, u32)] = &[
    ("A", 0x00),
    ("S", 0x01),
    ("D", 0x02),
    ("F", 0x03),
    ("H", 0x04),
    ("G", 0x05),
    ("Z", 0x06),
    ("X", 0x07),
    ("C", 0x08),
    ("V", 0x09),
    ("IntlBackslash", 0x0A),
    ("B", 0x0B),
    ("Q", 0x0C),
    ("W", 0x0D),
    ("E", 0x0E),
    ("R", 0x0F),
    ("Y", 0x10),
    ("T", 0x11),
    ("1", 0x12),
    ("2", 0x13),
    ("3", 0x14),
    ("4", 0x15),
    ("6", 0x16),
    ("5", 0x17),
    ("Equal", 0x18),
    ("9", 0x19),
    ("7", 0x1A),
    ("Minus", 0x1B),
    ("8", 0x1C),
    ("0", 0x1D),
    ("RightBracket", 0x1E),
    ("O", 0x1F),
    ("U", 0x20),
    ("LeftBracket", 0x21),
    ("I", 0x22),
    ("P", 0x23),
    ("Enter", 0x24),
    ("L", 0x25),
    ("J", 0x26),
    ("Quote", 0x27),
    ("K", 0x28),
    ("Semicolon", 0x29),
    ("Backslash", 0x2A),
    ("Comma", 0x2B),
    ("Slash", 0x2C),
    ("N", 0x2D),
    ("M", 0x2E),
    ("Period", 0x2F),
    ("Tab", 0x30),
    ("Space", 0x31),
    ("Grave", 0x32),
    ("Backspace", 0x33),
    ("Escape", 0x35),
    ("F17", 0x40),
    ("NumpadDecimal", 0x41),
    ("NumpadMultiply", 0x43),
    ("NumpadAdd", 0x45),
    ("NumpadClear", 0x47),
    ("NumpadDivide", 0x4B),
    ("NumpadEnter", 0x4C),
    ("NumpadSubtract", 0x4E),
    ("F18", 0x4F),
    ("F19", 0x50),
    ("NumpadEqual", 0x51),
    ("Numpad0", 0x52),
    ("Numpad1", 0x53),
    ("Numpad2", 0x54),
    ("Numpad3", 0x55),
    ("Numpad4", 0x56),
    ("Numpad5", 0x57),
    ("Numpad6", 0x58),
    ("Numpad7", 0x59),
    ("F20", 0x5A),
    ("Numpad8", 0x5B),
    ("Numpad9", 0x5C),
    ("IntlYen", 0x5D),
    ("IntlRo", 0x5E),
    ("NumpadComma", 0x5F),
    ("F5", 0x60),
    ("F6", 0x61),
    ("F7", 0x62),
    ("F3", 0x63),
    ("F8", 0x64),
    ("F9", 0x65),
    ("F11", 0x67),
    ("F13", 0x69),
    ("F16", 0x6A),
    ("F14", 0x6B),
    ("F10", 0x6D),
    ("F12", 0x6F),
    ("F15", 0x71),
    ("Help", 0x72),
    ("Home", 0x73),
    ("PageUp", 0x74),
    ("Delete", 0x75),
    ("F4", 0x76),
    ("End", 0x77),
    ("F2", 0x78),
    ("PageDown", 0x79),
    ("F1", 0x7A),
    ("Left", 0x7B),
    ("Right", 0x7C),
    ("Down", 0x7D),
    ("Up", 0x7E),
];

/// Код `kVK_*` по имени клавиши; регистр не важен.
pub fn key_code(name: &str) -> Option<u32> {
    KEY_CODES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|&(_, c)| c)
}

/// Маска модификаторов Carbon; `alt` — ⌥, `super` — ⌘.
pub fn carbon_modifiers(modifiers: &BTreeSet<Modifier>) -> u32 {
    modifiers.iter().fold(0, |mask, m| {
        mask | match m {
            Modifier::Ctrl => CONTROL_KEY,
            Modifier::Alt => OPTION_KEY,
            Modifier::Shift => SHIFT_KEY,
            Modifier::Super => CMD_KEY,
        }
    })
}

/// Ошибка Carbon → ошибка действия.
fn map_status(status: OsStatus) -> HotKeyError {
    match status {
        EVENT_HOT_KEY_EXISTS_ERR => HotKeyError::Occupied,
        EVENT_HOT_KEY_INVALID_ERR => HotKeyError::Failed("недопустимое сочетание".into()),
        other => HotKeyError::Failed(format!("ошибка Carbon {other}")),
    }
}

/// Идентификатор Carbon действия: с единицы, по порядку `HotKeyAction::ALL`.
fn action_id(index: usize) -> u32 {
    u32::try_from(index + 1).unwrap_or(u32::MAX)
}

/// Ключ Carbon (`EventHotKeyRef`) для снятия регистрации.
struct HotKeyRef(*mut c_void);

// SAFETY: ссылка — непрозрачный указатель, используется только для UnregisterEventHotKey.
unsafe impl Send for HotKeyRef {}

#[derive(Default)]
struct State {
    refs: Vec<HotKeyRef>,
    actions: HashMap<u32, HotKeyAction>,
    handler: Option<Arc<dyn Fn(HotKeyAction) + Send + Sync>>,
    handler_installed: bool,
}

struct Inner {
    state: Mutex<State>,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn fire(&self, id: u32) {
        let (action, handler) = {
            let state = self.lock();
            (state.actions.get(&id).copied(), state.handler.clone())
        };
        if let (Some(action), Some(handler)) = (action, handler) {
            handler(action);
        }
    }
}

/// Обработчик Carbon: вызывается на главном потоке, пока работает NSApp.
extern "C" fn on_hot_key(_call: *mut c_void, event: EventRef, user_data: *mut c_void) -> OsStatus {
    if event.is_null() || user_data.is_null() {
        return EVENT_NOT_HANDLED_ERR;
    }
    let mut id = EventHotKeyId::default();
    // SAFETY: `event` дан Carbon; буфер — `EventHotKeyId` ожидаемого размера.
    let status = unsafe {
        GetEventParameter(
            event,
            EVENT_PARAM_DIRECT_OBJECT,
            TYPE_EVENT_HOT_KEY_ID,
            ptr::null_mut(),
            size_of::<EventHotKeyId>(),
            ptr::null_mut(),
            (&raw mut id).cast(),
        )
    };
    if status != NO_ERR || id.signature != SIGNATURE {
        return EVENT_NOT_HANDLED_ERR;
    }
    // SAFETY: `user_data` — `Arc::into_raw` из `register`, живёт до конца процесса.
    let inner = unsafe { &*user_data.cast::<Inner>() };
    inner.fire(id.id);
    NO_ERR
}

#[derive(Clone)]
pub struct MacHotKeys {
    inner: Arc<Inner>,
}

impl MacHotKeys {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State::default()),
            }),
        }
    }

    fn install_handler(&self, state: &mut State) -> Result<(), HotKeyError> {
        if state.handler_installed {
            return Ok(());
        }
        let spec = EventTypeSpec {
            event_class: EVENT_CLASS_KEYBOARD,
            event_kind: EVENT_HOT_KEY_PRESSED,
        };
        // Обработчик не снимается: ссылка на `Inner` намеренно утекает (одна на процесс),
        // поэтому указатель в Carbon всегда действителен.
        let user_data = Arc::into_raw(Arc::clone(&self.inner)).cast_mut().cast::<c_void>();
        let mut out = ptr::null_mut();
        // SAFETY: `spec` живёт на время вызова (Carbon копирует); `user_data` не освобождается.
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                on_hot_key,
                1,
                &raw const spec,
                user_data,
                &raw mut out,
            )
        };
        if status == NO_ERR {
            state.handler_installed = true;
            Ok(())
        } else {
            Err(map_status(status))
        }
    }

    fn register_one(id: u32, key: &HotKey) -> Result<HotKeyRef, HotKeyError> {
        let code = key_code(&key.key).ok_or_else(|| HotKeyError::UnknownKey(key.key.clone()))?;
        let mut out = ptr::null_mut();
        // SAFETY: `out` — действительный указатель на выходное значение.
        let status = unsafe {
            RegisterEventHotKey(
                code,
                carbon_modifiers(&key.modifiers),
                EventHotKeyId {
                    signature: SIGNATURE,
                    id,
                },
                GetApplicationEventTarget(),
                0,
                &raw mut out,
            )
        };
        if status == NO_ERR && !out.is_null() {
            Ok(HotKeyRef(out))
        } else {
            Err(map_status(status))
        }
    }
}

impl Default for MacHotKeys {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MacHotKeys {
    fn drop(&mut self) {
        for r in self.inner.lock().refs.drain(..) {
            // SAFETY: ссылка получена от RegisterEventHotKey и снимается один раз.
            unsafe { UnregisterEventHotKey(r.0) };
        }
    }
}

impl HotKeys for MacHotKeys {
    fn register(
        &self,
        bindings: &HotKeyBindings,
        handler: Arc<dyn Fn(HotKeyAction) + Send + Sync>,
    ) -> Vec<(HotKeyAction, HotKeyError)> {
        // Carbon принимает регистрацию только с главного потока: с другого
        // сочетания регистрируются, но не срабатывают.
        if objc2::MainThreadMarker::new().is_none() {
            let this = self.clone();
            let bindings = bindings.clone();
            let result = Arc::new(Mutex::new(Vec::new()));
            let out = Arc::clone(&result);
            dispatch2::DispatchQueue::main().exec_sync(move || {
                *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = this.register(&bindings, handler);
            });
            return std::mem::take(&mut *result.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        }
        let mut state = self.inner.lock();
        let install = self.install_handler(&mut state);
        for r in state.refs.drain(..) {
            // SAFETY: ссылка получена от RegisterEventHotKey и снимается один раз.
            unsafe { UnregisterEventHotKey(r.0) };
        }
        state.actions.clear();
        state.handler = Some(handler);
        if let Err(e) = install {
            return HotKeyAction::ALL.into_iter().map(|a| (a, e.clone())).collect();
        }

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
            match Self::register_one(id, key) {
                Ok(r) => {
                    state.refs.push(r);
                    state.actions.insert(id, action);
                    used.push(key);
                }
                Err(e) => errors.push((action, e)),
            }
        }
        errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_map_to_codes() {
        assert_eq!(key_code("V"), Some(0x09));
        assert_eq!(key_code("v"), Some(0x09));
        assert_eq!(key_code("Enter"), Some(0x24));
        assert_eq!(key_code("F5"), Some(0x60));
        assert_eq!(key_code("Minus"), Some(0x1B));
        assert_eq!(key_code("Nope"), None);
    }

    #[test]
    fn key_names_are_unique() {
        for (i, (n, c)) in KEY_CODES.iter().enumerate() {
            assert!(KEY_CODES[i + 1..].iter().all(|(n2, c2)| n != n2 && c != c2), "{n} {c}");
        }
    }

    #[test]
    fn modifiers_map_to_carbon_mask() {
        let all: BTreeSet<_> = [Modifier::Ctrl, Modifier::Alt, Modifier::Super].into_iter().collect();
        assert_eq!(carbon_modifiers(&all), 0x1000 | 0x800 | 0x100);
        let shift: BTreeSet<_> = [Modifier::Shift].into_iter().collect();
        assert_eq!(carbon_modifiers(&shift), 0x200);
        assert_eq!(carbon_modifiers(&BTreeSet::new()), 0);
    }

    #[test]
    fn statuses_map_to_errors() {
        assert_eq!(map_status(-9878), HotKeyError::Occupied);
        assert!(matches!(map_status(-9879), HotKeyError::Failed(_)));
        assert!(matches!(map_status(-50), HotKeyError::Failed(_)));
    }

    #[test]
    fn action_ids_start_at_one() {
        assert_eq!(action_id(0), 1);
        assert_eq!(action_id(1), 2);
    }
}
