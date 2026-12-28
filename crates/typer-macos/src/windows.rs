//! Окна сессий и режим клавиатуры клиента (агент A).
//! Перенос `AXWindowService.swift` и `KeyboardModeReader` из `UnicodeTypist.swift`.
//!
//! `AXWindows` отдаёт окна только текущего рабочего стола, а сессии обычно на
//! весь экран или на другом столе. Поэтому:
//!
//! * список сессий — заголовки из меню «Окно» клиента: там окна всех столов.
//!   Пункт выбирается только в раскрытом меню;
//! * окна запоминаются, пока клиент впереди: полученная однажды ссылка остаётся
//!   рабочей и поднимает окно с любого стола.
//!
//! Потоки. Состояние под мьютексом; долгие операции (подъём окна, выбор в меню)
//! идут на одном рабочем потоке блокирующим опросом, как `waitUntil` в Swift.
//! Там же таймеры: запоминание окон раз в секунду, меню раз в 2 с. Уведомления
//! `NSWorkspace` приходят на главном потоке и только ставят команду в очередь.
//! Чистая логика (разбор меню, фильтр служебных окон, совпадения заголовков,
//! проверка положения) вынесена в функции без Accessibility — их и проверяют тесты.

use std::collections::HashMap;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace,
    NSWorkspaceActiveSpaceDidChangeNotification, NSWorkspaceApplicationKey,
    NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidLaunchApplicationNotification,
    NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::{
    CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol, NSString};
use typer_core::CredentialSession;
use typer_platform::{
    AppInfo, Callback, KeyboardMode, KeyboardModeError, KeyboardModeKind, Notify, RdpClient, SessionWindow,
    WindowLookupError, WindowRef, WindowService,
};

use crate::ax::{self, Element, name};
use crate::devices;

// MARK: Чистая логика

/// Названия меню «Окно».
const MENU_TITLES: [&str; 2] = ["Window", "Окно"];

/// Пункт меню: заголовок, доступность и элемент (в тестах — любой маркер).
#[derive(Debug, Clone)]
pub struct MenuItem<E> {
    pub title: String,
    pub enabled: bool,
    pub element: E,
}

/// Заголовок без пробелов и переводов строк по краям.
pub fn normalized(title: &str) -> &str {
    title.trim()
}

/// Заголовок окна сессии: не пустой и не служебный.
pub fn is_session_title(title: &str, service_titles: &[String]) -> bool {
    let title = normalized(title);
    !title.is_empty() && !service_titles.iter().any(|s| normalized(s) == title)
}

/// Заголовки окон сессий: раздел окон (тот, где есть служебный заголовок
/// клиента или заголовок окна, известный по Accessibility; таких разделов может
/// быть несколько — у Windows App «Settings» бывает отдельным разделом в конце),
/// без служебных. Повторы важны при выборе пункта по заголовку.
///
/// `known_titles == None` — подтверждённых заголовков нет: тогда берётся
/// последний раздел с доступными пунктами, чтобы показать заголовки в списке,
/// но нажимать такой пункт нельзя (там могут быть команды).
///
/// Пример Windows App: Fill, Center, —, Move & Resize, Full Screen Tile, —,
/// Remove Window from Set, Minimize, Close, —, Exit Full Screen, Fit to
/// Window, —, Connection Center, arsan-win, tatenergo[, —, Settings].
pub fn session_items<E: Clone>(
    items: &[MenuItem<E>],
    service_titles: &[String],
    known_titles: Option<&[String]>,
) -> Vec<MenuItem<E>> {
    let service: Vec<&str> = service_titles.iter().map(|t| normalized(t)).collect();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for item in items {
        *counts.entry(normalized(&item.title)).or_default() += 1;
    }
    let mut anchors: Vec<&str> = service.clone();
    for title in known_titles.unwrap_or_default() {
        let title = normalized(title);
        if counts.get(title) == Some(&1) {
            anchors.push(title);
        }
    }
    let mut sections: Vec<Vec<&MenuItem<E>>> = vec![Vec::new()];
    for item in items {
        if normalized(&item.title).is_empty() {
            if sections.last().is_some_and(|s| !s.is_empty()) {
                sections.push(Vec::new());
            }
        } else if let Some(last) = sections.last_mut() {
            last.push(item);
        }
    }
    let mut chosen: Vec<&Vec<&MenuItem<E>>> = sections
        .iter()
        .filter(|s| s.iter().any(|i| anchors.contains(&normalized(&i.title))))
        .collect();
    if known_titles.is_none()
        && chosen.is_empty()
        && let Some(last) = sections.iter().rev().find(|s| s.iter().any(|i| i.enabled))
    {
        chosen = vec![last];
    }
    chosen
        .into_iter()
        .flatten()
        .filter(|i| !service.contains(&normalized(&i.title)))
        .map(|&i| i.clone())
        .collect()
}

/// Единственный пункт сессии с точным заголовком. Несколько — неоднозначно
/// (даже если один из них недоступен), ни одного — окно недоступно.
pub fn unique_item<E: Clone>(
    title: &str,
    items: &[MenuItem<E>],
    service_titles: &[String],
    known_titles: &[String],
) -> Result<MenuItem<E>, WindowLookupError> {
    let mut matches = session_items(items, service_titles, Some(known_titles))
        .into_iter()
        .filter(|i| i.title == title);
    let first = matches.next();
    if matches.next().is_some() {
        return Err(WindowLookupError::Ambiguous);
    }
    first.ok_or(WindowLookupError::Unavailable)
}

/// Единственный служебный пункт меню с одним из заголовков.
pub fn unique_service_item<E: Clone>(titles: &[&str], items: &[MenuItem<E>]) -> Result<MenuItem<E>, WindowLookupError> {
    let mut matches = items.iter().filter(|i| titles.contains(&i.title.as_str()));
    let first = matches.next();
    if matches.next().is_some() {
        return Err(WindowLookupError::Ambiguous);
    }
    first.cloned().ok_or(WindowLookupError::Unavailable)
}

