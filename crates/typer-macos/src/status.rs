//! Значок в строке меню, `NSStatusItem` (агент C). Перенос `MenuBarStatus.swift`.
//!
//! Методы можно вызывать с любого потока: состояние пишется под мьютексом, а
//! AppKit-объекты создаются и обновляются на главной очереди (`sync_ui`).

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSCellImagePosition, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem};
use objc2_foundation::{MainThreadMarker, NSObject, NSString};
use typer_platform::{Notify, StatusIndicator, StatusLabels};

/// Состояние, видимое с любого потока.
#[derive(Default)]
struct State {
    labels: StatusLabels,
    on_open_window: Option<Notify>,
    on_open_settings: Option<Notify>,
    on_stop: Option<Notify>,
    /// `None` — простой.
    progress: Option<(usize, usize)>,
}

type Shared = Arc<Mutex<State>>;

/// Процент по набранному и общему (как в Swift: `min(typed * 100 / total, 100)`).
fn percent(typed: usize, total: usize) -> usize {
    typed.saturating_mul(100).checked_div(total).map_or(0, |p| p.min(100))
}

/// Заголовок кнопки: пусто в простое, иначе « NN%».
fn button_title(progress: Option<(usize, usize)>) -> String {
    progress.map_or_else(String::new, |(typed, total)| format!(" {}%", percent(typed, total)))
}

/// Надпись или запасная русская, если приложение ещё не задало.
fn label_or<'a>(label: &'a str, fallback: &'a str) -> &'a str {
    if label.is_empty() { fallback } else { label }
}

#[derive(Clone, Copy)]
enum Action {
    OpenWindow,
    OpenSettings,
    Stop,
}

define_class!(
    // SAFETY: NSObject не требует особых условий подкласса; Drop не реализуем.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TyperStatusTarget"]
    #[ivars = Shared]
    struct StatusTarget;

    impl StatusTarget {
        #[unsafe(method(openClicked:))]
        fn open_clicked(&self, _sender: Option<&AnyObject>) {
            self.fire(Action::OpenWindow);
        }

        #[unsafe(method(settingsClicked:))]
        fn settings_clicked(&self, _sender: Option<&AnyObject>) {
            self.fire(Action::OpenSettings);
        }

        #[unsafe(method(stopClicked:))]
        fn stop_clicked(&self, _sender: Option<&AnyObject>) {
            self.fire(Action::Stop);
        }
    }
);

impl StatusTarget {
    fn new(mtm: MainThreadMarker, shared: Shared) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(shared);
        // SAFETY: стандартная инициализация NSObject.
        unsafe { msg_send![super(this), init] }
    }

    fn fire(&self, action: Action) {
        let handler = {
            let state = self.ivars().lock().unwrap();
            match action {
                Action::OpenWindow => state.on_open_window.clone(),
                Action::OpenSettings => state.on_open_settings.clone(),
                Action::Stop => state.on_stop.clone(),
            }
        };
        // Вызываем вне блокировки: обработчик может обратиться к значку.
        if let Some(handler) = handler {
            handler();
        }
    }
}

/// Объекты AppKit; живут только на главном потоке.
struct Ui {
    item: Retained<NSStatusItem>,
    open: Retained<NSMenuItem>,
    settings: Retained<NSMenuItem>,
    stop: Retained<NSMenuItem>,
    quit: Retained<NSMenuItem>,
    _target: Retained<StatusTarget>,
}

thread_local! {
    // Заполняется и читается только на главном потоке.
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn menu_item(
    mtm: MainThreadMarker,
    title: &str,
    action: Option<objc2::runtime::Sel>,
    key: &str,
) -> Retained<NSMenuItem> {
    // SAFETY: селекторы реализованы целью или NSApplication (`terminate:`).
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc(),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    }
}

