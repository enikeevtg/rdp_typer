//! Набор через `SendInput` и остановка по физическому вводу.
//!
//! Набор идёт в фоновом потоке: паузы — обычный sleep, остановка — флаг,
//! который проверяется перед каждым шагом. Физический ввод ловят низкоуровневые
//! хуки `WH_KEYBOARD_LL` и `WH_MOUSE_LL` на собственном потоке с циклом
//! сообщений (хук работает на потоке, который его поставил, и обязан
//! отвечать быстро: callback только ставит флаг).
//!
//! Текст — события `KEYEVENTF_UNICODE` по кодовым единицам UTF-16 (символы вне
//! BMP — суррогатной парой), Enter, Tab и Shift — настоящие клавиши.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use typer_core::TypingStep;
use typer_core::typing::make;
use typer_platform::{
    Callback, StopReason, TypingError, TypingHandle, TypingOutcome, TypingProgress, TypingRequest, Typist,
};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU,
    VK_RETURN, VK_RWIN, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSLLHOOKSTRUCT,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_XBUTTONDOWN,
};

use crate::elevation;
use crate::msgloop;
use crate::win::{self, EXTRA_INFO, lock};

/// Не больше 20 единиц UTF-16 за один вызов `SendInput`, как на macOS.
const MAX_UNITS: usize = 20;
/// Ожидание отпускания модификаторов сочетания.
const MODIFIER_TIMEOUT: Duration = Duration::from_secs(3);

// ---------- чистая логика ----------

/// Шаги набора: готовые шаги учётных данных или текст по правилам чата.
fn plan_steps(request: &TypingRequest) -> Vec<TypingStep> {
    match &request.credential_steps {
        Some(steps) => steps.clone(),
        None => make(&request.text, &request.settings),
    }
}