/// Меню задаёт число окон с таким заголовком. Если запомненных окон больше,
/// берём последние найденные: старые ссылки могут пережить переподключение до
/// следующей проверки Accessibility.
pub fn sessions_titled(titles: &[String], client_id: &str, known: &[SessionWindow]) -> Vec<SessionWindow> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for title in titles {
        *counts.entry(title).or_default() += 1;
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut result = Vec::new();
    for title in titles {
        if seen.contains(&title.as_str()) {
            continue;
        }
        seen.push(title);
        let matching: Vec<&SessionWindow> = known.iter().filter(|w| &w.title == title).collect();
        if matching.is_empty() {
            result.push(SessionWindow::new(client_id, title.clone(), None));
        } else {
            let skip = matching.len().saturating_sub(counts[title.as_str()]);
            result.extend(matching[skip..].iter().map(|&w| w.clone()));
        }
    }
    result
}

/// Центр пункта меню для проверки на экране; `None` — размер нулевой.
pub fn menu_item_center(origin: (f64, f64), size: (f64, f64)) -> Option<(f32, f32)> {
    if size.0 <= 0.0 || size.1 <= 0.0 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    Some(((origin.0 + size.0 / 2.0) as f32, (origin.1 + size.1 / 2.0) as f32))
}

/// Название пункта режима клавиатуры (Unicode или Scancode).
pub fn is_mode_title(title: &str) -> bool {
    mode_from_title(title).is_some()
}

/// Режим по названию отмеченного пункта; Unicode проверяется первым.
pub fn mode_from_title(title: &str) -> Option<KeyboardModeKind> {
    let lower = title.to_lowercase();
    if lower.contains("unicode") {
        Some(KeyboardModeKind::Unicode)
    } else if lower.contains("scancode") {
        Some(KeyboardModeKind::Scancode)
    } else {
        None
    }
}

// MARK: Системные помощники (общие с `devices`)

/// Метка своих событий (`eventSourceUserData`, «RDPT»): по ней остановка набора
/// отличает синтетические нажатия от физических.
const EVENT_MARKER: i64 = 0x5244_5054;

/// Коды клавиш `kVK_ANSI_U` и `kVK_ANSI_K`.
const KEY_U: u16 = 32;
const KEY_K: u16 = 40;

/// Код клавиши сочетания ⌃⌘ режима клавиатуры: U — Unicode, K — Scancode.
pub(crate) fn mode_shortcut_key(mode: KeyboardModeKind) -> u16 {
    match mode {
        KeyboardModeKind::Unicode => KEY_U,
        KeyboardModeKind::Scancode => KEY_K,
    }
}

/// Шаг опроса, как 50 мс в `waitUntil`.
const POLL_STEP: Duration = Duration::from_millis(50);
const DEFAULT_WAIT: Duration = Duration::from_secs(2);

/// Ждёт условие с опросом; `Ok(false)` — не дождались.
pub(crate) fn wait_until<E>(timeout: Duration, mut condition: impl FnMut() -> Result<bool, E>) -> Result<bool, E> {
    let deadline = Instant::now() + timeout;
    loop {
        if condition()? {
            return Ok(true);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(false);
        }
        thread::sleep(POLL_STEP.min(deadline - now));
    }
}

pub(crate) fn running_pids(bundle_id: &str) -> Vec<i32> {
    let id = NSString::from_str(bundle_id);
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&id)
        .iter()
        .map(|app| app.processIdentifier())
        .collect()
}

/// Процесс и bundle ID приложения, которое сейчас впереди.
fn frontmost() -> Option<(i32, Option<String>)> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some((app.processIdentifier(), app.bundleIdentifier().map(|b| b.to_string())))
}

pub(crate) fn is_active(pid: i32) -> bool {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_some_and(|app| app.isActive())
}

/// Окно в фокусе приложения, которое активно.
pub(crate) fn is_focused(window: &Element, pid: i32) -> bool {
    is_active(pid) && Element::application(pid).element(name::FOCUSED_WINDOW).as_ref() == Some(window)
}

/// Активирует клиент: macOS переключает рабочий стол к его окну. Вызов уходит
/// на главный поток (`NSApp.yieldActivation` доступен только там).
pub(crate) fn activate(pid: i32) {
    dispatch2::DispatchQueue::main().exec_async(move || {
        let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else {
            return;
        };
        if let Some(mtm) = MainThreadMarker::new() {
            NSApplication::sharedApplication(mtm).yieldActivationToApplication(&app);
        }
        app.activateWithOptions(NSApplicationActivationOptions::empty());
    });
}

/// Счётчик смен рабочего стола. Растёт по уведомлению `NSWorkspace`.
static SPACE_REVISION: AtomicU64 = AtomicU64::new(0);

/// Наблюдатель уведомлений; живёт до конца процесса или до `Drop` службы окон.
struct Observer(Retained<ProtocolObject<dyn NSObjectProtocol>>);

// SAFETY: токен наблюдателя — потокобезопасный объект; `NSNotificationCenter`
// разрешает снимать наблюдателей с любого потока.
unsafe impl Send for Observer {}
// SAFETY: см. выше.
unsafe impl Sync for Observer {}

fn add_observer(name: &objc2_foundation::NSNotificationName, handler: impl Fn(&NSNotification) + 'static) -> Observer {
    let center: Retained<NSNotificationCenter> = NSWorkspace::sharedWorkspace().notificationCenter();
    let block = RcBlock::new(move |note: NonNull<NSNotification>| {
        // SAFETY: система передаёт валидное уведомление на время вызова блока.
        handler(unsafe { note.as_ref() });
    });
    // SAFETY: блок не захватывает ссылок; очередь не задана — вызов на потоке отправителя.
    Observer(unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) })
}

fn ensure_space_observer() {
    static SPACE_OBSERVER: OnceLock<Observer> = OnceLock::new();
    SPACE_OBSERVER.get_or_init(|| {
        // SAFETY: статическое имя уведомления из AppKit.
        let name = unsafe { NSWorkspaceActiveSpaceDidChangeNotification };
        add_observer(name, |_| {
            SPACE_REVISION.fetch_add(1, Ordering::SeqCst);
        })
    });
}

pub(crate) fn space_revision() -> u64 {
    ensure_space_observer();
    SPACE_REVISION.load(Ordering::SeqCst)
}

