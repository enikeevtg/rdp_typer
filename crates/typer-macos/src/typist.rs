//! Набор Unicode через CGEvent и остановка по физическому вводу (агент B).
//! Перенос `UnicodeTypist.swift`. Набор идёт в фоновом потоке: паузы — обычный
//! sleep, остановка — флаг, который проверяется перед каждым шагом. Физический
//! ввод ловит listen-only `CGEventTap` на собственном потоке с `CFRunLoop`.

use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use objc2_core_foundation::{CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource, kCFRunLoopCommonModes};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventTapOptions,
    CGEventTapPlacement, CGEventTapProxy, CGEventType,
};
use typer_core::TypingStep;
use typer_core::typing::make;
use typer_platform::{
    Callback, KeyboardMode, KeyboardModeKind, StopReason, TypingError, TypingHandle, TypingOutcome, TypingProgress,
    TypingRequest, Typist,
};

/// Метка своих событий (`eventSourceUserData`), "RDPT": по ней остановка
/// отличает синтетические нажатия от физических.
const EVENT_MARKER: i64 = 0x5244_5054;
const KEY_RETURN: u16 = 36;
const KEY_TAB: u16 = 48;
const KEY_SHIFT: u16 = 56;
/// Shift с битом левой клавиши (NX_DEVICELSHIFTKEYMASK), как у физической клавиатуры.
const SHIFT_FLAGS: u64 = CGEventFlags::MaskShift.0 | 0x02;
/// Не больше 20 единиц UTF-16 за событие.
const MAX_UNITS: usize = 20;
/// Ожидание отпускания модификаторов сочетания.
const MODIFIER_TIMEOUT: Duration = Duration::from_secs(3);
/// Пока события переключения режима (их шлёт `KeyboardMode`, без нашей метки)
/// доходят до tap, остановка по вводу не срабатывает.
const MODE_SWITCH_GRACE: Duration = Duration::from_millis(250);

fn modifier_mask() -> u64 {
    CGEventFlags::MaskCommand.0
        | CGEventFlags::MaskControl.0
        | CGEventFlags::MaskAlternate.0
        | CGEventFlags::MaskShift.0
}

// ---------- чистая логика ----------

/// Шаги набора: готовые шаги учётных данных или текст по правилам чата.
fn plan_steps(request: &TypingRequest) -> Vec<TypingStep> {
    match &request.credential_steps {
        Some(steps) => steps.clone(),
        None => make(&request.text, &request.settings),
    }
}

/// Нужно ли включать Unicode на время набора: только если просили, у клиента
/// есть режимы и сейчас Scancode (Unicode или не прочитался — не трогать).
fn needs_unicode_switch(request: &TypingRequest, current: Option<KeyboardModeKind>) -> bool {
    request.switch_keyboard_mode && request.client.has_keyboard_modes && current == Some(KeyboardModeKind::Scancode)
}

/// Возвращать Scancode безопасно только в исходном окне.
fn should_restore(switched: bool, has_focus: bool) -> bool {
    switched && has_focus
}

/// Причина остановки физическим вводом; `None` — событие игнорируется.
/// Отпускание модификатора — не повод: после сочетания пользователь отпускает
/// клавиши уже во время набора.
fn stop_reason_for_event(kind: CGEventType, flags: u64, marker: i64) -> Option<StopReason> {
    if marker == EVENT_MARKER {
        return None;
    }
    match kind {
        CGEventType::KeyDown => Some(StopReason::UserKey),
        CGEventType::FlagsChanged => (flags & modifier_mask() != 0).then_some(StopReason::UserModifier),
        CGEventType::LeftMouseDown | CGEventType::RightMouseDown | CGEventType::OtherMouseDown => {
            Some(StopReason::MouseClick)
        }
        _ => None,
    }
}

/// Итог по числу набранных шагов и причине остановки.
fn outcome(typed: usize, total: usize, reason: Option<StopReason>) -> TypingOutcome {
    match reason {
        Some(reason) if typed < total => TypingOutcome::Stopped { typed, reason },
        _ => TypingOutcome::Finished,
    }
}

