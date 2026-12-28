//! Общие помощники Accessibility (владелец — агент A; агент B читает, не правит).
//!
//! Перенос `AXSupport.swift`. `Element` держит `AXUIElement` с учётом счётчика
//! ссылок (`CFRetained`), сравнивается через `CFEqual` и безопасен для передачи
//! между потоками: вызовы Accessibility разрешены с любого потока.
//! Используются только открытые API; имена атрибутов — строки из заголовков
//! `AXAttributeConstants.h`.

use std::ptr::{self, NonNull};
use std::sync::Once;

use objc2_application_services::{AXError, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{CFArray, CFBoolean, CFRetained, CFString, CFType, CGPoint, CGSize};

pub use objc2_application_services::AXError as Error;

/// Таймаут одного обращения к чужому приложению, с. По умолчанию — 6 с:
/// зависший клиент на столько же подвешивал бы вызывающий поток при каждом
/// опросе меню и окон.
pub const MESSAGING_TIMEOUT: f32 = 1.0;

/// Имена атрибутов и действий.
pub mod name {
    pub const TITLE: &str = "AXTitle";
    pub const CHILDREN: &str = "AXChildren";
    pub const ENABLED: &str = "AXEnabled";
    pub const MENU_BAR: &str = "AXMenuBar";
    pub const WINDOWS: &str = "AXWindows";
    pub const FOCUSED_WINDOW: &str = "AXFocusedWindow";
    pub const MINIMIZED: &str = "AXMinimized";
    pub const MAIN: &str = "AXMain";
    pub const SELECTED: &str = "AXSelected";
    pub const SELECTED_ROWS: &str = "AXSelectedRows";
    pub const POSITION: &str = "AXPosition";
    pub const SIZE: &str = "AXSize";
    pub const ROLE: &str = "AXRole";
    pub const PARENT: &str = "AXParent";
    pub const DESCRIPTION: &str = "AXDescription";
    pub const MENU_ITEM_MARK_CHAR: &str = "AXMenuItemMarkChar";
    pub const RAISE_ACTION: &str = "AXRaise";
    pub const PRESS_ACTION: &str = "AXPress";
    pub const CANCEL_ACTION: &str = "AXCancel";
    pub const ROLE_BUTTON: &str = "AXButton";
    pub const ROLE_CELL: &str = "AXCell";
    pub const ROLE_ROW: &str = "AXRow";
    pub const ROLE_TABLE: &str = "AXTable";
}

/// Ставит таймаут для всех обращений процесса (системный элемент задаёт
/// общий таймаут). Повтор ничего не меняет.
pub fn limit_messaging_timeout() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: системный элемент создан только что; вызов не принимает указателей.
        let _ = unsafe { AXUIElement::new_system_wide().set_messaging_timeout(MESSAGING_TIMEOUT) };
    });
}

/// Результат успешного действия: `Success` и `CannotComplete` (приложение не
/// ответило вовремя, но действие могло выполниться).
pub fn is_ok_or_timeout(error: AXError) -> bool {
    error == AXError::Success || error == AXError::CannotComplete
}

/// Элемент интерфейса чужого приложения.
#[derive(Clone)]
pub struct Element(CFRetained<AXUIElement>);

// SAFETY: `AXUIElement` — неизменяемый CF-объект с атомарным счётчиком ссылок;
// функции Accessibility потокобезопасны.
unsafe impl Send for Element {}
// SAFETY: см. выше.
unsafe impl Sync for Element {}

impl PartialEq for Element {
    /// Сравнение ссылок на элементы — `CFEqual`.
    fn eq(&self, other: &Self) -> bool {
        let (a, b): (&CFType, &CFType) = (self.0.as_ref(), other.0.as_ref());
        a == b
    }
}

impl Eq for Element {}

impl std::fmt::Debug for Element {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Element")
    }
}