/// Есть ли у процесса окно слоя 0 на экране (текущий рабочий стол).
fn has_onscreen_window(pid: i32) -> bool {
    let options = CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(windows) = CGWindowListCopyWindowInfo(options, 0) else {
        return false;
    };
    let owner = CFString::from_static_str("kCGWindowOwnerPID");
    let layer = CFString::from_static_str("kCGWindowLayer");
    let number = |dict: &CFDictionary, key: &CFString| -> Option<i32> {
        // SAFETY: ключ — `CFString`; значение читается как `CFType` и проверяется на тип.
        let value = unsafe { dict.value(std::ptr::from_ref(key).cast()) };
        // SAFETY: непустой указатель из словаря действителен, пока жив словарь.
        let value = unsafe { value.cast::<CFType>().as_ref() }?;
        value.downcast_ref::<CFNumber>()?.as_i32()
    };
    // SAFETY: массив содержит словари; читаем как `CFType` и проверяем тип.
    let windows = unsafe { CFRetained::cast_unchecked::<objc2_core_foundation::CFArray<CFType>>(windows) };
    windows.to_vec().iter().any(|item| {
        item.downcast_ref::<CFDictionary>()
            .is_some_and(|d| number(d, &owner) == Some(pid) && number(d, &layer) == Some(0))
    })
}

/// Кнопка меню «Окно» и его раскрывающееся меню.
pub(crate) fn window_menu(pid: i32) -> Option<(Element, Element)> {
    let bar = Element::application(pid).element(name::MENU_BAR)?;
    let top = bar.children()?;
    let item = top
        .into_iter()
        .find(|e| e.title().is_some_and(|t| MENU_TITLES.contains(&t.as_str())))?;
    let menu = item.children()?.into_iter().next()?;
    Some((item, menu))
}

/// Пункты меню; `None` — меню не читается.
pub(crate) fn menu_items(menu: &Element) -> Option<Vec<MenuItem<Element>>> {
    Some(
        menu.children()?
            .into_iter()
            .map(|element| MenuItem {
                title: element.title().unwrap_or_default(),
                enabled: element.bool(name::ENABLED).unwrap_or(false),
                element,
            })
            .collect(),
    )
}

/// Закрытое меню тоже отдаёт AXChildren. Только проверка на экране подтверждает,
/// что пункт сейчас действительно раскрыт и доступен.
fn is_visible_menu_item(item: &Element) -> bool {
    let Some((origin, size)) = item.frame() else {
        return false;
    };
    let Some((x, y)) = menu_item_center((origin.x, origin.y), (size.width, size.height)) else {
        return false;
    };
    Element::at_position(x, y).is_some_and(|hit| &hit == item)
}

/// Отменяет раскрытое меню, если пункт не нажат до конца (`defer` в Swift).
struct CancelMenu {
    menu: Element,
    dismissed: bool,
}

impl Drop for CancelMenu {
    fn drop(&mut self) {
        if !self.dismissed {
            self.menu.perform(name::CANCEL_ACTION);
        }
    }
}

/// Активирует клиент перед выбором пункта окна.
pub(crate) fn activate_for_window_selection(pid: i32) -> Result<(), WindowLookupError> {
    if is_active(pid) {
        return Ok(());
    }
    let space_before = space_revision();
    let was_onscreen = has_onscreen_window(pid);
    activate(pid);
    if !wait_until::<()>(DEFAULT_WAIT, || Ok(is_active(pid))).unwrap_or(false) {
        return Err(WindowLookupError::FocusFailed);
    }
    // Клиент может стать активным ещё до смены рабочего стола. В таком случае
    // меню, открытое сразу после активации, может исчезнуть.
    if !was_onscreen {
        let _ = wait_until::<()>(Duration::from_secs(1), || {
            Ok(space_revision() != space_before || !is_active(pid))
        });
    }
    // Переход на другой стол происходит не при каждой активации. По таймауту всё
    // равно проверяем видимость пункта перед нажатием.
    if is_active(pid) {
        Ok(())
    } else {
        Err(WindowLookupError::FocusFailed)
    }
}

/// Выбирает пункт меню «Окно». `None` — меню не показало доступный пункт.
/// После нажатия пункта повторять выбор нельзя: ждём закрытия меню и запоминаем
/// конкретное окно.
pub(crate) fn pick_window(
    pid: i32,
    item_in_menu: &dyn Fn(&Element) -> Result<MenuItem<Element>, WindowLookupError>,
    matches_window: &dyn Fn(&Element) -> bool,
    focus_timeout: Duration,
) -> Result<Option<Element>, WindowLookupError> {
    if !is_active(pid) {
        return Err(WindowLookupError::FocusFailed);
    }
    let application = Element::application(pid);
    let (button, menu) = window_menu(pid).ok_or(WindowLookupError::Unavailable)?;
    item_in_menu(&menu)?;
    // AXPress верхнего пункта может ждать окончания отслеживания меню до
    // таймаута. Проверяем само открытое меню после возврата из AX.
    if !ax::is_ok_or_timeout(button.perform(name::PRESS_ACTION)) {
        return Err(WindowLookupError::Unavailable);
    }
    let mut cancel = CancelMenu { menu, dismissed: false };
    let mut target: Option<Element> = None;
    let ready = wait_until(DEFAULT_WAIT, || {
        if !is_active(pid) {
            return Err(WindowLookupError::FocusFailed);
        }
        let Some((_, current)) = window_menu(pid) else {
            return Ok(false);
        };
        cancel.menu = current;
        let item = match item_in_menu(&cancel.menu) {
            Ok(item) => item,
            Err(WindowLookupError::Unavailable) => return Ok(false),
            Err(e) => return Err(e),
        };
        if item.enabled && is_visible_menu_item(&item.element) {
            target = Some(item.element);
        }
        Ok(target.is_some())
    })?;
    let Some(target) = target.filter(|_| ready) else {
        return Ok(None);
    };
    if !ax::is_ok_or_timeout(target.perform(name::PRESS_ACTION)) {
        return Err(WindowLookupError::FocusFailed);
    }
    let mut target_window: Option<Element> = None;
    let done = wait_until(focus_timeout, || {
        if !is_active(pid) {
            return Err(WindowLookupError::FocusFailed);
        }
        if target_window.is_none()
            && let Some(focused) = application.element(name::FOCUSED_WINDOW)
            && matches_window(&focused)
        {
            target_window = Some(focused);
        }
        cancel.dismissed = !is_visible_menu_item(&target) && button.bool(name::SELECTED) != Some(true);
        Ok(cancel.dismissed && target_window.is_some())
    })?;
    if done {
        Ok(target_window)
    } else {
        Err(WindowLookupError::FocusFailed)
    }
}

