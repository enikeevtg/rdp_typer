//! Набор текста: запрос, прогресс и управление.

use std::sync::Arc;

use crate::services::Callback;
use thiserror::Error;
use typer_core::{ChatSettings, RdpClient, TypingStep};

/// Проверка, что набор идёт в нужное окно; `false` — набор прекращается.
/// Вызывается на потоке набора.
pub type FocusCheck = Arc<dyn Fn() -> bool + Send + Sync + 'static>;

/// Почему набор остановлен до конца.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopReason {
    /// Нажата клавиша.
    UserKey,
    /// Нажат модификатор.
    UserModifier,
    /// Клик мыши.
    MouseClick,
    /// Окно RDP потеряло фокус.
    FocusLost,
    /// Остановка через `stop()` («Стоп» в меню, кнопка).
    StopRequested,
}

/// Почему набор не начался или оборвался.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TypingError {
    #[error("набор уже идёт")]
    AlreadyTyping,
    /// Нет разрешения на отправку нажатий («Универсальный доступ»).
    #[error("нет разрешения на отправку нажатий")]
    PermissionDenied,
    #[error("окно клиента не впереди")]
    ClientNotFrontmost,
    #[error("не удалось переключить режим клавиатуры")]
    KeyboardModeFailed,
    /// Не удалось создать источник или событие клавиатуры.
    #[error("не удалось создать событие клавиатуры")]
    EventCreationFailed,
    /// Окно клиента запущено с повышенными правами, а мы нет: Windows (UIPI)
    /// не пускает в него синтетический ввод.
    #[error("окно клиента запущено с повышенными правами")]
    TargetElevated,
    #[error("набор не поддерживается на этой ОС")]
    Unsupported,
    #[error("ошибка набора: {0}")]
    Other(String),
}

/// Итог набора. Приложение переводит его в сохраняемый `DeliveryResult`
/// (строки нужны для совместимости истории 0.1.0) с локализованной причиной.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypingOutcome {
    Finished,
    Stopped { typed: usize, reason: StopReason },
    Failed(TypingError),
}

/// Прогресс набора: шагов выполнено и всего.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypingProgress {
    pub typed: usize,
    pub total: usize,
}

#[derive(Clone)]
pub struct TypingRequest {
    pub text: String,
    pub settings: ChatSettings,
    /// Клиент, окно которого впереди: у него читается и переключается режим клавиатуры.
    pub client: RdpClient,
    pub switch_keyboard_mode: bool,
    /// Набор по сочетанию: ждать, пока отпущены модификаторы.
    pub wait_for_modifier_release: bool,
    /// Готовые шаги учётных данных, в обход правил обычного текста.
    pub credential_steps: Option<Vec<TypingStep>>,
    /// При потере фокуса целевого окна набор прекращается.
    pub verify_focus: Option<FocusCheck>,
    /// Процесс окна клиента: бэкенды, умеющие адресовать процесс, шлют нажатия
    /// ему; `None` — в общий поток ввода системы.
    pub target_process: Option<u32>,
}

impl TypingRequest {
    pub fn new(text: impl Into<String>, settings: ChatSettings, client: RdpClient) -> Self {
        Self {
            text: text.into(),
            settings,
            client,
            switch_keyboard_mode: false,
            wait_for_modifier_release: false,
            credential_steps: None,
            verify_focus: None,
            target_process: None,
        }
    }
}

/// Управление идущим набором. Копируется; `stop` безопасен после конца набора.
#[derive(Clone)]
pub struct TypingHandle {
    stop: Arc<dyn Fn() + Send + Sync + 'static>,
}

impl TypingHandle {
    pub fn new(stop: impl Fn() + Send + Sync + 'static) -> Self {
        Self { stop: Arc::new(stop) }
    }

    /// Ручка, которая ничего не делает (набор не начался).
    pub fn inert() -> Self {
        Self::new(|| {})
    }

    pub fn stop(&self) {
        (self.stop)();
    }
}

impl std::fmt::Debug for TypingHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TypingHandle")
    }
}

/// Набор в окно, которое сейчас впереди. Любое физическое нажатие или клик
/// останавливает набор (`DeliveryResult::Stopped`).
pub trait Typist: Send + Sync {
    /// Идёт ли набор.
    fn is_typing(&self) -> bool;

    /// Начинает набор и сразу возвращается. `progress` вызывается по ходу,
    /// `done` — ровно один раз в конце (в том числе при ошибке запуска:
    /// `TypingOutcome::Failed`, например «уже идёт набор» или нет разрешения).
    fn start(
        &self,
        request: TypingRequest,
        progress: Arc<dyn Fn(TypingProgress) + Send + Sync>,
        done: Callback<TypingOutcome>,
    ) -> TypingHandle;

    /// Останавливает текущий набор, если он идёт.
    fn stop(&self);
}