/// Порции единиц UTF-16: не больше `MAX_UNITS`, суррогатная пара не рвётся.
fn unit_chunks(text: &str) -> Vec<Vec<u16>> {
    let mut chunks: Vec<Vec<u16>> = Vec::new();
    let mut current: Vec<u16> = Vec::new();
    let mut buffer = [0u16; 2];
    for ch in text.chars() {
        let units = ch.encode_utf16(&mut buffer);
        if current.len() + units.len() > MAX_UNITS {
            chunks.push(std::mem::take(&mut current));
        }
        current.extend_from_slice(units);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn is_modifier(vk: u32) -> bool {
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
        .iter()
        .any(|m| u32::from(m.0) == vk)
        // Левые и правые варианты: VK_LSHIFT..VK_RMENU.
        || (0xA0..=0xA5).contains(&vk)
}

/// Причина остановки физической клавишей; `None` — событие игнорируется.
/// Отпускание — не повод: после сочетания пользователь отпускает клавиши
/// уже во время набора. `own` — событие с нашей меткой.
fn key_stop_reason(message: u32, vk: u32, own: bool) -> Option<StopReason> {
    if own {
        return None;
    }
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN => Some(if is_modifier(vk) {
            StopReason::UserModifier
        } else {
            StopReason::UserKey
        }),
        _ => None,
    }
}

fn mouse_stop_reason(message: u32, own: bool) -> Option<StopReason> {
    if own {
        return None;
    }
    matches!(
        message,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
    )
    .then_some(StopReason::MouseClick)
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

/// Флаг остановки: ставится из хуков и ручки, читается в потоке набора.
struct StopFlag {
    set: AtomicBool,
    reason: Mutex<Option<StopReason>>,
}

impl StopFlag {
    fn new() -> Self {
        Self {
            set: AtomicBool::new(false),
            reason: Mutex::new(None),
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
}

// ---------- отправка событий ----------

fn key_event(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: EXTRA_INFO,
            },
        },
    }
}

fn scan_of(vk: VIRTUAL_KEY) -> u16 {
    // SAFETY: чистая функция без указателей.
    let scan = unsafe { MapVirtualKeyW(u32::from(vk.0), MAPVK_VK_TO_VSC) };
    u16::try_from(scan).unwrap_or(0)
}

/// Отправляет события одним вызовом; `Err` — принято не всё.
fn send(events: &[INPUT]) -> Result<(), TypingError> {
    if events.is_empty() {
        return Ok(());
    }
    let size = i32::try_from(size_of::<INPUT>()).expect("размер INPUT помещается в i32");
    // SAFETY: срез живёт на время вызова, `size` — размер `INPUT`.
    let sent = unsafe { SendInput(events, size) };
    if usize::try_from(sent).is_ok_and(|n| n == events.len()) {
        return Ok(());
    }
    let error = windows::core::Error::from_thread();
    Err(TypingError::Other(format!(
        "SendInput принял {sent} из {} событий: {error}",
        events.len()
    )))
}

fn sleep_ms(ms: u32) {
    if ms > 0 {
        thread::sleep(Duration::from_millis(u64::from(ms)));
    }
}

/// Нажатия всех единиц подряд (старшая и младшая половины суррогата — по
/// порядку), удержание, затем отпускания. Отпускания уходят всегда, чтобы
/// клавиша не «залипла», даже если нажатия принялись не все.
fn send_units(units: &[u16], hold_ms: u32) -> Result<(), TypingError> {
    let make = |flags| -> Vec<INPUT> {
        units
            .iter()
            .map(|&unit| key_event(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | flags))
            .collect()
    };
    let downs = send(&make(KEYBD_EVENT_FLAGS(0)));
    sleep_ms(hold_ms);
    let ups = send(&make(KEYEVENTF_KEYUP));
    downs.and(ups)
}

/// Настоящая клавиша, при `shift` — внутри Shift.
fn press_key(vk: VIRTUAL_KEY, shift: bool, hold_ms: u32) -> Result<(), TypingError> {
    let (scan, shift_scan) = (scan_of(vk), scan_of(VK_SHIFT));
    let mut result = Ok(());
    if shift {
        result = send(&[key_event(VK_SHIFT, shift_scan, KEYBD_EVENT_FLAGS(0))]);
    }
    let down = send(&[key_event(vk, scan, KEYBD_EVENT_FLAGS(0))]);
    sleep_ms(hold_ms);
    let up = send(&[key_event(vk, scan, KEYEVENTF_KEYUP)]);
    if shift {
        let _ = send(&[key_event(VK_SHIFT, shift_scan, KEYEVENTF_KEYUP)]);
    }
    result.and(down).and(up)
}

fn any_modifier_down() -> bool {
    [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|vk| {
        // SAFETY: чистая функция без указателей. Старший бит (знак) — «нажата».
        unsafe { GetAsyncKeyState(i32::from(vk.0)) < 0 }
    })
}

/// Ждёт, пока пользователь отпустит модификаторы сочетания (до таймаута):
/// иначе первые символы уйдут как Ctrl+Alt+Shift+буква.
fn wait_modifiers_released() {
    let deadline = Instant::now() + MODIFIER_TIMEOUT;
    while any_modifier_down() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    thread::sleep(Duration::from_millis(50));
}

// ---------- слежение за физическим вводом ----------

/// Флаг идущего набора для callback'ов хуков: у них нет пользовательских
/// данных, а набор в приложении один.
static ACTIVE: Mutex<Option<Arc<StopFlag>>> = Mutex::new(None);

fn report(reason: StopReason) {
    if let Some(flag) = lock(&ACTIVE).as_ref() {
        flag.set(reason);
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if u32::try_from(code).is_ok_and(|c| c == HC_ACTION) {
        // SAFETY: при `HC_ACTION` `lparam` указывает на живую `KBDLLHOOKSTRUCT`.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let own = info.flags.contains(LLKHF_INJECTED) && info.dwExtraInfo == EXTRA_INFO;
        if let Some(reason) = key_stop_reason(u32::try_from(wparam.0).unwrap_or(0), info.vkCode, own) {
            report(reason);
        }
    }
    // SAFETY: передаём то же событие дальше по цепочке.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if u32::try_from(code).is_ok_and(|c| c == HC_ACTION) {
        // SAFETY: при `HC_ACTION` `lparam` указывает на живую `MSLLHOOKSTRUCT`.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let own = info.flags & LLMHF_INJECTED != 0 && info.dwExtraInfo == EXTRA_INFO;
        if let Some(reason) = mouse_stop_reason(u32::try_from(wparam.0).unwrap_or(0), own) {
            report(reason);
        }
    }
    // SAFETY: передаём то же событие дальше по цепочке.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Поток с хуками; `stop` снимает хуки и ждёт завершения потока.
struct Watcher {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    /// `None` — хуки не встали: набор идёт без остановки по вводу.
    fn start(flag: &Arc<StopFlag>) -> Option<Self> {
        *lock(&ACTIVE) = Some(Arc::clone(flag));
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = thread::Builder::new()
            .name("typer-stop-watcher".into())
            .spawn(move || watch(&tx))
            .ok();
        let ready = thread.as_ref().and_then(|_| rx.recv().ok().flatten());
        match (thread, ready) {
            (Some(thread), Some(thread_id)) => Some(Self {
                thread_id,
                thread: Some(thread),
            }),
            (thread, _) => {
                if let Some(thread) = thread {
                    let _ = thread.join();
                }
                *lock(&ACTIVE) = None;
                None
            }
        }
    }

    fn stop(mut self) {
        msgloop::post_quit(self.thread_id);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        *lock(&ACTIVE) = None;
    }
}

/// Тело потока слежения: ставит хуки, крутит сообщения, снимает хуки.
fn watch(ready: &std::sync::mpsc::Sender<Option<u32>>) {
    let thread_id = msgloop::ensure_queue();
    // Низкоуровневым хукам модуль не нужен, но передаётся дескриптор своего.
    // SAFETY: запрос дескриптора своего модуля.
    let module = unsafe { GetModuleHandleW(None) }
        .ok()
        .map(|m| windows::Win32::Foundation::HINSTANCE(m.0));
    // SAFETY: callback'и соответствуют HOOKPROC и живут всё время работы процесса.
    let keyboard = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0) };
    // SAFETY: см. выше.
    let mouse = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0) };
    let installed = keyboard.is_ok() && mouse.is_ok();
    let _ = ready.send(installed.then_some(thread_id));
    if installed {
        msgloop::run(|_| {});
    }
    for hook in [keyboard, mouse].into_iter().flatten() {
        unhook(hook);
    }
}