/// Во время смены рабочего стола Windows App иногда возвращает фокус
/// предыдущему окну. В этом случае один раз поднимаем уже найденное окно.
fn settle_focus(window: &Element, pid: i32, previous: Option<&Element>) -> bool {
    thread::sleep(Duration::from_millis(400));
    if is_focused(window, pid) {
        return true;
    }
    if !previous.is_some_and(|p| is_focused(p, pid)) {
        return false;
    }
    window.set_bool(name::MAIN, true);
    window.perform(name::RAISE_ACTION);
    if !wait_until::<()>(DEFAULT_WAIT, || Ok(is_focused(window, pid))).unwrap_or(false) {
        return false;
    }
    thread::sleep(Duration::from_millis(400));
    is_focused(window, pid)
}

// MARK: Служба окон

/// Запомненное окно клиента.
struct Known {
    token: u64,
    pid: i32,
    client_id: String,
    title: String,
    element: Element,
}

#[derive(Default)]
struct State {
    clients: Vec<RdpClient>,
    known: Vec<Known>,
    connection_centers: HashMap<i32, Element>,
    /// Заголовки сессий из меню «Окно» по процессу клиента; нет ключа — меню не прочиталось.
    menus: HashMap<i32, Vec<String>>,
    next_token: u64,
    sessions: Vec<SessionWindow>,
    /// Список сессий изменился: владелец состояния сообщает об этом после снятия блокировки.
    dirty: bool,
}

impl State {
    fn client_of_bundle(&self, bundle_id: Option<&str>) -> Option<RdpClient> {
        let id = bundle_id?;
        self.clients.iter().find(|c| c.client_id == id).cloned()
    }

    fn is_connection_center(&mut self, element: &Element, pid: i32, client: &RdpClient) -> bool {
        if !client.is_windows_app() {
            return false;
        }
        if self.connection_centers.get(&pid) == Some(element) {
            return true;
        }
        if self.known.iter().any(|k| &k.element == element) {
            return false;
        }
        if !devices::is_connection_center(element) {
            return false;
        }
        self.connection_centers.insert(pid, element.clone());
        self.known.retain(|k| &k.element != element);
        true
    }

    /// Находит окно среди запомненных (сравнение ссылок — `CFEqual`) или
    /// запоминает; обновляет заголовок. Возвращает индекс.
    fn remember(&mut self, element: &Element, pid: i32, client: &RdpClient) -> usize {
        let title = element.title().unwrap_or_default();
        if let Some(i) = self.known.iter().position(|k| &k.element == element) {
            self.known[i].title.clone_from(&title);
            return i;
        }
        if is_session_title(&title, &client.service_window_titles)
            && self.known.iter().any(|k| k.pid == pid && k.title == title)
        {
            // Одноимённое окно могло закрыться между опросами. Перед публикацией
            // проверяем старые ссылки и читаем текущее меню.
            self.known.retain(|k| {
                if k.pid != pid || k.title != title {
                    return true;
                }
                k.element.read(name::TITLE).1 != ax::Error::InvalidUIElement
            });
            match read_session_titles(pid, client) {
                Some(titles) => {
                    self.menus.insert(pid, titles);
                }
                None => {
                    self.menus.remove(&pid);
                }
            }
        }
        self.next_token += 1;
        self.known.push(Known {
            token: self.next_token,
            pid,
            client_id: client.client_id.clone(),
            title,
            element: element.clone(),
        });
        self.known.len() - 1
    }

    /// Запоминает сфокусированное окно и окна текущего стола, если клиент впереди.
    fn remember_frontmost(&mut self) {
        let Some((pid, bundle)) = frontmost() else { return };
        let Some(client) = self.client_of_bundle(bundle.as_deref()) else {
            return;
        };
        let application = Element::application(pid);
        let mut windows = application.elements(name::WINDOWS).unwrap_or_default();
        if let Some(focused) = application.element(name::FOCUSED_WINDOW) {
            windows.push(focused);
        }
        for window in windows {
            if self.is_connection_center(&window, pid, &client) {
                continue;
            }
            self.remember(&window, pid, &client);
        }
        self.recompute();
    }

    /// Меню «Окно» всех запущенных клиентов и заголовки запомненных окон;
    /// закрытые окна выбрасываются.
    fn refresh(&mut self) {
        let mut running: HashMap<i32, RdpClient> = HashMap::new();
        for client in &self.clients {
            for pid in running_pids(&client.client_id) {
                running.insert(pid, client.clone());
            }
        }
        self.menus.clear();
        for (&pid, client) in &running {
            if let Some(titles) = read_session_titles(pid, client) {
                self.menus.insert(pid, titles);
            }
        }
        // Окно выбрасываем, только если ссылка больше не действует: клиент, не
        // ответивший вовремя, окна не закрыл. Его окна в этот раз пропускаем,
        // чтобы не ждать таймаута на каждом.
        let mut busy: Vec<i32> = Vec::new();
        self.known.retain_mut(|window| {
            if !running.contains_key(&window.pid) {
                return false;
            }
            if busy.contains(&window.pid) {
                return true;
            }
            let (title, error) = window.element.read(name::TITLE);
            if error == ax::Error::InvalidUIElement {
                false
            } else if error == ax::Error::CannotComplete {
                busy.push(window.pid);
                true
            } else {
                if let Some(title) = title.and_then(|t| t.downcast::<CFString>().ok()) {
                    window.title = title.to_string();
                }
                true
            }
        });
        self.recompute();
    }

    /// Сессии по порядку клиентов в настройках: заголовки из меню, к каждому —
    /// запомненные окна с тем же заголовком. Меню не прочиталось — сессии из
    /// запомненных окон.
    fn recompute(&mut self) {
        let mut result: Vec<SessionWindow> = Vec::new();
        for client in &self.clients {
            for pid in running_pids(&client.client_id) {
                let windows: Vec<SessionWindow> = self
                    .known
                    .iter()
                    .filter(|k| k.pid == pid && is_session_title(&k.title, &client.service_window_titles))
                    .map(|k| SessionWindow::new(client.client_id.clone(), k.title.clone(), Some(WindowRef(k.token))))
                    .collect();
                match self.menus.get(&pid) {
                    Some(titles) => result.extend(sessions_titled(titles, &client.client_id, &windows)),
                    None => result.extend(windows),
                }
            }
        }
        if result != self.sessions {
            self.sessions = result;
            self.dirty = true;
        }
    }