impl Element {
    /// Корневой элемент приложения.
    pub fn application(pid: i32) -> Self {
        limit_messaging_timeout();
        // SAFETY: функция принимает только число.
        Self(unsafe { AXUIElement::new_application(pid) })
    }

    pub fn system_wide() -> Self {
        limit_messaging_timeout();
        // SAFETY: без аргументов.
        Self(unsafe { AXUIElement::new_system_wide() })
    }

    /// Значение атрибута вместе с кодом ошибки: `InvalidUIElement` — элемента
    /// больше нет (окно закрыто), `CannotComplete` — приложение не ответило.
    pub fn read(&self, attribute: &str) -> (Option<CFRetained<CFType>>, AXError) {
        let attribute = CFString::from_str(attribute);
        let mut value: *const CFType = ptr::null();
        // SAFETY: `value` — валидный указатель на локальную переменную.
        let error = unsafe { self.0.copy_attribute_value(&attribute, NonNull::from(&mut value)) };
        if error != AXError::Success {
            return (None, error);
        }
        // SAFETY: «Copy»-функция вернула объект с +1 счётчиком (или null).
        let value = NonNull::new(value.cast_mut()).map(|p| unsafe { CFRetained::from_raw(p) });
        (value, error)
    }

    pub fn attribute(&self, attribute: &str) -> Option<CFRetained<CFType>> {
        self.read(attribute).0
    }

    pub fn string(&self, attribute: &str) -> Option<String> {
        self.attribute(attribute)?
            .downcast::<CFString>()
            .ok()
            .map(|s| s.to_string())
    }

    pub fn bool(&self, attribute: &str) -> Option<bool> {
        self.attribute(attribute)?
            .downcast::<CFBoolean>()
            .ok()
            .map(|b| b.as_bool())
    }

    pub fn element(&self, attribute: &str) -> Option<Element> {
        self.attribute(attribute)?.downcast::<AXUIElement>().ok().map(Element)
    }

