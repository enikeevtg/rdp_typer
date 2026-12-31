//! Значок в трее (`tray-icon`) с прогрессом набора, «Стоп» и «Открыть окно».
//!
//! Значку нужен цикл сообщений Win32 на потоке, который его создал. Цикл GPUI
//! не рассчитан на чужие окна, поэтому у значка свой поток с циклом
//! `GetMessage`. Методы можно звать с любого потока: состояние пишется под
//! мьютексом, а поток значка будится сообщением и приводит трей в порядок.
//! Событий меню и значка обработчики вызываются на потоке значка.

use std::sync::{Arc, Mutex, Once};
use std::thread;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use typer_platform::{Notify, StatusIndicator, StatusLabels};

use crate::msgloop::{self, WM_WAKE};
use crate::win::lock;

const ID_OPEN: &str = "open";
const ID_SETTINGS: &str = "settings";
const ID_STOP: &str = "stop";
const ID_QUIT: &str = "quit";

/// Размер значка в пикселях; система сама подгоняет его под плотность экрана.
const ICON_SIZE: u32 = 32;

#[derive(Default)]
struct State {
    labels: StatusLabels,
    on_open_window: Option<Notify>,
    on_open_settings: Option<Notify>,
    on_stop: Option<Notify>,
    /// `None` — простой.
    progress: Option<(usize, usize)>,
    /// Идентификатор потока значка, когда он запущен.
    thread_id: Option<u32>,
}

type Shared = Arc<Mutex<State>>;

/// Процент по набранному и общему: `min(typed * 100 / total, 100)`, как на macOS.
fn percent(typed: usize, total: usize) -> usize {
    typed.saturating_mul(100).checked_div(total).map_or(0, |p| p.min(100))
}

/// Подсказка значка: просто имя в простое, иначе с процентом.
fn tooltip(progress: Option<(usize, usize)>) -> String {
    progress.map_or_else(
        || "RDP Typer".to_owned(),
        |(typed, total)| format!("RDP Typer — {}%", percent(typed, total)),
    )
}

/// Надпись или запасная русская, если приложение ещё не задало.
fn label_or<'a>(label: &'a str, fallback: &'a str) -> &'a str {
    if label.is_empty() { fallback } else { label }
}

/// Значок: скруглённый квадрат с «клавишами». В простое синий, при наборе оранжевый.
fn icon_rgba(typing: bool) -> Vec<u8> {
    let size = ICON_SIZE as usize;
    let (r, g, b) = if typing { (0xF2, 0x8C, 0x28) } else { (0x2E, 0x7D, 0xF6) };
    let mut pixels = vec![0u8; size * size * 4];
    let radius = 6.0_f32;
    let inside = |x: usize, y: usize| -> bool {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let max = size as f32;
        // Расстояние до ближайшего угла скругления.
        let dx = (radius - fx).max(fx - (max - radius)).max(0.0);
        let dy = (radius - fy).max(fy - (max - radius)).max(0.0);
        dx * dx + dy * dy <= radius * radius
    };
    // Клавиши: три ряда по четыре клавиши и пробел внизу.
    let key = |x: usize, y: usize| -> bool {
        let rows: [(usize, usize, usize); 3] = [(7, 3, 4), (13, 3, 4), (19, 3, 4)];
        for (top, _, _) in rows {
            if (top..top + 4).contains(&y) {
                let col = x.checked_sub(5);
                if let Some(col) = col
                    && col < 22
                    && col % 6 < 4
                {
                    return true;
                }
            }
        }
        (25..28).contains(&y) && (9..23).contains(&x)
    };
    for y in 0..size {
        for x in 0..size {
            if !inside(x, y) {
                continue;
            }
            let at = (y * size + x) * 4;
            let (pr, pg, pb) = if key(x, y) { (0xFF, 0xFF, 0xFF) } else { (r, g, b) };
            pixels[at..at + 4].copy_from_slice(&[pr, pg, pb, 0xFF]);
        }
    }
    pixels
}

fn make_icon(typing: bool) -> Option<Icon> {
    Icon::from_rgba(icon_rgba(typing), ICON_SIZE, ICON_SIZE).ok()
}

/// Объекты трея: живут только на потоке значка.
struct Tray {
    icon: TrayIcon,
    open: MenuItem,
    settings: MenuItem,
    stop: MenuItem,
    quit: MenuItem,
    typing: Option<bool>,
}

impl Tray {
    fn new() -> Option<Self> {
        let open = MenuItem::with_id(ID_OPEN, "Открыть RDP Typer", true, None);
        let settings = MenuItem::with_id(ID_SETTINGS, "Настройки…", true, None);
        let stop = MenuItem::with_id(ID_STOP, "Стоп", false, None);
        let quit = MenuItem::with_id(ID_QUIT, "Выйти", true, None);
        let menu = Menu::new();
        menu.append_items(&[&open, &settings, &stop, &PredefinedMenuItem::separator(), &quit])
            .ok()?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(tooltip(None))
            .with_icon(make_icon(false)?)
            .build()
            .ok()?;
        Some(Self {
            icon,
            open,
            settings,
            stop,
            quit,
            typing: Some(false),
        })
    }