    fn frontmost_session(&mut self) -> Option<SessionWindow> {
        let (pid, bundle) = frontmost()?;
        let client = self.client_of_bundle(bundle.as_deref())?;
        let focused = Element::application(pid).element(name::FOCUSED_WINDOW)?;
        if self.is_connection_center(&focused, pid, &client) {
            return None;
        }
        let index = self.remember(&focused, pid, &client);
        let (token, title) = (self.known[index].token, self.known[index].title.clone());
        self.recompute();
        is_session_title(&title, &client.service_window_titles)
            .then(|| SessionWindow::new(client.client_id, title, Some(WindowRef(token))))
    }
}

/// Заголовки окон сессий из меню «Окно» клиента; `None` — меню не прочиталось.
fn read_session_titles(pid: i32, client: &RdpClient) -> Option<Vec<String>> {
    let (_, menu) = window_menu(pid)?;
    let items = menu_items(&menu)?;
    Some(
        session_items(&items, &client.service_window_titles, None)
            .into_iter()
            .map(|i| i.title)
            .collect(),
    )
}

/// Событие `NSWorkspace` для рабочего потока.
#[derive(Debug)]
enum WorkspaceEvent {
    Activate { bundle: Option<String> },
    Launch { bundle: Option<String> },
    Terminate { pid: i32 },
}

enum Command {
    Event(WorkspaceEvent),
    Raise(WindowRef, Callback<Result<(), WindowLookupError>>),
    RaiseTitled {
        title: String,
        client_id: String,
        done: Callback<Result<WindowRef, WindowLookupError>>,
    },
    Stop,
}

struct Inner {
    state: Mutex<State>,
    on_change: Mutex<Option<Notify>>,
}

impl Inner {
    /// Выполняет `f` над состоянием; если список сессий изменился, сообщает
    /// об этом уже без блокировки.
    fn with_state<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let (result, dirty) = {
            let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let result = f(&mut state);
            (result, std::mem::take(&mut state.dirty))
        };
        if dirty {
            let handler = self
                .on_change
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            if let Some(handler) = handler {
                handler();
            }
        }
        result
    }

    fn client(&self, client_id: &str) -> Option<RdpClient> {
        self.with_state(|s| s.clients.iter().find(|c| c.client_id == client_id).cloned())
    }

    fn handle(&self, command: Command) {
        match command {
            Command::Event(event) => self.workspace_event(&event),
            Command::Raise(window, done) => done(self.raise(window)),
            Command::RaiseTitled { title, client_id, done } => done(self.raise_window_titled(&title, &client_id)),
            Command::Stop => {}
        }
    }

    fn workspace_event(&self, event: &WorkspaceEvent) {
        match event {
            WorkspaceEvent::Terminate { pid } => self.with_state(|s| {
                s.known.retain(|k| k.pid != *pid);
                s.menus.remove(pid);
                s.connection_centers.remove(pid);
                s.recompute();
            }),
            WorkspaceEvent::Activate { bundle } => self.with_state(|s| {
                if s.client_of_bundle(bundle.as_deref()).is_some() {
                    s.remember_frontmost();
                    s.refresh();
                }
            }),
            WorkspaceEvent::Launch { bundle } => self.with_state(|s| {
                if s.client_of_bundle(bundle.as_deref()).is_some() {
                    s.refresh();
                }
            }),
        }
    }

    /// Выводит запомненное окно вперёд; `Ok` — окно в фокусе.
    fn raise(&self, window: WindowRef) -> Result<(), WindowLookupError> {
        let Some((pid, element)) = self.with_state(|s| {
            s.known
                .iter()
                .find(|k| k.token == window.0)
                .map(|k| (k.pid, k.element.clone()))
        }) else {
            return Err(WindowLookupError::Unavailable);
        };
        if NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_none() {
            return Err(WindowLookupError::Unavailable);
        }
        let previous = Element::application(pid).element(name::FOCUSED_WINDOW);
        if element.bool(name::MINIMIZED) == Some(true) {
            element.set_bool(name::MINIMIZED, false);
        }
        element.set_bool(name::MAIN, true);
        if element.perform(name::RAISE_ACTION) == ax::Error::InvalidUIElement {
            // Окно закрыто. Другие ошибки (клиент не ответил вовремя) не означают,
            // что подъёма не будет, — проверяем фокус.
            self.with_state(|s| {
                s.known.retain(|k| k.token != window.0);
                s.recompute();
            });
            return Err(WindowLookupError::Unavailable);
        }
        // Окно с другого стола выходит, когда активируют клиент: macOS
        // переключает рабочий стол.
        activate(pid);
        if !wait_until::<()>(DEFAULT_WAIT, || Ok(is_focused(&element, pid))).unwrap_or(false) {
            return Err(WindowLookupError::FocusFailed);
        }
        if settle_focus(&element, pid, previous.as_ref()) {
            Ok(())
        } else {
            Err(WindowLookupError::FocusFailed)
        }
    }

    fn raise_window_titled(&self, title: &str, client_id: &str) -> Result<WindowRef, WindowLookupError> {
        let client = self.client(client_id).ok_or(WindowLookupError::Unavailable)?;
        if !is_session_title(title, &client.service_window_titles) {
            return Err(WindowLookupError::Unavailable);
        }
        let pids = running_pids(client_id);
        if pids.len() > 1 {
            return Err(WindowLookupError::Ambiguous);
        }
        let pid = *pids.first().ok_or(WindowLookupError::Unavailable)?;
        let (_, menu) = window_menu(pid).ok_or(WindowLookupError::Unavailable)?;

        // Даже у фонового клиента могут быть доступны окна текущего стола.
        let application = Element::application(pid);
        let mut visible = application.elements(name::WINDOWS).unwrap_or_default();
        if let Some(focused) = application.element(name::FOCUSED_WINDOW)
            && !visible.contains(&focused)
        {
            visible.push(focused);
        }
        let matches: Vec<&Element> = visible.iter().filter(|w| w.title().as_deref() == Some(title)).collect();
        if matches.len() > 1 {
            return Err(WindowLookupError::Ambiguous);
        }
        let titles: Vec<String> = visible.iter().filter_map(Element::title).collect();
        let items = menu_items(&menu).ok_or(WindowLookupError::Unavailable)?;
        unique_item(title, &items, &client.service_window_titles, &titles)?;
        if let Some(&element) = matches.first() {
            let token = self.with_state(|s| {
                let index = s.remember(element, pid, &client);
                let token = s.known[index].token;
                s.recompute();
                token
            });
            let window = WindowRef(token);
            let focused = self.raise(window).is_ok() && element.title().as_deref() == Some(title);
            return if focused {
                Ok(window)
            } else {
                Err(WindowLookupError::FocusFailed)
            };
        }
        self.select_window_from_menu(title, &client, pid)
    }

    fn select_window_from_menu(
        &self,
        title: &str,
        client: &RdpClient,
        pid: i32,
    ) -> Result<WindowRef, WindowLookupError> {
        activate_for_window_selection(pid)?;
        let application = Element::application(pid);
        let previous = application.element(name::FOCUSED_WINDOW);
        let previous_title = previous.as_ref().and_then(Element::title);
        let mut target = previous.clone();
        if previous_title.as_deref() != Some(title) {
            target = None;
            // Если меню исчезло до выбора пункта, раскрываем его ещё раз.
            for _ in 0..2 {
                if let Some(selected) = pick_titled(pid, title, client)? {
                    target = Some(selected);
                    break;
                }
            }
        }
        let window = target.ok_or(WindowLookupError::Unavailable)?;
        if !settle_focus(&window, pid, previous.as_ref()) || window.title().as_deref() != Some(title) {
            return Err(WindowLookupError::FocusFailed);
        }
        let token = self.with_state(|s| {
            let index = s.remember(&window, pid, client);
            let token = s.known[index].token;
            s.recompute();
            token
        });
        Ok(WindowRef(token))
    }
}

