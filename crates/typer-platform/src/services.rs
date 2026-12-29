//! Трейты служб. Модель асинхронности — в документации крейта.

use std::sync::Arc;

use crate::error::{
    AuthError, HotKeyError, KeyboardModeError, LaunchError, LoginItemError, SecretKeyError, WindowLookupError,
};
use typer_core::{CredentialSession, HotKeyAction, HotKeyBindings, RdpClient, SessionWindow, WindowRef};

/// Результат долгой операции. Бэкенд вызывает его ровно один раз, на любом потоке.
pub type Callback<T> = Box<dyn FnOnce(T) + Send + 'static>;

/// Повторяемое уведомление без данных. Вызывается на любом потоке.
pub type Notify = Arc<dyn Fn() + Send + Sync + 'static>;

/// Приложение, запущенное в ОС.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    pub process: u32,
    /// Идентификатор клиента: bundle ID, имя исполняемого файла или `WM_CLASS`.
    pub client_id: String,
    pub name: String,
}

/// Окна сессий RDP-клиентов.
pub trait WindowService: Send + Sync {
    /// Задаёт настроенные клиенты и перечитывает окна.
    fn configure(&self, clients: Vec<RdpClient>);

    /// Открытые окна сессий настроенных клиентов, без служебных.
    fn sessions(&self) -> Vec<SessionWindow>;

    /// Список сессий изменился. Заменяет прежний обработчик.
    fn set_on_change(&self, on_change: Notify);

    /// Сессия, окно которой сейчас впереди; `None` — впереди не окно сессии.
    fn frontmost_session(&self) -> Option<SessionWindow>;

    /// Приложение, которое сейчас впереди; `None` — неизвестно.
    fn frontmost_application(&self) -> Option<AppInfo> {
        None
    }

    /// Обычные (видимые пользователю) запущенные приложения, кроме нашего:
    /// без повторов по `client_id`, по имени. Для «добавить клиента из запущенных».
    fn running_applications(&self) -> Vec<AppInfo> {
        Vec::new()
    }

    /// Процесс клиента, которому принадлежит окно: для `TypingRequest::target_process`.
    /// `None` — неизвестно или ОС не адресует события процессу.
    fn process_of(&self, _window: WindowRef) -> Option<u32> {
        None
    }

    /// Проверка целевого окна во время набора. Список сессий не меняется.
    fn is_focused(&self, window: WindowRef, session: &CredentialSession) -> bool {
        self.frontmost_session()
            .is_some_and(|f| f.window == Some(window) && f.client_id == session.client_id && f.title == session.title)
    }

    /// Выводит запомненное окно вперёд; `Ok` — окно в фокусе.
    fn raise(&self, window: WindowRef, done: Callback<Result<(), WindowLookupError>>);

    /// Находит ещё не запомненное окно по заголовку, выводит вперёд и
    /// проверяет фокус.
    fn raise_window_titled(&self, title: &str, client_id: &str, done: Callback<Result<WindowRef, WindowLookupError>>);

    /// Поднимает сессию: по ссылке, если она есть, иначе по заголовку.
    fn raise_session(&self, session: &SessionWindow, done: Callback<Result<WindowRef, WindowLookupError>>) {
        match session.window {
            Some(window) => self.raise(window, Box::new(move |result| done(result.map(|()| window)))),
            None => self.raise_window_titled(&session.title, &session.client_id, done),
        }
    }
}

/// Режим клавиатуры клиента.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyboardModeKind {
    Unicode,
    Scancode,
}

/// Чтение и переключение режима клавиатуры клиента (Windows App на macOS).
pub trait KeyboardMode: Send + Sync {
    /// Текущий режим клиента, окно которого впереди; `None` — не прочитался
    /// или у клиента нет режимов.
    fn current(&self, client: &RdpClient) -> Option<KeyboardModeKind>;

    /// Включает режим (сочетанием или пунктом меню).
    fn set(&self, client: &RdpClient, mode: KeyboardModeKind) -> Result<(), KeyboardModeError>;
}

