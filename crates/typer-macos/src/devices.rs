//! Сохранённые устройства Windows App (агент A).
//! Перенос `WindowsAppDeviceReader.swift` и `launchSavedDevice` из `AXWindowService.swift`.
//!
//! Открывает Connection Center через Accessibility, выбирает вкладку Devices и
//! нажимает карточку с точным именем. Пароли Windows App остаются в клиенте.
//! Операция идёт на своём потоке блокирующим опросом.

use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::Duration;

use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceOpenConfiguration};
use objc2_foundation::{NSError, NSString};
use typer_core::WINDOWS_APP_CLIENT_ID;
use typer_platform::{Callback, LaunchError, WindowLookupError};

use crate::ax::{self, Element, name};
use crate::windows::{
    self, activate_for_window_selection, is_active, is_focused, menu_items, pick_window, running_pids,
    unique_service_item, wait_until, window_menu,
};

/// Меню и заголовки окна Connection Center на английском и русском.
const CENTER_MENU_TITLES: [&str; 2] = ["Connection Center", "Центр подключений"];
const CENTER_WINDOW_TITLES: [&str; 3] = ["Connection Center", "Центр подключений", "Windows App"];
const DEVICES_TAB_NAMES: [&str; 2] = ["Devices", "Устройства"];
const NAVIGATION_NAMES: [&str; 6] = ["Devices", "Устройства", "Favorites", "Apps", "Избранное", "Приложения"];

/// Глубина обхода элементов окна, как в Swift.
const MAX_DEPTH: usize = 16;

/// Ошибки выбора устройства (`SavedDeviceError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceError {
    CenterUnavailable,
    DevicesUnavailable,
    DeviceUnavailable(String),
    AmbiguousDevice(String),
}

/// Карточка устройства: имя, элемент и доступность.
#[derive(Debug, Clone)]
pub struct DeviceItem<E> {
    pub name: String,
    pub element: E,
    pub enabled: bool,
}

/// Выбор по точному уникальному доступному имени. Несколько с таким именем —
/// неоднозначно (даже если часть недоступна); недоступное единственное — `None`.
pub fn unique_device<E: Clone>(name: &str, items: &[DeviceItem<E>]) -> Result<Option<E>, DeviceError> {
    let mut matches = items.iter().filter(|i| i.name == name);
    let first = matches.next();
    if matches.next().is_some() {
        return Err(DeviceError::AmbiguousDevice(name.to_owned()));
    }
    Ok(first.filter(|i| i.enabled).map(|i| i.element.clone()))
}

fn into_launch_error(error: DeviceError) -> LaunchError {
    match error {
        DeviceError::CenterUnavailable | DeviceError::DevicesUnavailable => LaunchError::DevicesUnavailable,
        DeviceError::DeviceUnavailable(name) => LaunchError::DeviceNotFound(name),
        DeviceError::AmbiguousDevice(name) => LaunchError::AmbiguousDevice(name),
    }
}

/// Ошибки поиска окна при выборе устройства: потеря фокуса — отдельная ошибка,
/// остальное — Connection Center недоступен.
fn lookup_error(error: &WindowLookupError) -> LaunchError {
    match error {
        WindowLookupError::FocusFailed => focus_failed(),
        _ => LaunchError::DevicesUnavailable,
    }
}

fn focus_failed() -> LaunchError {
    LaunchError::Failed("Connection Center потерял фокус. Повторите подключение.".into())
}

// MARK: Чтение элементов Connection Center

fn is_devices_tab(element: &Element) -> bool {
    element.role().as_deref() == Some(name::ROLE_BUTTON)
        && element
            .string(name::DESCRIPTION)
            .is_some_and(|d| DEVICES_TAB_NAMES.contains(&d.as_str()))
}

