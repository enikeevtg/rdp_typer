//! Окна приложения: главное и настройки (по одному), меню, действия ОС.
//!
//! Как в Swift-версии: приложение работает без окон (значок в строке меню или
//! трее остаётся), закрытие главного окна не завершает его, значок в Dock
//! открывает главное окно, выход — «Выйти» в меню или в меню значка.

use gpui::{
    App, AppContext as _, Application, Bounds, Entity, Global, KeyBinding, Menu, MenuItem, Task, TitlebarOptions,
    WindowBounds, WindowHandle, WindowOptions, actions, px, size,
};
use gpui_component::Root;

use crate::host::ModelHost;
use crate::ui::credentials::CredentialEditorView;
use crate::ui::main_window::MainWindow;
use crate::ui::settings::SettingsView;
use crate::ui::theme;

actions!(rdp_typer, [Quit, OpenSettings]);

const MAIN_SIZE: (f32, f32) = (820.0, 560.0);
const MAIN_MIN: (f32, f32) = (560.0, 380.0);
const SETTINGS_SIZE: (f32, f32) = (620.0, 640.0);
const SETTINGS_MIN: (f32, f32) = (480.0, 360.0);
const CREDENTIALS_SIZE: (f32, f32) = (720.0, 480.0);
const CREDENTIALS_MIN: (f32, f32) = (720.0, 395.0);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Main,
    Settings,
    Credentials,
}

#[derive(Default)]
struct Slot {
    handle: Option<WindowHandle<Root>>,
    /// Окно уже запрашено, но ещё не создано.
    opening: bool,
}

#[derive(Default)]
struct OpenWindows {
    main: Slot,
    settings: Slot,
    credentials: Slot,
}

impl OpenWindows {
    fn slot(&mut self, kind: Kind) -> &mut Slot {
        match kind {
            Kind::Main => &mut self.main,
            Kind::Settings => &mut self.settings,
            Kind::Credentials => &mut self.credentials,
        }
    }
}

impl Global for OpenWindows {}

/// Действия ОС: меню, сочетания, значок в Dock. Зовётся один раз при запуске.
pub fn init(host: &Entity<ModelHost>, cx: &mut App) {
    cx.set_global(OpenWindows::default());
    cx.on_action(|_: &Quit, cx| cx.quit());
    let settings_host = host.clone();
    cx.on_action(move |_: &OpenSettings, cx| open_settings(&settings_host, cx).detach());
    #[cfg(target_os = "macos")]
    let (quit_key, settings_key) = ("cmd-q", "cmd-,");
    #[cfg(not(target_os = "macos"))]
    let (quit_key, settings_key) = ("ctrl-q", "ctrl-,");
    cx.bind_keys([
        KeyBinding::new(quit_key, Quit, None),
        KeyBinding::new(settings_key, OpenSettings, None),
    ]);
    let i18n = host.read(cx).i18n().clone();
    cx.set_menus([Menu::new(i18n.tr("app-title")).items([
        MenuItem::action(i18n.tr("menu-settings"), OpenSettings),
        MenuItem::separator(),
        MenuItem::action(i18n.tr("menu-quit"), Quit),
    ])]);
    cx.set_global(HostHandle(host.clone()));
}

/// Хозяин модели для обработчиков, которые регистрируются до его создания.
struct HostHandle(Entity<ModelHost>);

impl Global for HostHandle {}

/// Клик по значку в Dock или повторный запуск открывает главное окно.
/// Регистрируется до `run`, потому что `on_reopen` есть только у `Application`.
pub fn on_reopen(app: &Application) {
    app.on_reopen(|cx| {
        if let Some(HostHandle(host)) = cx.try_global::<HostHandle>().map(|h| HostHandle(h.0.clone())) {
            open_main(&host, cx).detach();
        }
    });
}

/// Открывает главное окно или выводит вперёд уже открытое.
pub fn open_main(host: &Entity<ModelHost>, cx: &mut App) -> Task<Option<WindowHandle<Root>>> {
    show(Kind::Main, host, cx)
}

/// Открывает окно настроек или выводит вперёд уже открытое.
pub fn open_settings(host: &Entity<ModelHost>, cx: &mut App) -> Task<Option<WindowHandle<Root>>> {
    show(Kind::Settings, host, cx)
}

/// Открывает окно редактора учётных данных (`AppModel::credential_editor`)
/// или выводит вперёд уже открытое.
pub fn open_credentials(host: &Entity<ModelHost>, cx: &mut App) -> Task<Option<WindowHandle<Root>>> {
    show(Kind::Credentials, host, cx)
}

/// Закрывает окно редактора, если оно открыто (сессия удалена, главное окно закрыто).
pub fn close_credentials(cx: &mut App) {
    let handle = cx.try_global::<OpenWindows>().and_then(|w| w.credentials.handle);
    if let Some(handle) = handle {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

fn show(kind: Kind, host: &Entity<ModelHost>, cx: &mut App) -> Task<Option<WindowHandle<Root>>> {
    let slot = cx.global_mut::<OpenWindows>().slot(kind);
    if let Some(handle) = slot.handle {
        // Закрытое окно отвечает ошибкой: тогда создаём новое.
        if handle.update(cx, |_, window, _| window.activate_window()).is_ok() {
            cx.activate(true);
            return Task::ready(Some(handle));
        }
        cx.global_mut::<OpenWindows>().slot(kind).handle = None;
    } else if slot.opening {
        return Task::ready(None);
    }
    cx.global_mut::<OpenWindows>().slot(kind).opening = true;

    let i18n = host.read(cx).i18n().clone();
    let (title, (width, height), (min_width, min_height)) = match kind {
        Kind::Main => (i18n.tr("window-main-title"), MAIN_SIZE, MAIN_MIN),
        Kind::Settings => (i18n.tr("window-settings-title"), SETTINGS_SIZE, SETTINGS_MIN),
        Kind::Credentials => {
            let session_title = host
                .read(cx)
                .model()
                .credential_editor()
                .map_or_default(|editor| editor.session().title.clone());
            (
                i18n.tr_with("window-credentials-title", [("title", session_title.as_str().into())]),
                CREDENTIALS_SIZE,
                CREDENTIALS_MIN,
            )
        }
    };
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(width), px(height)),
            cx,
        ))),
        window_min_size: Some(size(px(min_width), px(min_height))),
        ..WindowOptions::default()
    };
    let host = host.clone();
    let opened = cx.open_window(options, move |window, cx| {
        theme::sync_appearance(Some(window), cx);
        let view: gpui::AnyView = match kind {
            Kind::Main => cx.new(|cx| MainWindow::new(host, window, cx)).into(),
            Kind::Settings => cx.new(|cx| SettingsView::new(host, window, cx)).into(),
            Kind::Credentials => cx.new(|cx| CredentialEditorView::new(host, window, cx)).into(),
        };
        cx.new(|cx| Root::new(view, window, cx))
    });
    cx.spawn(async move |cx| {
        let handle = match opened.await {
            Ok(handle) => Some(handle),
            Err(err) => {
                eprintln!("не удалось открыть окно: {err:#}");
                None
            }
        };
        cx.update(|cx| {
            let slot = cx.global_mut::<OpenWindows>().slot(kind);
            slot.opening = false;
            slot.handle = handle;
            cx.activate(true);
        });
        handle
    })
}