    /// Приводит трей в соответствие с состоянием.
    fn sync(&mut self, shared: &Shared) {
        let (labels, progress) = {
            let state = lock(shared);
            (state.labels.clone(), state.progress)
        };
        self.open.set_text(label_or(&labels.open_window, "Открыть RDP Typer"));
        self.settings.set_text(label_or(&labels.open_settings, "Настройки…"));
        self.stop.set_text(label_or(&labels.stop, "Стоп"));
        self.quit.set_text(label_or(&labels.quit, "Выйти"));
        self.stop.set_enabled(progress.is_some());
        let _ = self.icon.set_tooltip(Some(tooltip(progress)));
        let typing = progress.is_some();
        if self.typing != Some(typing) {
            self.typing = Some(typing);
            let _ = self.icon.set_icon(make_icon(typing));
        }
    }
}

fn fire(shared: &Shared, pick: impl FnOnce(&State) -> Option<Notify>) {
    // Вызываем вне блокировки: обработчик может обратиться к значку.
    let handler = pick(&lock(shared));
    if let Some(handler) = handler {
        handler();
    }
}

/// Тело потока значка.
fn run(shared: &Shared) {
    let thread_id = msgloop::ensure_queue();
    let events = Arc::clone(shared);
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| match event.id.as_ref() {
        ID_OPEN => fire(&events, |s| s.on_open_window.clone()),
        ID_SETTINGS => fire(&events, |s| s.on_open_settings.clone()),
        ID_STOP => fire(&events, |s| s.on_stop.clone()),
        // В трее остаётся живой значок, если процесс завершится без `Drop`: убираем его сами.
        ID_QUIT => std::process::exit(0),
        _ => {}
    })));
    let clicks = Arc::clone(shared);
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| match event {
        // Левый щелчок открывает окно, правый показывает меню (его ведёт сам значок).
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        }
        | TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } => fire(&clicks, |s| s.on_open_window.clone()),
        _ => {}
    }));
    let Some(mut tray) = Tray::new() else {
        // Нет оболочки (например, Windows Server Core) — значка не будет.
        lock(shared).thread_id = None;
        return;
    };
    lock(shared).thread_id = Some(thread_id);
    tray.sync(shared);
    msgloop::run(|msg| {
        if msg.message == WM_WAKE {
            tray.sync(shared);
        }
    });
    drop(tray);
}

#[derive(Clone)]
pub struct WinStatus {
    shared: Shared,
    start: Arc<Once>,
}

impl std::fmt::Debug for WinStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WinStatus").finish_non_exhaustive()
    }
}

impl Default for WinStatus {
    fn default() -> Self {
        Self::new()
    }
}

impl WinStatus {
    pub fn new() -> Self {
        Self {
            shared: Shared::default(),
            start: Arc::new(Once::new()),
        }
    }

    /// Запускает поток значка при первом обращении и будит его.
    fn refresh(&self) {
        self.start.call_once(|| {
            let shared = Arc::clone(&self.shared);
            let _ = thread::Builder::new()
                .name("typer-tray".into())
                .spawn(move || run(&shared));
        });
        let thread_id = lock(&self.shared).thread_id;
        if let Some(thread_id) = thread_id {
            msgloop::post(thread_id, WM_WAKE);
        }
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut lock(&self.shared));
        self.refresh();
    }
}

impl StatusIndicator for WinStatus {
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
    fn percent_matches_macos() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(5, 0), 0);
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(3, 3), 100);
        assert_eq!(percent(9, 3), 100);
    }

    #[test]
    fn tooltip_by_state() {
        assert_eq!(tooltip(None), "RDP Typer");
        assert_eq!(tooltip(Some((1, 2))), "RDP Typer — 50%");
    }

    #[test]
    fn label_fallback() {
        assert_eq!(label_or("", "Стоп"), "Стоп");
        assert_eq!(label_or("Stop", "Стоп"), "Stop");
    }

    #[test]
    fn icon_is_valid_rgba() {
        for typing in [false, true] {
            let pixels = icon_rgba(typing);
            assert_eq!(pixels.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
            // Угол прозрачен, центр — нет.
            assert_eq!(pixels[3], 0);
            let center = ((ICON_SIZE / 2 * ICON_SIZE + ICON_SIZE / 2) * 4 + 3) as usize;
            assert_eq!(pixels[center], 0xFF);
            assert!(make_icon(typing).is_some());
        }
    }
}