fn unhook(hook: HHOOK) {
    // SAFETY: хук поставлен этим потоком и снимается один раз.
    let _ = unsafe { UnhookWindowsHookEx(hook) };
}

// ---------- набор ----------

type Slot = Arc<Mutex<Option<Arc<StopFlag>>>>;

pub struct WinTypist {
    /// Флаг идущего набора; `Some` — набор идёт.
    current: Slot,
}

impl std::fmt::Debug for WinTypist {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinTypist").finish_non_exhaustive()
    }
}

impl Default for WinTypist {
    fn default() -> Self {
        Self::new()
    }
}

impl WinTypist {
    pub fn new() -> Self {
        Self {
            current: Arc::new(Mutex::new(None)),
        }
    }
}

fn fail(done: Callback<TypingOutcome>, error: TypingError) -> TypingHandle {
    done(TypingOutcome::Failed(error));
    TypingHandle::inert()
}

impl Typist for WinTypist {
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
        let mut current = lock(&self.current);
        if current.is_some() {
            drop(current);
            return fail(done, TypingError::AlreadyTyping);
        }
        let steps = plan_steps(&request);
        if steps.is_empty() {
            drop(current);
            done(TypingOutcome::Finished);
            return TypingHandle::inert();
        }
        // UIPI: в окно администратора ввод молча не дойдёт — говорим об этом сразу.
        let target = request
            .target_process
            .or_else(|| win::foreground().map(win::process_id));
        let Some(target) = target.filter(|&pid| pid != 0) else {
            drop(current);
            return fail(done, TypingError::ClientNotFrontmost);
        };
        if elevation::input_blocked_for(target) {
            drop(current);
            return fail(done, TypingError::TargetElevated);
        }
        *current = Some(Arc::clone(&flag));
        drop(current);

        let handle_flag = Arc::clone(&flag);
        let handle = TypingHandle::new(move || handle_flag.set(StopReason::StopRequested));
        let job = Job { request, steps, flag };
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
}