/// Окно — Connection Center: по заголовку, а в некоторых версиях заголовок
/// меняется при выборе вкладки, тогда — по кнопке Devices внутри.
pub(crate) fn is_connection_center(element: &Element) -> bool {
    if element
        .title()
        .is_some_and(|t| CENTER_WINDOW_TITLES.contains(&t.as_str()))
    {
        return true;
    }
    ax::descendants(element, MAX_DEPTH).iter().any(is_devices_tab)
}

fn devices_tab(center: &Element) -> Result<Option<Element>, DeviceError> {
    let mut tabs: Vec<Element> = ax::descendants(center, MAX_DEPTH)
        .into_iter()
        .filter(is_devices_tab)
        .collect();
    if tabs.len() > 1 {
        return Err(DeviceError::DevicesUnavailable);
    }
    Ok(tabs.pop())
}

/// В Windows App 11.3 кнопка в боковой навигации находится внутри AXCell/AXRow.
/// Выбранность и возможность выбора задаёт строка таблицы, а не сама кнопка.
fn tab_and_navigation_row(tab: &Element) -> Vec<Element> {
    let mut elements = vec![tab.clone()];
    if let Some(cell) = tab.element(name::PARENT)
        && cell.role().as_deref() == Some(name::ROLE_CELL)
    {
        elements.push(cell.clone());
        if let Some(row) = cell.element(name::PARENT)
            && row.role().as_deref() == Some(name::ROLE_ROW)
        {
            elements.push(row);
        }
    }
    elements
}

fn select_devices_tab(tab: &Element) -> Result<(), DeviceError> {
    let elements = tab_and_navigation_row(tab);
    if elements.iter().any(|e| e.bool(name::SELECTED) == Some(true)) {
        return Ok(());
    }
    if tab.supports_press() && tab.bool(name::ENABLED) != Some(false) {
        return if ax::is_ok_or_timeout(tab.perform(name::PRESS_ACTION)) {
            Ok(())
        } else {
            Err(DeviceError::DevicesUnavailable)
        };
    }
    for element in &elements {
        if element.is_settable(name::SELECTED) && element.set_bool(name::SELECTED, true) == ax::Error::Success {
            return Ok(());
        }
    }
    if let Some(row) = elements.last()
        && row.role().as_deref() == Some(name::ROLE_ROW)
        && let Some(table) = row.element(name::PARENT)
        && table.role().as_deref() == Some(name::ROLE_TABLE)
        && table.is_settable(name::SELECTED_ROWS)
        && table.set_selected_rows(row) == ax::Error::Success
    {
        return Ok(());
    }
    Err(DeviceError::DevicesUnavailable)
}

/// `None` — выбранность не читается.
fn is_devices_tab_selected(tab: &Element) -> Option<bool> {
    let selection: Vec<bool> = tab_and_navigation_row(tab)
        .iter()
        .filter_map(|e| e.bool(name::SELECTED))
        .collect();
    (!selection.is_empty()).then(|| selection.contains(&true))
}

fn device(name_: &str, center: &Element, excluding: &Element) -> Result<Option<Element>, DeviceError> {
    let items: Vec<DeviceItem<Element>> = ax::descendants(center, MAX_DEPTH)
        .into_iter()
        .filter_map(|element| {
            if &element == excluding {
                return None;
            }
            let description = element.string(name::DESCRIPTION)?;
            let navigation = NAVIGATION_NAMES.contains(&description.as_str())
                && element.role().as_deref() == Some(name::ROLE_BUTTON);
            if description != name_ || navigation || !element.supports_press() {
                return None;
            }
            let enabled = element.bool(name::ENABLED) != Some(false);
            Some(DeviceItem {
                name: description,
                element,
                enabled,
            })
        })
        .collect();
    unique_device(name_, &items)
}

// MARK: Запуск

