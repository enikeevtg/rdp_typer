//! Окно глобальных настроек, настройки чата, запись сочетания (владелец: U2).

use gpui::{Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window, div};

use crate::host::ModelHost;
use crate::ui::{observe_host, theme};

pub struct SettingsView {
    host: Entity<ModelHost>,
}

impl SettingsView {
    pub fn new(host: Entity<ModelHost>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_host(&host, cx);
        Self { host }
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Заглушка: экран заменит владелец файла.
        div()
            .size_full()
            .p(theme::space_md())
            .text_color(theme::muted_text(cx))
            .child(self.host.read(cx).i18n().tr("placeholder"))
    }
}