/// Выбор окна по заголовку в меню «Окно».
fn pick_titled(pid: i32, title: &str, client: &RdpClient) -> Result<Option<Element>, WindowLookupError> {
    let application = Element::application(pid);
    let titles: Vec<String> = application
        .elements(name::WINDOWS)
        .unwrap_or_default()
        .iter()
        .filter_map(Element::title)
        .collect();
    pick_window(
        pid,
        &|menu| {
            let items = menu_items(menu).ok_or(WindowLookupError::Unavailable)?;
            unique_item(title, &items, &client.service_window_titles, &titles)
        },
        &|window| window.title().as_deref() == Some(title),
        DEFAULT_WAIT,
    )
}

/// Рабочий поток: команды и таймеры (окна — раз в секунду, меню — раз в 2 с).
fn run(inner: &Inner, commands: &mpsc::Receiver<Command>) {
    let start = Instant::now();
    let (mut next_remember, mut next_refresh) = (start + Duration::from_secs(1), start + Duration::from_secs(2));
    loop {
        let wait = next_remember
            .min(next_refresh)
            .saturating_duration_since(Instant::now());
        match commands.recv_timeout(wait) {
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Ok(command) => inner.handle(command),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let now = Instant::now();
        if now >= next_remember {
            inner.with_state(State::remember_frontmost);
            next_remember = Instant::now() + Duration::from_secs(1);
        }
        if now >= next_refresh {
            inner.with_state(State::refresh);
            next_refresh = Instant::now() + Duration::from_secs(2);
        }
    }
}

/// Окна через Accessibility и меню «Окно».
pub struct MacWindows {
    inner: Arc<Inner>,
    commands: Mutex<Sender<Command>>,
    worker: Mutex<Option<JoinHandle<()>>>,
    observers: Vec<Observer>,
}

impl std::fmt::Debug for MacWindows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MacWindows")
    }
}

impl Default for MacWindows {
    fn default() -> Self {
        Self::new()
    }
}

impl MacWindows {
    pub fn new() -> Self {
        ax::limit_messaging_timeout();
        ensure_space_observer();
        let inner = Arc::new(Inner {
            state: Mutex::new(State::default()),
            on_change: Mutex::new(None),
        });
        let (tx, rx) = mpsc::channel();
        let worker = {
            let inner = Arc::clone(&inner);
            thread::Builder::new()
                .name("typer-ax-windows".into())
                .spawn(move || run(&inner, &rx))
                .ok()
        };
        let observers = Self::observe(&tx);
        Self {
            inner,
            commands: Mutex::new(tx),
            worker: Mutex::new(worker),
            observers,
        }
    }

    /// Уведомления `NSWorkspace` приходят на главном потоке; обработка — на рабочем.
    fn observe(tx: &Sender<Command>) -> Vec<Observer> {
        type Make = fn(i32, Option<String>) -> WorkspaceEvent;
        // SAFETY: статические имена уведомлений из AppKit.
        let names: [(&objc2_foundation::NSNotificationName, Make); 3] = unsafe {
            [
                (NSWorkspaceDidActivateApplicationNotification, |_, bundle| {
                    WorkspaceEvent::Activate { bundle }
                }),
                (NSWorkspaceDidLaunchApplicationNotification, |_, bundle| {
                    WorkspaceEvent::Launch { bundle }
                }),
                (NSWorkspaceDidTerminateApplicationNotification, |pid, _| {
                    WorkspaceEvent::Terminate { pid }
                }),
            ]
        };
        names
            .into_iter()
            .map(|(notification, make)| {
                let tx = tx.clone();
                add_observer(notification, move |note| {
                    // SAFETY: ключ — статическая строка AppKit.
                    let key = unsafe { NSWorkspaceApplicationKey };
                    let app = note
                        .userInfo()
                        .and_then(|info| info.objectForKey(key))
                        .and_then(|object| object.downcast::<NSRunningApplication>().ok());
                    let Some(app) = app else { return };
                    let pid = app.processIdentifier();
                    let bundle = app.bundleIdentifier().map(|b| b.to_string());
                    let _ = tx.send(Command::Event(make(pid, bundle)));
                })
            })
            .collect()
    }

    fn send(&self, command: Command) {
        let tx = self.commands.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Err(mpsc::SendError(command)) = tx.send(command) {
            // Рабочий поток остановлен: ответ всё равно нужен ровно один раз.
            match command {
                Command::Raise(_, done) => done(Err(WindowLookupError::Unavailable)),
                Command::RaiseTitled { done, .. } => done(Err(WindowLookupError::Unavailable)),
                Command::Event(_) | Command::Stop => {}
            }
        }
    }
}

impl Drop for MacWindows {
    fn drop(&mut self) {
        self.send(Command::Stop);
        if let Some(worker) = self
            .worker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            let _ = worker.join();
        }
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        for observer in &self.observers {
            // SAFETY: токен получен от этого же центра уведомлений.
            unsafe { center.removeObserver(observer.0.as_ref()) };
        }
    }
}