/// Процесс Windows App; запускает приложение, если оно не работает.
fn windows_app_pid() -> Result<i32, LaunchError> {
    let running = running_pids(WINDOWS_APP_CLIENT_ID);
    if running.len() > 1 {
        return Err(LaunchError::DevicesUnavailable);
    }
    if let Some(&pid) = running.first() {
        return Ok(pid);
    }
    let not_installed = || LaunchError::ClientNotInstalled {
        client_id: WINDOWS_APP_CLIENT_ID.into(),
    };
    let workspace = NSWorkspace::sharedWorkspace();
    let url = workspace
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(WINDOWS_APP_CLIENT_ID))
        .ok_or_else(not_installed)?;
    let configuration = NSWorkspaceOpenConfiguration::new();
    configuration.setActivates(true);
    let (tx, rx) = mpsc::channel::<Result<i32, String>>();
    let handler = block2::RcBlock::new(move |app: *mut NSRunningApplication, error: *mut NSError| {
        // SAFETY: система передаёт либо валидный указатель, либо null.
        let result = match unsafe { app.as_ref() } {
            Some(app) => Ok(app.processIdentifier()),
            None => Err(unsafe { error.as_ref() }.map_or_else(
                || "приложение не запустилось".to_owned(),
                |e| e.localizedDescription().to_string(),
            )),
        };
        let _ = tx.send(result);
    });
    workspace.openApplicationAtURL_configuration_completionHandler(&url, &configuration, Some(&handler));
    match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(Ok(pid)) => Ok(pid),
        Ok(Err(message)) => Err(LaunchError::Failed(message)),
        Err(_) => Err(LaunchError::Failed("Windows App не запустилась".into())),
    }
}

/// Поднимает видимое окно Connection Center (как `raise` в Swift).
fn raise_center(center: &Element) {
    if center.bool(name::MINIMIZED) == Some(true) {
        center.set_bool(name::MINIMIZED, false);
    }
    center.set_bool(name::MAIN, true);
    center.perform(name::RAISE_ACTION);
}

fn run(device_name: &str) -> Result<(), LaunchError> {
    let pid = windows_app_pid()?;
    activate_for_window_selection(pid)
        .map_err(|_| LaunchError::Failed("Не удалось активировать Windows App.".into()))?;
    let application = Element::application(pid);
    let unavailable = || LaunchError::DevicesUnavailable;

    // Окно Connection Center: в фокусе, видимое на этом столе или из меню «Окно».
    let mut center: Option<Element> = None;
    let found = wait_until(Duration::from_secs(5), || {
        if !is_active(pid) {
            return Ok(false);
        }
        if let Some(focused) = application.element(name::FOCUSED_WINDOW)
            && is_connection_center(&focused)
        {
            center = Some(focused);
            return Ok(true);
        }
        let visible = application.elements(name::WINDOWS).unwrap_or_default();
        let mut centers: Vec<Element> = visible.into_iter().filter(is_connection_center).collect();
        if centers.len() > 1 {
            return Err(unavailable());
        }
        if let Some(visible_center) = centers.pop() {
            raise_center(&visible_center);
            center = Some(visible_center);
            return Ok(true);
        }
        let Some((_, menu)) = window_menu(pid) else {
            return Ok(false);
        };
        let Some(items) = menu_items(&menu) else {
            return Ok(false);
        };
        match unique_service_item(&CENTER_MENU_TITLES, &items) {
            Ok(item) => Ok(item.enabled),
            Err(WindowLookupError::Unavailable) => Ok(false),
            Err(_) => Err(unavailable()),
        }
    })?;
    if !found {
        return Err(unavailable());
    }
    if center.is_none() {
        for _ in 0..2 {
            let selected = pick_window(
                pid,
                &|menu| {
                    let items = menu_items(menu).ok_or(WindowLookupError::Unavailable)?;
                    unique_service_item(&CENTER_MENU_TITLES, &items)
                },
                &is_connection_center,
                Duration::from_secs(5),
            )
            .map_err(|e| lookup_error(&e))?;
            if let Some(selected) = selected {
                center = Some(selected);
                break;
            }
        }
    }
    let center = center.ok_or_else(unavailable)?;
    if !wait_until::<()>(Duration::from_secs(2), || Ok(is_focused(&center, pid))).unwrap_or(false) {
        return Err(unavailable());
    }

    // Вкладка Devices.
    let mut tab: Option<Element> = None;
    let found = wait_until(Duration::from_secs(3), || {
        if !is_focused(&center, pid) {
            return Ok(false);
        }
        tab = devices_tab(&center)?;
        Ok(tab.is_some())
    })
    .map_err(into_launch_error)?;
    let tab = tab.filter(|_| found).ok_or_else(unavailable)?;
    select_devices_tab(&tab).map_err(into_launch_error)?;

    // Карточка устройства.
    let mut card: Option<Element> = None;
    let found = wait_until(Duration::from_secs(3), || {
        if !is_focused(&center, pid) {
            return Ok(false);
        }
        let Some(current) = devices_tab(&center)? else {
            return Ok(false);
        };
        if is_devices_tab_selected(&current) == Some(false) {
            return Ok(false);
        }
        card = device(device_name, &center, &current)?;
        Ok(card.is_some())
    })
    .map_err(into_launch_error)?;
    let card = card
        .filter(|_| found)
        .ok_or_else(|| LaunchError::DeviceNotFound(device_name.to_owned()))?;
    if !is_focused(&center, pid) {
        return Err(focus_failed());
    }
    if ax::is_ok_or_timeout(card.perform(name::PRESS_ACTION)) {
        Ok(())
    } else {
        Err(LaunchError::DeviceNotFound(device_name.to_owned()))
    }
}