fn build_ui(mtm: MainThreadMarker, shared: &Shared) -> Ui {
    let target = StatusTarget::new(mtm, Arc::clone(shared));
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(-1.0); // variableLength
    if let Some(button) = item.button(mtm) {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str("keyboard"),
            Some(&NSString::from_str("RDP Typer")),
        );
        if let Some(image) = &image {
            image.setTemplate(true);
        }
        button.setImage(image.as_deref());
        button.setImagePosition(NSCellImagePosition::ImageLeading);
    }
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    let open = menu_item(mtm, "Открыть RDP Typer", Some(sel!(openClicked:)), "");
    let settings = menu_item(mtm, "Настройки…", Some(sel!(settingsClicked:)), ",");
    let stop = menu_item(mtm, "Стоп", Some(sel!(stopClicked:)), "");
    // Без цели: действие уходит по цепочке ответчиков в NSApplication.
    let quit = menu_item(mtm, "Выйти", Some(sel!(terminate:)), "q");
    for entry in [&open, &settings, &stop] {
        // SAFETY: цель живёт в `Ui` дольше меню.
        unsafe { entry.setTarget(Some(&target)) };
    }
    menu.addItem(&open);
    menu.addItem(&settings);
    menu.addItem(&stop);
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.addItem(&quit);
    item.setMenu(Some(&menu));
    Ui {
        item,
        open,
        settings,
        stop,
        quit,
        _target: target,
    }
}

/// Приводит AppKit в соответствие с состоянием; только главный поток.
fn sync_ui(shared: &Shared) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    UI.with(|cell| {
        let mut slot = cell.borrow_mut();
        let ui = slot.get_or_insert_with(|| build_ui(mtm, shared));
        let (labels, progress) = {
            let state = shared.lock().unwrap();
            (state.labels.clone(), state.progress)
        };
        ui.open
            .setTitle(&NSString::from_str(label_or(&labels.open_window, "Открыть RDP Typer")));
        ui.settings
            .setTitle(&NSString::from_str(label_or(&labels.open_settings, "Настройки…")));
        ui.stop.setTitle(&NSString::from_str(label_or(&labels.stop, "Стоп")));
        ui.quit.setTitle(&NSString::from_str(label_or(&labels.quit, "Выйти")));
        ui.stop.setEnabled(progress.is_some());
        if let Some(button) = ui.item.button(mtm) {
            button.setTitle(&NSString::from_str(&button_title(progress)));
        }
    });
}

#[derive(Clone)]
pub struct MacStatus {
    shared: Shared,
}

impl std::fmt::Debug for MacStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacStatus").finish_non_exhaustive()
    }
}

impl Default for MacStatus {
    fn default() -> Self {
        Self::new()
    }
}

impl MacStatus {
    pub fn new() -> Self {
        let status = Self {
            shared: Shared::default(),
        };
        status.refresh();
        status
    }

    /// Обновление на главной очереди (создаёт значок при первом вызове).
    fn refresh(&self) {
        let shared = Arc::clone(&self.shared);
        DispatchQueue::main().exec_async(move || sync_ui(&shared));
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.shared.lock().unwrap());
        self.refresh();
    }
}

impl StatusIndicator for MacStatus {
    fn set_labels(&self, labels: StatusLabels) {
        self.update(|s| s.labels = labels);
    }
    fn set_on_open_window(&self, handler: Notify) {
        self.update(|s| s.on_open_window = Some(handler));
    }
    fn set_on_open_settings(&self, handler: Notify) {
        self.update(|s| s.on_open_settings = Some(handler));
    }
    fn set_on_stop(&self, handler: Notify) {
        self.update(|s| s.on_stop = Some(handler));
    }
    fn show_progress(&self, typed: usize, total: usize) {
        self.update(|s| s.progress = Some((typed, total)));
    }
    fn show_idle(&self) {
        self.update(|s| s.progress = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_matches_swift() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(5, 0), 0);
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(3, 3), 100);
        assert_eq!(percent(9, 3), 100);
    }

    #[test]
    fn title_by_state() {
        assert_eq!(button_title(None), "");
        assert_eq!(button_title(Some((1, 2))), " 50%");
    }

    #[test]
    fn label_fallback() {
        assert_eq!(label_or("", "Стоп"), "Стоп");
        assert_eq!(label_or("Stop", "Стоп"), "Stop");
    }
}