fn percent(typed: usize, total: usize) -> usize {
    (typed * 100).checked_div(total).unwrap_or(100)
}

/// Флаг остановки: ставится из tap/ручки, читается в потоке набора.
struct StopFlag {
    set: AtomicBool,
    reason: Mutex<Option<StopReason>>,
    base: Instant,
    /// Миллисекунды от `base`, до которых события игнорируются; `u64::MAX` — пока идёт переключение.
    grace_until: AtomicU64,
}

impl StopFlag {
    fn new() -> Self {
        Self {
            set: AtomicBool::new(false),
            reason: Mutex::new(None),
            base: Instant::now(),
            grace_until: AtomicU64::new(0),
        }
    }

    /// Первая причина остаётся.
    fn set(&self, reason: StopReason) {
        let mut slot = lock(&self.reason);
        if slot.is_none() {
            *slot = Some(reason);
            self.set.store(true, Ordering::SeqCst);
        }
    }

    fn is_set(&self) -> bool {
        self.set.load(Ordering::SeqCst)
    }

    fn reason(&self) -> Option<StopReason> {
        *lock(&self.reason)
    }

    fn millis(&self) -> u64 {
        u64::try_from(self.base.elapsed().as_millis()).unwrap_or(u64::MAX - 1)
    }

    fn suspend_input_stop(&self) {
        self.grace_until.store(u64::MAX, Ordering::SeqCst);
    }

    fn resume_input_stop(&self) {
        self.grace_until.store(
            self.millis() + u64::try_from(MODE_SWITCH_GRACE.as_millis()).unwrap_or(0),
            Ordering::SeqCst,
        );
    }

    fn in_grace(&self) -> bool {
        self.millis() < self.grace_until.load(Ordering::SeqCst)
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

// ---------- отправка событий ----------

/// Источник с `Private` — своё состояние модификаторов, физическая клавиатура
/// в него не попадает.
struct Poster {
    source: CFRetained<CGEventSource>,
}

impl Poster {
    fn new() -> Option<Self> {
        let source = CGEventSource::new(CGEventSourceStateID::Private)?;
        CGEventSource::set_user_data(Some(&source), EVENT_MARKER);
        Some(Self { source })
    }

    fn event(&self, key: u16, down: bool) -> Option<CFRetained<CGEvent>> {
        CGEvent::new_keyboard_event(Some(&self.source), key, down)
    }

    fn post(event: &CGEvent) {
        // Метка и в самом событии: источник её не всегда переносит.
        CGEvent::set_integer_value_field(Some(event), CGEventField::EventSourceUserData, EVENT_MARKER);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(event));
    }

    fn key(&self, key: u16, down: bool, flags: u64) {
        if let Some(event) = self.event(key, down) {
            CGEvent::set_flags(Some(&event), CGEventFlags(flags));
            Self::post(&event);
        }
    }

    /// Модификатор — событием flagsChanged, как от клавиатуры; `flags` —
    /// состояние после события.
    fn modifier(&self, key: u16, down: bool, flags: u64) {
        if let Some(event) = self.event(key, down) {
            CGEvent::set_type(Some(&event), CGEventType::FlagsChanged);
            CGEvent::set_flags(Some(&event), CGEventFlags(flags));
            Self::post(&event);
        }
    }

    fn tap(&self, key: u16, flags: u64, hold_ms: u32) {
        self.key(key, true, flags);
        sleep_ms(hold_ms);
        self.key(key, false, flags);
    }

    /// Unicode-строка в событии с кодом клавиши 0; длинную графему режем.
    /// `false` — набор прервали между частями.
    fn unicode(&self, text: &str, hold_ms: u32, mut can_continue: impl FnMut() -> bool) -> bool {
        let units: Vec<u16> = text.encode_utf16().collect();
        for (i, chunk) in units.chunks(MAX_UNITS).enumerate() {
            if i != 0 && !can_continue() {
                return false;
            }
            for down in [true, false] {
                if let Some(event) = self.event(0, down) {
                    CGEvent::set_flags(Some(&event), CGEventFlags(0));
                    // SAFETY: указатель и длина берутся из одного живого среза.
                    unsafe { CGEvent::keyboard_set_unicode_string(Some(&event), chunk.len() as _, chunk.as_ptr()) };
                    Self::post(&event);
                }
                if down {
                    sleep_ms(hold_ms);
                }
            }
        }
        true
    }

    /// ⇧Enter: Shift отдельными событиями flagsChanged вокруг Return.
    fn shift_return(&self, hold_ms: u32) {
        self.modifier(KEY_SHIFT, true, SHIFT_FLAGS);
        self.tap(KEY_RETURN, SHIFT_FLAGS, hold_ms);
        self.modifier(KEY_SHIFT, false, 0);
    }
}

fn sleep_ms(ms: u32) {
    if ms > 0 {
        thread::sleep(Duration::from_millis(u64::from(ms)));
    }
}

/// Ждёт, пока пользователь отпустит модификаторы сочетания (до таймаута):
/// иначе первые символы уйдут как ⌃⌥⌘+буква.
fn wait_modifiers_released() {
    let deadline = Instant::now() + MODIFIER_TIMEOUT;
    while CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState).0 & modifier_mask() != 0
        && Instant::now() < deadline
    {
        thread::sleep(Duration::from_millis(10));
    }
    thread::sleep(Duration::from_millis(50));
}