/// Открывает сохранённое устройство Windows App по точному имени.
pub fn launch_saved_device(name: &str, done: Callback<Result<(), LaunchError>>) {
    ax::limit_messaging_timeout();
    let name = name.to_owned();
    // `done` нужен и потоку, и ветке ошибки создания потока: кладём в общую ячейку.
    let done = Arc::new(Mutex::new(Some(done)));
    let thread_done = Arc::clone(&done);
    let spawned = thread::Builder::new().name("typer-ax-devices".into()).spawn(move || {
        let _ = windows::space_revision();
        let result = run(&name);
        if let Some(done) = thread_done.lock().unwrap_or_else(PoisonError::into_inner).take() {
            done(result);
        }
    });
    if spawned.is_err()
        && let Some(done) = done.lock().unwrap_or_else(PoisonError::into_inner).take()
    {
        done(Err(LaunchError::Failed("не удалось создать поток".into())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, element: u32, enabled: bool) -> DeviceItem<u32> {
        DeviceItem {
            name: name.into(),
            element,
            enabled,
        }
    }

    #[test]
    fn saved_device_selection_requires_exact_unique_enabled_name() {
        let items = [item("Server 2", 2, true), item("Server", 1, true)];
        assert_eq!(unique_device("Server", &items), Ok(Some(1)));
        assert_eq!(unique_device("Serv", &items), Ok(None));
        assert_eq!(unique_device("Server", &[item("Server", 1, false)]), Ok(None));
        let duplicated = [
            item("Server 2", 2, true),
            item("Server", 1, true),
            item("Server", 2, false),
        ];
        assert_eq!(
            unique_device("Server", &duplicated),
            Err(DeviceError::AmbiguousDevice("Server".into()))
        );
    }

    #[test]
    fn errors_map_to_launch_errors() {
        assert_eq!(
            into_launch_error(DeviceError::DeviceUnavailable("A".into())),
            LaunchError::DeviceNotFound("A".into())
        );
        assert_eq!(
            into_launch_error(DeviceError::AmbiguousDevice("A".into())),
            LaunchError::AmbiguousDevice("A".into())
        );
        assert_eq!(
            into_launch_error(DeviceError::CenterUnavailable),
            LaunchError::DevicesUnavailable
        );
        assert_eq!(
            lookup_error(&WindowLookupError::Unavailable),
            LaunchError::DevicesUnavailable
        );
        assert!(matches!(
            lookup_error(&WindowLookupError::FocusFailed),
            LaunchError::Failed(_)
        ));
    }
}
