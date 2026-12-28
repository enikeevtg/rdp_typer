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