// ---------- слежение за физическим вводом ----------

/// Контекст callback'а tap: живёт, пока жив поток слежения.
struct TapContext {
    flag: Arc<StopFlag>,
    /// Для повторного включения tap, если система его отключила.
    port: AtomicPtr<CFMachPort>,
}

unsafe extern "C-unwind" fn tap_callback(
    _proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    user_info: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: `user_info` — `TapContext`, пережитый потоком слежения; `event` действителен в callback'е.
    let (ctx, event_ref) = unsafe { (&*user_info.cast::<TapContext>(), event.as_ref()) };
    if kind == CGEventType::TapDisabledByTimeout || kind == CGEventType::TapDisabledByUserInput {
        let port = ctx.port.load(Ordering::SeqCst);
        if !port.is_null() {
            // SAFETY: порт жив до конца потока слежения.
            CGEvent::tap_enable(unsafe { &*port }, true);
        }
    } else {
        let marker = CGEvent::integer_value_field(Some(event_ref), CGEventField::EventSourceUserData);
        let flags = CGEvent::flags(Some(event_ref)).0;
        if let Some(reason) = stop_reason_for_event(kind, flags, marker)
            && !ctx.flag.in_grace()
        {
            ctx.flag.set(reason);
        }
    }
    event.as_ptr()
}

/// Ссылка на run loop потока слежения; `CFRunLoopStop` потокобезопасен.
struct RunLoopHandle(CFRetained<CFRunLoop>);

// SAFETY: CFRunLoop допускает `CFRunLoopStop` и `CFRunLoopWakeUp` с любого потока.
unsafe impl Send for RunLoopHandle {}

struct StopWatcher {
    run_loop: RunLoopHandle,
    thread: Option<JoinHandle<()>>,
}

impl StopWatcher {
    /// `None` — tap не создался (нет «Мониторинга ввода»): набор идёт без остановки по вводу.
    fn start(flag: &Arc<StopFlag>) -> Option<Self> {
        let (tx, rx) = std::sync::mpsc::channel();
        let flag = Arc::clone(flag);
        let thread = thread::Builder::new()
            .name("typer-stop-watcher".into())
            .spawn(move || watch(flag, &tx))
            .ok()?;
        if let Ok(Some(run_loop)) = rx.recv() {
            Some(Self {
                run_loop,
                thread: Some(thread),
            })
        } else {
            let _ = thread.join();
            None
        }
    }