impl Job {
    /// Окно целевого процесса впереди и проверка модели проходит.
    fn has_focus(&self) -> bool {
        let Some(check) = self.request.verify_focus.as_ref() else {
            return true;
        };
        let process_ok = self
            .request
            .target_process
            .is_none_or(|pid| win::foreground().map(win::process_id) == Some(pid));
        process_ok && check()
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

    /// Текст порциями; `false` — набор прервали между порциями или отправка не удалась.
    fn type_text(&self, text: &str, error: &mut Option<TypingError>) -> bool {
        let hold = self.request.settings.hold_ms;
        for (index, chunk) in unit_chunks(text).iter().enumerate() {
            if index != 0 && !self.can_type() {
                return false;
            }
            if let Err(e) = send_units(chunk, hold) {
                *error = Some(e);
                return false;
            }
        }
        true
    }

    fn run(&self, progress: &Arc<dyn Fn(TypingProgress) + Send + Sync>) -> TypingOutcome {
        let total = self.steps.len();
        let settings = &self.request.settings;
        progress(TypingProgress { typed: 0, total });

        if self.request.wait_for_modifier_release {
            wait_modifiers_released();
        }
        // Слежение — после ожидания модификаторов: пока пользователь отпускает
        // сочетание, их нажатия не должны останавливать набор (отпускания и так
        // игнорируются, но так надёжнее при залипшем повторе).
        let watcher = Watcher::start(&self.flag);

        let mut typed = 0;
        let mut shown = 0;
        let mut error = None;
        for step in &self.steps {
            if !self.can_type() {
                break;
            }
            let sent = match step {
                TypingStep::Text(text) => self.type_text(text, &mut error),
                TypingStep::Return { shift } => press_key(VK_RETURN, *shift, settings.hold_ms)
                    .map_err(|e| error = Some(e))
                    .is_ok(),
                TypingStep::Tab => press_key(VK_TAB, false, settings.hold_ms)
                    .map_err(|e| error = Some(e))
                    .is_ok(),
            };
            if !sent {
                break;
            }
            typed += 1;
            let now = percent(typed, total);
            if now != shown {
                shown = now;
                progress(TypingProgress { typed, total });
            }
            sleep_ms(settings.delay_ms);
        }
        if let Some(watcher) = watcher {
            watcher.stop();
        }
        match error {
            Some(error) => TypingOutcome::Failed(error),
            None => outcome(typed, total, self.flag.reason()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use typer_core::{ChatSettings, Newline, RdpClient};

    fn client() -> RdpClient {
        RdpClient::defaults_for(typer_core::Platform::Windows).remove(0)
    }

    #[test]
    fn steps_follow_settings_or_credentials() {
        let settings = ChatSettings {
            newline: Newline::ShiftEnter,
            ..ChatSettings::default()
        };
        let request = TypingRequest::new("a\nb", settings, client());
        assert_eq!(
            plan_steps(&request),
            vec![
                TypingStep::Text("a".into()),
                TypingStep::Return { shift: true },
                TypingStep::Text("b".into())
            ]
        );
        let mut request = request;
        request.credential_steps = Some(vec![TypingStep::Tab]);
        assert_eq!(plan_steps(&request), vec![TypingStep::Tab]);
    }

    #[test]
    fn surrogate_pairs_are_not_split() {
        // 11 эмодзи = 22 единицы: порции по 20 не должны рвать пару.
        let text = "😀".repeat(11);
        let chunks = unit_chunks(&text);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), 20);
        assert_eq!(chunks[1].len(), 2);
        let all: Vec<u16> = chunks.concat();
        assert_eq!(String::from_utf16(&all).unwrap(), text);
        assert_eq!(unit_chunks("").len(), 0);
        assert_eq!(unit_chunks("Привет"), vec!["Привет".encode_utf16().collect::<Vec<_>>()]);
    }

    #[test]
    fn own_events_are_ignored() {
        assert_eq!(key_stop_reason(WM_KEYDOWN, u32::from(b'A'), true), None);
        assert_eq!(mouse_stop_reason(WM_LBUTTONDOWN, true), None);
    }

    #[test]
    fn physical_events_stop() {
        assert_eq!(
            key_stop_reason(WM_KEYDOWN, u32::from(b'A'), false),
            Some(StopReason::UserKey)
        );
        assert_eq!(
            key_stop_reason(WM_SYSKEYDOWN, u32::from(VK_MENU.0), false),
            Some(StopReason::UserModifier)
        );
        // Левый Shift приходит как VK_LSHIFT.
        assert_eq!(key_stop_reason(WM_KEYDOWN, 0xA0, false), Some(StopReason::UserModifier));
        // Отпускание клавиши — не повод.
        assert_eq!(key_stop_reason(0x0101, u32::from(b'A'), false), None);
        assert_eq!(mouse_stop_reason(WM_RBUTTONDOWN, false), Some(StopReason::MouseClick));
        // Движение и колесо мыши — не клик.
        assert_eq!(mouse_stop_reason(0x0200, false), None);
        assert_eq!(mouse_stop_reason(0x020A, false), None);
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
        assert_eq!(flag.reason(), Some(StopReason::FocusLost));
    }

    #[test]
    fn percent_steps() {
        assert_eq!(percent(1, 4), 25);
        assert_eq!(percent(0, 0), 100);
    }
}