impl WindowService for MacWindows {
    fn process_of(&self, window: WindowRef) -> Option<u32> {
        self.inner
            .with_state(|s| s.known.iter().find(|k| k.token == window.0).map(|k| k.pid))
            .and_then(|pid| u32::try_from(pid).ok())
    }

    fn configure(&self, clients: Vec<RdpClient>) {
        self.inner.with_state(|s| {
            s.known.retain(|k| clients.iter().any(|c| c.client_id == k.client_id));
            s.clients = clients;
            s.remember_frontmost();
            s.refresh();
        });
    }

    fn sessions(&self) -> Vec<SessionWindow> {
        self.inner.with_state(|s| s.sessions.clone())
    }

    fn set_on_change(&self, on_change: Notify) {
        *self
            .inner
            .on_change
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(on_change);
    }

    fn frontmost_session(&self) -> Option<SessionWindow> {
        self.inner.with_state(State::frontmost_session)
    }

    fn frontmost_application(&self) -> Option<AppInfo> {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        app_info(&app)
    }

    fn running_applications(&self) -> Vec<AppInfo> {
        let own = NSRunningApplication::currentApplication().processIdentifier();
        let mut seen = std::collections::HashSet::new();
        let mut apps: Vec<AppInfo> = NSWorkspace::sharedWorkspace()
            .runningApplications()
            .iter()
            .filter(|app| {
                app.activationPolicy() == NSApplicationActivationPolicy::Regular && app.processIdentifier() != own
            })
            .filter_map(|app| app_info(&app))
            .filter(|info| seen.insert(info.client_id.clone()))
            .collect();
        apps.sort_by(|a, b| typer_core::natural::natural_cmp(&a.name, &b.name));
        apps
    }

    fn is_focused(&self, window: WindowRef, session: &CredentialSession) -> bool {
        let Some((pid, bundle)) = frontmost() else { return false };
        if bundle.as_deref() != Some(session.client_id.as_str()) {
            return false;
        }
        let Some(element) = self.inner.with_state(|s| {
            s.known
                .iter()
                .find(|k| k.token == window.0 && k.pid == pid)
                .map(|k| k.element.clone())
        }) else {
            return false;
        };
        is_focused(&element, pid) && element.title().as_deref() == Some(session.title.as_str())
    }

    fn raise(&self, window: WindowRef, done: Callback<Result<(), WindowLookupError>>) {
        self.send(Command::Raise(window, done));
    }

    fn raise_window_titled(&self, title: &str, client_id: &str, done: Callback<Result<WindowRef, WindowLookupError>>) {
        self.send(Command::RaiseTitled {
            title: title.to_owned(),
            client_id: client_id.to_owned(),
            done,
        });
    }
}

/// Приложение без bundle ID (нечем определить клиента) пропускается.
fn app_info(app: &NSRunningApplication) -> Option<AppInfo> {
    let client_id = app.bundleIdentifier()?.to_string();
    let name = app.localizedName().map_or_else(|| client_id.clone(), |n| n.to_string());
    Some(AppInfo {
        process: u32::try_from(app.processIdentifier()).ok()?,
        client_id,
        name,
    })
}

// MARK: Режим клавиатуры

/// Режим клавиатуры Windows App по отметке в меню.
#[derive(Debug, Default)]
pub struct MacKeyboardMode {}

impl MacKeyboardMode {
    pub fn new() -> Self {
        Self {}
    }

    /// Процесс клиента: впереди он или единственный запущенный.
    fn client_pid(client: &RdpClient) -> Option<i32> {
        if let Some((pid, Some(bundle))) = frontmost()
            && bundle == client.client_id
        {
            return Some(pid);
        }
        match running_pids(&client.client_id)[..] {
            [pid] => Some(pid),
            _ => None,
        }
    }
}

impl KeyboardMode for MacKeyboardMode {
    /// Режим по отметке в меню клиента. Меню читается через Accessibility, не
    /// открываясь; пункты не нажимаются.
    fn current(&self, client: &RdpClient) -> Option<KeyboardModeKind> {
        if !client.has_keyboard_modes {
            return None;
        }
        let pid = Self::client_pid(client)?;
        let bar = Element::application(pid).element(name::MENU_BAR)?;
        let marked = ax::marked_mode_titles(&bar);
        mode_from_title(marked.first()?)
    }

