//! Диалоги: подтверждение длинного текста, продолжение набора, список
//! закреплённых, ошибки и разрешения (владелец: U3).
//!
//! `DialogsHost` стоит в главном окне невидимым слоем. Диалоги открываются
//! через `window.open_dialog(cx, …)` из `gpui_component::WindowExt`; слой
//! диалогов даёт `Root`. Состояние берётся из модели (`pending_confirmation`
//! и др.), поэтому `DialogsHost` подписан на `ModelHost` и в `render` решает,
//! открыть ли диалог.

use gpui::{Context, Entity, IntoElement, Render, Window, div};

use crate::host::ModelHost;
use crate::ui::observe_host;

pub struct DialogsHost {
    #[allow(dead_code)]
    host: Entity<ModelHost>,
}

impl DialogsHost {
    pub fn new(host: Entity<ModelHost>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_host(&host, cx);
        Self { host }
    }
}

impl Render for DialogsHost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // Заглушка: пустой элемент без размера.
        div()
    }
}

/// Переход к сообщению из списка закреплённых: прокрутку делает чат.
pub type JumpToMessage = std::rc::Rc<dyn Fn(uuid::Uuid, &mut Window, &mut gpui::App)>;

/// Открыть список всех закреплённых сообщений сессии. Вызывает панель
/// закреплённых в чате (U1b); реализует U3. Выбор сообщения — прокрутка к нему
/// через `on_jump` (её делает чат).
#[allow(dead_code)] // до подключения в чате (U1b)
pub fn open_pinned_list(
    host: &Entity<ModelHost>,
    chat_id: uuid::Uuid,
    on_jump: JumpToMessage,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let _ = (host, chat_id, on_jump, window, cx);
}