    pub fn elements(&self, attribute: &str) -> Option<Vec<Element>> {
        let array = self.attribute(attribute)?.downcast::<CFArray>().ok()?;
        // SAFETY: AX-массивы содержат CF-объекты; элементы читаются как `CFType`.
        let array = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(array) };
        Some(
            array
                .to_vec()
                .into_iter()
                .filter_map(|item| item.downcast::<AXUIElement>().ok().map(Element))
                .collect(),
        )
    }

    /// Заголовок окна или пункта.
    pub fn title(&self) -> Option<String> {
        self.string(name::TITLE)
    }

    pub fn role(&self) -> Option<String> {
        self.string(name::ROLE)
    }

    pub fn children(&self) -> Option<Vec<Element>> {
        self.elements(name::CHILDREN)
    }

    pub fn set_bool(&self, attribute: &str, value: bool) -> AXError {
        let attribute = CFString::from_str(attribute);
        let value: &CFType = CFBoolean::new(value).as_ref();
        // SAFETY: аргументы — валидные ссылки.
        unsafe { self.0.set_attribute_value(&attribute, value) }
    }

    /// Можно ли записать атрибут.
    pub fn is_settable(&self, attribute: &str) -> bool {
        let attribute = CFString::from_str(attribute);
        let mut settable: u8 = 0;
        // SAFETY: `settable` — валидный указатель на `Boolean` (u8).
        let error = unsafe { self.0.is_attribute_settable(&attribute, NonNull::from(&mut settable)) };
        error == AXError::Success && settable != 0
    }

    /// Записывает список строк таблицы в `AXSelectedRows`.
    pub fn set_selected_rows(&self, row: &Element) -> AXError {
        let attribute = CFString::from_str(name::SELECTED_ROWS);
        let array = CFArray::from_retained_objects(std::slice::from_ref(&row.0));
        let value: &CFType = array.as_ref();
        // SAFETY: аргументы — валидные ссылки.
        unsafe { self.0.set_attribute_value(&attribute, value) }
    }

    pub fn perform(&self, action: &str) -> AXError {
        let action = CFString::from_str(action);
        // SAFETY: аргумент — валидная ссылка.
        unsafe { self.0.perform_action(&action) }
    }

    /// Поддерживает ли элемент действие.
    pub fn supports(&self, action: &str) -> bool {
        let mut names: *const CFArray = ptr::null();
        // SAFETY: `names` — валидный указатель на локальную переменную.
        let error = unsafe { self.0.copy_action_names(NonNull::from(&mut names)) };
        if error != AXError::Success {
            return false;
        }
        // SAFETY: «Copy»-функция вернула объект с +1 счётчиком (или null).
        let Some(names) = NonNull::new(names.cast_mut()).map(|p| unsafe { CFRetained::from_raw(p) }) else {
            return false;
        };
        // SAFETY: массив имён действий содержит `CFString`; читаем как `CFType`.
        let names = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(names) };
        names
            .to_vec()
            .into_iter()
            .filter_map(|n| n.downcast::<CFString>().ok())
            .any(|n| n.to_string() == action)
    }

    pub fn supports_press(&self) -> bool {
        self.supports(name::PRESS_ACTION)
    }

    /// Левый верхний угол и размер элемента.
    pub fn frame(&self) -> Option<(CGPoint, CGSize)> {
        let position = self.attribute(name::POSITION)?.downcast::<AXValue>().ok()?;
        let size = self.attribute(name::SIZE)?.downcast::<AXValue>().ok()?;
        let mut origin = CGPoint::new(0.0, 0.0);
        let mut extent = CGSize::new(0.0, 0.0);
        // SAFETY: `origin` и `extent` подходят по типу и размеру к запрошенным `CGPoint`/`CGSize`.
        let ok = unsafe {
            position.value(AXValueType::CGPoint, NonNull::from(&mut origin).cast())
                && size.value(AXValueType::CGSize, NonNull::from(&mut extent).cast())
        };
        ok.then_some((origin, extent))
    }

    /// Элемент под точкой экрана (запрос к системному элементу).
    pub fn at_position(x: f32, y: f32) -> Option<Element> {
        let system = Self::system_wide();
        let mut hit: *const AXUIElement = ptr::null();
        // SAFETY: `hit` — валидный указатель на локальную переменную.
        let error = unsafe { system.0.copy_element_at_position(x, y, NonNull::from(&mut hit)) };
        if error != AXError::Success {
            return None;
        }
        // SAFETY: «Copy»-функция вернула объект с +1 счётчиком (или null).
        NonNull::new(hit.cast_mut()).map(|p| Element(unsafe { CFRetained::from_raw(p) }))
    }
}

/// Элемент и его потомки глубиной до `max_depth` (обход как в Swift: стек,
/// корень первым).
pub fn descendants(root: &Element, max_depth: usize) -> Vec<Element> {
    let mut pending = vec![(root.clone(), 0usize)];
    let mut result = Vec::new();
    while let Some((element, depth)) = pending.pop() {
        if depth < max_depth
            && let Some(children) = element.children()
        {
            pending.extend(children.into_iter().map(|c| (c, depth + 1)));
        }
        result.push(element);
    }
    result
}

/// Заголовки пунктов меню с «Unicode» или «Scancode» в названии, у которых
/// есть отметка (галочка), в порядке обхода. Только чтение.
pub fn marked_mode_titles(menu_bar: &Element) -> Vec<String> {
    fn walk(element: &Element, depth: usize, marked: &mut Vec<String>) {
        if depth >= 6 {
            return;
        }
        if let Some(title) = element.title()
            && crate::windows::is_mode_title(&title)
            && element.string(name::MENU_ITEM_MARK_CHAR).is_some_and(|m| !m.is_empty())
        {
            marked.push(title);
        }
        for child in element.children().unwrap_or_default() {
            walk(&child, depth + 1, marked);
        }
    }
    let mut marked = Vec::new();
    walk(menu_bar, 0, &mut marked);
    marked
}