    /// ⌃⌘U / ⌃⌘K. Только клавиша с флагами, без нажатий самих модификаторов:
    /// если клиент не примет сочетание как команду меню, в сессию не уйдут Ctrl
    /// и Win. Пауз до и после не нужно — сочетание и символы идут в одну очередь
    /// событий клиента.
    fn set(&self, client: &RdpClient, mode: KeyboardModeKind) -> Result<(), KeyboardModeError> {
        if !client.has_keyboard_modes {
            return Err(KeyboardModeError::Unsupported);
        }
        let pid = Self::client_pid(client).ok_or_else(|| KeyboardModeError::Failed("клиент не запущен".into()))?;
        let code = mode_shortcut_key(mode);
        // Своё состояние модификаторов: физическая клавиатура в него не попадает.
        let source = CGEventSource::new(CGEventSourceStateID::Private)
            .ok_or_else(|| KeyboardModeError::Failed("не удалось создать источник событий клавиатуры".into()))?;
        CGEventSource::set_user_data(Some(&source), EVENT_MARKER);
        let flags = CGEventFlags::MaskControl | CGEventFlags::MaskCommand;
        for down in [true, false] {
            let event = CGEvent::new_keyboard_event(Some(&source), code, down)
                .ok_or_else(|| KeyboardModeError::Failed("не удалось создать событие клавиши".into()))?;
            CGEvent::set_flags(Some(&event), flags);
            // Метка и в самом событии: источник её не всегда переносит.
            CGEvent::set_integer_value_field(
                Some(&event),
                objc2_core_graphics::CGEventField::EventSourceUserData,
                EVENT_MARKER,
            );
            CGEvent::post_to_pid(pid, Some(&event));
            if down {
                thread::sleep(Duration::from_millis(10));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use typer_core::{ChatBook, ChatSettings, DeliveryResult, GlobalSettings, Message, MessageSource, Newline};

    use super::*;

    fn items(titles: &[&str]) -> Vec<MenuItem<u32>> {
        titles
            .iter()
            .enumerate()
            .map(|(i, t)| MenuItem {
                title: (*t).into(),
                enabled: true,
                element: u32::try_from(i).unwrap(),
            })
            .collect()
    }

    fn windows_app() -> RdpClient {
        RdpClient::windows_app()
    }

    #[test]
    fn selects_only_the_exact_title_in_the_window_section() {
        let menu = items(&["Close", "", "Connection Center", "Server 2", "Server", "", "Settings"]);
        let service = windows_app().service_window_titles;
        let item = unique_item("Server", &menu, &service, &[]).unwrap();
        assert_eq!(item.title, "Server");
        for title in ["Serv", "Close", "Connection Center", "Settings"] {
            assert_eq!(
                unique_item(title, &menu, &service, &[]).unwrap_err(),
                WindowLookupError::Unavailable
            );
        }
    }

    #[test]
    fn duplicate_titles_are_ambiguous_even_if_one_entry_is_disabled() {
        let mut menu = items(&["Connection Center", "Server", "Server"]);
        menu[1].enabled = false;
        let service = windows_app().service_window_titles;
        assert_eq!(
            unique_item("Server", &menu, &service, &[]).unwrap_err(),
            WindowLookupError::Ambiguous
        );
    }

    #[test]
    fn command_section_cannot_be_used_as_a_window_list_for_navigation() {
        let service = windows_app().service_window_titles;
        let menu = items(&["Minimize", "Close"]);
        assert_eq!(
            unique_item("Close", &menu, &service, &[]).unwrap_err(),
            WindowLookupError::Unavailable
        );
        // Для списка (без подтверждения) последний раздел показывается.
        let shown = session_items(&menu, &service, None);
        assert_eq!(
            shown.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            ["Minimize", "Close"]
        );
    }

    #[test]
    fn known_window_titles_anchor_the_section() {
        let service = windows_app().service_window_titles;
        let menu = items(&["Close", "", "Server", "Other"]);
        let known = vec!["Server".to_owned()];
        assert_eq!(unique_item("Other", &menu, &service, &known).unwrap().title, "Other");
        // Повторяющийся заголовок якорем быть не может.
        let menu = items(&["Close", "", "Server", "Server"]);
        assert_eq!(
            unique_item("Server", &menu, &service, &known).unwrap_err(),
            WindowLookupError::Unavailable
        );
    }

    #[test]
    fn service_items_must_be_unique() {
        let menu = items(&["Fill", "Центр подключений", "Server"]);
        let found = unique_service_item(&["Connection Center", "Центр подключений"], &menu).unwrap();
        assert_eq!(found.element, 1);
        assert_eq!(
            unique_service_item(&["Nope"], &menu).unwrap_err(),
            WindowLookupError::Unavailable
        );
        let twice = items(&["Connection Center", "Центр подключений"]);
        assert_eq!(
            unique_service_item(&["Connection Center", "Центр подключений"], &twice).unwrap_err(),
            WindowLookupError::Ambiguous
        );
    }

    #[test]
    fn session_title_excludes_service_and_blank() {
        let service = windows_app().service_window_titles;
        assert!(is_session_title("Server", &service));
        assert!(!is_session_title("  Settings\n", &service));
        assert!(!is_session_title("   ", &service));
    }

    #[test]
    fn keeps_both_known_windows_when_the_menu_lists_both() {
        let client = windows_app().client_id;
        let windows: Vec<SessionWindow> = [1, 2]
            .map(|t| SessionWindow::new(client.clone(), "Server", Some(WindowRef(t))))
            .into();
        let titles = vec!["Server".to_owned(), "Server".to_owned()];
        assert_eq!(sessions_titled(&titles, &client, &windows), windows);
        // Меню задаёт число окон: берём последние.
        assert_eq!(sessions_titled(&["Server".to_owned()], &client, &windows), windows[1..]);
        // Окна без запомненной ссылки.
        let other = sessions_titled(&["New".to_owned()], &client, &windows);
        assert_eq!(other, [SessionWindow::new(client, "New", None)]);
    }

    #[test]
    fn reconnect_rebinds_chat_while_old_window_is_still_cached() {
        let client = windows_app().client_id;
        let old = SessionWindow::new(client.clone(), "Server", Some(WindowRef(1)));
        let new = SessionWindow::new(client.clone(), "Server", Some(WindowRef(2)));
        let now = typer_core::time::now();
        let settings = GlobalSettings::default();
        let titles = vec![old.title.clone()];
        let mut book = ChatBook::new(Vec::new());
        book.sync_simple(std::slice::from_ref(&old), &settings, now);
        let id = book.rows()[0].id();
        let message = Message::new(
            now,
            Some("Hello".into()),
            5,
            MessageSource::Field,
            DeliveryResult::Finished,
        );
        assert!(book.append(message.clone(), id, 11, now));
        let chat_settings = ChatSettings {
            newline: Newline::ShiftEnter,
            delay_ms: 5,
            ..ChatSettings::default()
        };
        assert!(book.update_settings(chat_settings, id));
        assert!(book.set_pinned(true, id));

        for known in [vec![old.clone(), new.clone()], vec![new.clone()]] {
            let sessions = sessions_titled(&titles, &client, &known);
            book.sync_simple(&sessions, &settings, now);
            assert_eq!(
                book.rows().iter().map(typer_core::ChatRow::id).collect::<Vec<_>>(),
                [id]
            );
            let rebound = book.row_for(&new).unwrap();
            assert_eq!(rebound.id(), id);
            assert_eq!(rebound.session.unwrap().window, new.window);
            assert_eq!(rebound.chat.messages, std::slice::from_ref(&message));
            assert_eq!(rebound.chat.settings, chat_settings);
            assert!(rebound.chat.pinned);
        }
    }

    #[test]
    fn menu_item_center_requires_nonzero_size() {
        assert_eq!(menu_item_center((10.0, 20.0), (100.0, 40.0)), Some((60.0, 40.0)));
        assert_eq!(menu_item_center((10.0, 20.0), (0.0, 40.0)), None);
        assert_eq!(menu_item_center((10.0, 20.0), (100.0, 0.0)), None);
    }

    #[test]
    fn keyboard_mode_from_marked_title() {
        assert_eq!(mode_from_title("Unicode"), Some(KeyboardModeKind::Unicode));
        assert_eq!(
            mode_from_title("Use SCANCODE keyboard"),
            Some(KeyboardModeKind::Scancode)
        );
        assert_eq!(mode_from_title("Full Screen"), None);
        assert!(is_mode_title("Unicode"));
    }
}