/// Глобальные сочетания.
pub trait HotKeys: Send + Sync {
    /// Перерегистрирует оба сочетания. Возвращает ошибки по действиям;
    /// пустой список — всё зарегистрировано. `handler` вызывается на любом потоке.
    fn register(
        &self,
        bindings: &HotKeyBindings,
        handler: Arc<dyn Fn(HotKeyAction) + Send + Sync>,
    ) -> Vec<(HotKeyAction, HotKeyError)>;
}

/// Буфер обмена (на ОС, где GPUI читает его сам, бэкенд может не поддерживать).
pub trait Clipboard: Send + Sync {
    fn read_string(&self) -> Option<String>;
}

/// Запуск подключения закрытой сессии.
pub trait ConnectionLauncher: Send + Sync {
    /// Передаёт файл подключения (`.rdp`) установленному клиенту.
    fn launch_file(&self, path: &std::path::Path, client_id: &str, done: Callback<Result<(), LaunchError>>);

    /// Открывает сохранённое устройство клиента (Windows App) по имени.
    fn launch_saved_device(&self, name: &str, done: Callback<Result<(), LaunchError>>);
}

/// Хранилище 256-битного ключа шифрования учётных данных.
/// Совместимо с `typer_store::KeyProvider` через `|create| store.key(create)`.
pub trait SecretKeyStore: Send + Sync {
    /// `create` — ключа может ещё не быть и его нужно создать.
    fn key(&self, create: bool) -> Result<[u8; 32], SecretKeyError>;
}

/// Исход подтверждения доступа.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthOutcome {
    Granted,
    /// Пользователь отказался или отменил.
    Cancelled,
}

/// Подтверждение доступа к учётным данным (Touch ID или пароль).
pub trait UserAuth: Send + Sync {
    /// `reason` — текст запроса, готовит приложение (перевод).
    fn authenticate(&self, reason: &str, done: Callback<Result<AuthOutcome, AuthError>>);

    /// Отменяет текущий запрос; `done` получит `Cancelled`.
    fn cancel(&self);
}

/// Разрешения ОС.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PermissionState {
    /// «Универсальный доступ» (macOS): набор, окна, меню клиента.
    pub accessibility: bool,
    /// «Мониторинг ввода» (macOS): остановка по физическому вводу.
    pub input_monitoring: bool,
}

impl PermissionState {
    pub const ALL_GRANTED: Self = Self {
        accessibility: true,
        input_monitoring: true,
    };

    pub fn all_granted(&self) -> bool {
        self.accessibility && self.input_monitoring
    }
}

pub trait Permissions: Send + Sync {
    fn state(&self) -> PermissionState;

    /// Состояние изменилось (бэкенд проверяет его сам).
    fn set_on_change(&self, on_change: Notify);

    /// Показывает системный запрос разрешений.
    fn request(&self);

    fn open_system_settings(&self);
}

/// Автозапуск при входе в систему.
pub trait LoginItem: Send + Sync {
    fn is_enabled(&self) -> bool;
    fn set_enabled(&self, enabled: bool) -> Result<(), LoginItemError>;
}

/// Надписи меню значка; переводит приложение.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusLabels {
    pub open_window: String,
    pub open_settings: String,
    pub stop: String,
    pub quit: String,
}

/// Значок в строке меню или трее.
pub trait StatusIndicator: Send + Sync {
    fn set_labels(&self, labels: StatusLabels);
    fn set_on_open_window(&self, handler: Notify);
    fn set_on_open_settings(&self, handler: Notify);
    fn set_on_stop(&self, handler: Notify);
    fn show_progress(&self, typed: usize, total: usize);
    fn show_idle(&self);
}

/// События ОС вне окон приложения. Живёт отдельно от [`crate::Backend`]: модель
/// о них не знает, приложение само решает, что с ними делать.
pub trait SystemEvents: Send + Sync {
    /// Экран заблокирован или сменился активный пользователь: учётные данные
    /// надо закрыть. Заменяет прежний обработчик. Регистрация может идти с
    /// любого потока; `handler` зовётся на любом потоке.
    fn set_on_session_lock(&self, handler: Notify);
}