    fn stop(mut self) {
        self.run_loop.0.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn event_mask() -> u64 {
    [
        CGEventType::KeyDown,
        CGEventType::FlagsChanged,
        CGEventType::LeftMouseDown,
        CGEventType::RightMouseDown,
        CGEventType::OtherMouseDown,
    ]
    .iter()
    .fold(0, |mask, kind| mask | 1u64 << kind.0)
}

/// Тело потока слежения: tap → источник run loop → `CFRunLoopRun`.
fn watch(flag: Arc<StopFlag>, ready: &std::sync::mpsc::Sender<Option<RunLoopHandle>>) {
    let ctx = Box::new(TapContext {
        flag,
        port: AtomicPtr::new(ptr::null_mut()),
    });
    let ctx_ptr = ptr::from_ref::<TapContext>(&ctx).cast_mut().cast::<c_void>();
    // SAFETY: callback соответствует CGEventTapCallBack; `ctx` живёт дольше tap (удаляется после выхода из цикла).
    let tap = unsafe {
        CGEvent::tap_create(
            CGEventTapLocation::SessionEventTap,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::ListenOnly,
            event_mask(),
            Some(tap_callback),
            ctx_ptr,
        )
    };
    let source: Option<CFRetained<CFRunLoopSource>> = tap
        .as_ref()
        .and_then(|tap| CFMachPort::new_run_loop_source(None, Some(tap), 0));
    let (Some(tap), Some(source), Some(run_loop)) = (tap, source, CFRunLoop::current()) else {
        let _ = ready.send(None);
        return;
    };
    ctx.port.store(CFRetained::as_ptr(&tap).as_ptr(), Ordering::SeqCst);
    // SAFETY: режим-константа CoreFoundation.
    run_loop.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
    CGEvent::tap_enable(&tap, true);
    let _ = ready.send(Some(RunLoopHandle(run_loop.clone())));
    CFRunLoop::run();
    CGEvent::tap_enable(&tap, false);
    run_loop.remove_source(Some(&source), unsafe { kCFRunLoopCommonModes });
    drop(tap);
    drop(ctx);
}

// ---------- набор ----------

type Slot = Arc<Mutex<Option<Arc<StopFlag>>>>;

pub struct MacTypist {
    keyboard_mode: Arc<dyn KeyboardMode>,
    /// Флаг идущего набора; `Some` — набор идёт.
    current: Slot,
}

impl MacTypist {
    pub fn new(keyboard_mode: Arc<dyn KeyboardMode>) -> Self {
        Self {
            keyboard_mode,
            current: Arc::new(Mutex::new(None)),
        }
    }
}

fn fail(done: Callback<TypingOutcome>, error: TypingError) -> TypingHandle {
    done(TypingOutcome::Failed(error));
    TypingHandle::inert()
}

impl Typist for MacTypist {
    fn is_typing(&self) -> bool {
        lock(&self.current).is_some()
    }

    fn start(
        &self,
        request: TypingRequest,
        progress: Arc<dyn Fn(TypingProgress) + Send + Sync>,
        done: Callback<TypingOutcome>,
    ) -> TypingHandle {
        let flag = Arc::new(StopFlag::new());
        {
            let mut current = lock(&self.current);
            if current.is_some() {
                drop(current);
                return fail(done, TypingError::AlreadyTyping);
            }
            if !objc2_core_graphics::CGPreflightPostEventAccess() {
                drop(current);
                return fail(done, TypingError::PermissionDenied);
            }
            let steps = plan_steps(&request);
            if steps.is_empty() {
                drop(current);
                done(TypingOutcome::Finished);
                return TypingHandle::inert();
            }
            *current = Some(Arc::clone(&flag));
            drop(current);

            let handle_flag = Arc::clone(&flag);
            let handle = TypingHandle::new(move || handle_flag.set(StopReason::StopRequested));
            let job = Job {
                request,
                steps,
                flag,
                keyboard_mode: Arc::clone(&self.keyboard_mode),
            };
            let slot = Arc::clone(&self.current);
            let spawned = thread::Builder::new().name("typer-typing".into()).spawn({
                let slot = Arc::clone(&slot);
                move || {
                    let result = job.run(&progress);
                    let mut current = lock(&slot);
                    if current.as_ref().is_some_and(|f| Arc::ptr_eq(f, &job.flag)) {
                        *current = None;
                    }
                    drop(current);
                    done(result);
                }
            });
            if spawned.is_err() {
                *lock(&slot) = None;
            }
            handle
        }
    }

    fn stop(&self) {
        if let Some(flag) = lock(&self.current).as_ref() {
            flag.set(StopReason::StopRequested);
        }
    }
}

struct Job {
    request: TypingRequest,
    steps: Vec<TypingStep>,
    flag: Arc<StopFlag>,
    keyboard_mode: Arc<dyn KeyboardMode>,
}

impl Job {
    fn has_focus(&self) -> bool {
        self.request.verify_focus.as_ref().is_none_or(|check| check())
    }

    fn can_type(&self) -> bool {
        if self.flag.is_set() {
            return false;
        }
        if !self.has_focus() {
            self.flag.set(StopReason::FocusLost);
            return false;
        }
        !self.flag.is_set()
    }

    /// Переключение режима: события без нашей метки не должны остановить набор.
    fn set_mode(&self, mode: KeyboardModeKind) -> bool {
        self.flag.suspend_input_stop();
        let ok = self.keyboard_mode.set(&self.request.client, mode).is_ok();
        self.flag.resume_input_stop();
        ok
    }

    fn run(&self, progress: &Arc<dyn Fn(TypingProgress) + Send + Sync>) -> TypingOutcome {
        let Some(poster) = Poster::new() else {
            return TypingOutcome::Failed(TypingError::EventCreationFailed);
        };
        let total = self.steps.len();
        let settings = &self.request.settings;
        // Исходный режим — из меню клиента; Scancode — включить Unicode на время набора.
        let switch = needs_unicode_switch(&self.request, self.keyboard_mode.current(&self.request.client));
        progress(TypingProgress { typed: 0, total });

        if self.request.wait_for_modifier_release {
            wait_modifiers_released();
        }
        // Слежение — после ожидания модификаторов: пока пользователь отпускает
        // сочетание по одной клавише, flagsChanged ещё несёт модификаторы.
        let watcher = StopWatcher::start(&self.flag);

        let switched = switch && self.can_type();
        if switched && !self.set_mode(KeyboardModeKind::Unicode) {
            if let Some(w) = watcher {
                w.stop();
            }
            return TypingOutcome::Failed(TypingError::KeyboardModeFailed);
        }

        let mut typed = 0;
        let mut shown = 0;
        'steps: for step in &self.steps {
            if !self.can_type() {
                break;
            }
            match step {
                TypingStep::Text(text) => {
                    if !poster.unicode(text, settings.hold_ms, || self.can_type()) {
                        break 'steps;
                    }
                }
                TypingStep::Return { shift: true } => poster.shift_return(settings.hold_ms),
                TypingStep::Return { shift: false } => poster.tap(KEY_RETURN, 0, settings.hold_ms),
                TypingStep::Tab => poster.tap(KEY_TAB, 0, settings.hold_ms),
            }
            typed += 1;
            let now = percent(typed, total);
            if now != shown {
                shown = now;
                progress(TypingProgress { typed, total });
            }
            sleep_ms(settings.delay_ms);
        }
        if let Some(w) = watcher {
            w.stop();
        }
        // Возврат режима безопасен только в исходном окне.
        if should_restore(switched, self.has_focus()) {
            self.set_mode(KeyboardModeKind::Scancode);
        }
        outcome(typed, total, self.flag.reason())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use typer_core::{ChatSettings, Newline, RdpClient};

    fn client(modes: bool) -> RdpClient {
        let mut c = RdpClient::windows_app();
        c.has_keyboard_modes = modes;
        c
    }

    fn request(modes: bool, switch: bool) -> TypingRequest {
        let mut r = TypingRequest::new("a", ChatSettings::default(), client(modes));
        r.switch_keyboard_mode = switch;
        r
    }

    #[test]
    fn steps_follow_settings_or_credentials() {
        let settings = ChatSettings {
            newline: Newline::ShiftEnter,
            ..ChatSettings::default()
        };
        let r = TypingRequest::new("a\nb", settings, client(true));
        assert_eq!(
            plan_steps(&r),
            vec![
                TypingStep::Text("a".into()),
                TypingStep::Return { shift: true },
                TypingStep::Text("b".into())
            ]
        );
        let mut r = r;
        r.credential_steps = Some(vec![TypingStep::Tab]);
        assert_eq!(plan_steps(&r), vec![TypingStep::Tab]);
    }

    #[test]
    fn switch_only_from_scancode() {
        let sc = Some(KeyboardModeKind::Scancode);
        assert!(needs_unicode_switch(&request(true, true), sc));
        assert!(!needs_unicode_switch(
            &request(true, true),
            Some(KeyboardModeKind::Unicode)
        ));
        assert!(!needs_unicode_switch(&request(true, true), None));
        assert!(!needs_unicode_switch(&request(true, false), sc));
        assert!(!needs_unicode_switch(&request(false, true), sc));
    }

    #[test]
    fn restore_needs_switch_and_focus() {
        assert!(should_restore(true, true));
        assert!(!should_restore(true, false));
        assert!(!should_restore(false, true));
    }

    #[test]
    fn own_events_are_ignored() {
        assert_eq!(stop_reason_for_event(CGEventType::KeyDown, 0, EVENT_MARKER), None);
        assert_eq!(stop_reason_for_event(CGEventType::LeftMouseDown, 0, EVENT_MARKER), None);
    }

    #[test]
    fn physical_events_stop() {
        let cmd = CGEventFlags::MaskCommand.0;
        assert_eq!(
            stop_reason_for_event(CGEventType::KeyDown, 0, 0),
            Some(StopReason::UserKey)
        );
        assert_eq!(
            stop_reason_for_event(CGEventType::FlagsChanged, cmd, 0),
            Some(StopReason::UserModifier)
        );
        assert_eq!(stop_reason_for_event(CGEventType::FlagsChanged, 0, 0), None);
        assert_eq!(
            stop_reason_for_event(CGEventType::RightMouseDown, 0, 0),
            Some(StopReason::MouseClick)
        );
        assert_eq!(stop_reason_for_event(CGEventType::MouseMoved, 0, 0), None);
    }

    #[test]
    fn outcome_depends_on_progress() {
        assert_eq!(outcome(3, 3, None), TypingOutcome::Finished);
        assert_eq!(outcome(3, 3, Some(StopReason::UserKey)), TypingOutcome::Finished);
        assert_eq!(
            outcome(1, 3, Some(StopReason::FocusLost)),
            TypingOutcome::Stopped {
                typed: 1,
                reason: StopReason::FocusLost
            }
        );
    }

    #[test]
    fn first_stop_reason_wins() {
        let flag = StopFlag::new();
        assert!(!flag.is_set());
        flag.set(StopReason::FocusLost);
        flag.set(StopReason::UserKey);
        assert!(flag.is_set());
        assert_eq!(flag.reason(), Some(StopReason::FocusLost));
    }

    #[test]
    fn grace_window() {
        let flag = StopFlag::new();
        assert!(!flag.in_grace());
        flag.suspend_input_stop();
        assert!(flag.in_grace());
        flag.resume_input_stop();
        assert!(flag.in_grace());
    }

    #[test]
    fn percent_steps() {
        assert_eq!(percent(1, 4), 25);
        assert_eq!(percent(0, 0), 100);
    }
}
