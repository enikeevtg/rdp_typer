//! Окно настроек одной RDP-сессии (аналог `ChatSettingsSheet`): перевод строки,
//! паузы и способ подключения. Изменения настроек сохраняются сразу; имя
//! устройства — по Enter, при потере фокуса и по кнопке «Готово».

use std::path::Path;

use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, Styled as _, Subscription, Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::dialog::DialogFooter;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::{IconName, Sizable as _, WindowExt as _};
use typer_core::{ChatSettings, ConnectionMethod, WINDOWS_APP_CLIENT_ID};
use uuid::Uuid;

use super::widgets;
use crate::host::ModelHost;
use crate::i18n::I18n;
use crate::ui::{observe_host, theme};

/// Открыть настройки сессии `chat_id` диалогом поверх окна.
pub fn open(host: &Entity<ModelHost>, chat_id: Uuid, window: &mut Window, cx: &mut gpui::App) {
    let title = host.read(cx).i18n().tr("settings-chat-window-title");
    let view = cx.new(|cx| ChatSettingsView::new(host.clone(), chat_id, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog.title(title.clone()).w(px(480.0)).child(view.clone())
    });
}

struct ChatSettingsView {
    host: Entity<ModelHost>,
    chat_id: Uuid,
    device: Entity<InputState>,
    /// Ошибка выбора файла или имени устройства.
    problem: Option<String>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl ChatSettingsView {
    fn new(host: Entity<ModelHost>, chat_id: Uuid, window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_host(&host, cx);
        let (name, placeholder) = {
            let host = host.read(cx);
            let name = host
                .model()
                .row(chat_id)
                .map_or_else(String::new, |r| r.chat.effective_connection_device_name().to_owned());
            (name, host.i18n().tr("settings-device-name"))
        };
        let device = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(placeholder);
            state = state.default_value(name);
            state
        });
        let subscription = cx.subscribe_in(&device, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => {
                this.save_device_name(cx);
                // Фокус уходит с поля, как «Enter» в Swift.
                this.focus_handle.focus(window, cx);
            }
            InputEvent::Blur => {
                this.save_device_name(cx);
            }
            _ => {}
        });
        // Как `SettingsInitialFocus`: поле имени не должно захватить фокус при открытии.
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        Self {
            host,
            chat_id,
            device,
            problem: None,
            focus_handle,
            _subscriptions: vec![subscription],
        }
    }

    fn set_settings(&mut self, settings: ChatSettings, _: &mut Window, cx: &mut Context<Self>) {
        let id = self.chat_id;
        self.host
            .update(cx, |host, cx| host.act(cx, |m| m.update_chat_settings(settings, id)));
    }

    fn method(&self, cx: &Context<Self>) -> Option<ConnectionMethod> {
        self.host
            .read(cx)
            .model()
            .row(self.chat_id)
            .map(|r| r.chat.effective_connection_method())
    }

    fn set_method(&mut self, method: ConnectionMethod, cx: &mut Context<Self>) {
        let name = self.device.read(cx).value();
        let id = self.chat_id;
        self.host.update(cx, |host, cx| {
            host.act(cx, |m| m.update_connection_method(method, Some(name.as_ref()), id));
        });
        self.problem = None;
        cx.notify();
    }

    /// Сохраняет имя устройства; пустое имя — ошибка. `true`, если всё в порядке.
    fn save_device_name(&mut self, cx: &mut Context<Self>) -> bool {
        if self.method(cx) != Some(ConnectionMethod::SavedDevice) {
            return true;
        }
        let name = self.device.read(cx).value();
        if name.trim().is_empty() {
            self.problem = Some(self.host.read(cx).i18n().tr("settings-device-empty"));
            cx.notify();
            return false;
        }
        self.problem = None;
        self.set_method(ConnectionMethod::SavedDevice, cx);
        true
    }

    fn choose_file(window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| this.bind_file(Some(&path), cx));
        })
        .detach();
    }

    fn bind_file(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        if let Some(path) = path
            && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rdp"))
        {
            self.problem = Some(self.host.read(cx).i18n().tr("settings-file-not-rdp"));
            cx.notify();
            return;
        }
        let id = self.chat_id;
        self.host.update(cx, |host, cx| {
            host.act(cx, |m| m.update_connection_file(path, id));
        });
        self.problem = None;
        cx.notify();
    }

    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.save_device_name(cx) {
            window.close_dialog(cx);
        }
    }
}

impl ChatSettingsView {
    /// Строки раздела «Подключение»: способ запуска и имя устройства или файл `.rdp`.
    fn connection_rows(
        &self,
        i18n: &I18n,
        method: ConnectionMethod,
        device_allowed: bool,
        file_allowed: bool,
        file_path: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut connection_rows = Vec::new();
        if device_allowed && file_allowed {
            let current = if method == ConnectionMethod::SavedDevice {
                i18n.tr("settings-connection-device")
            } else {
                i18n.tr("settings-connection-file")
            };
            let entity = cx.entity();
            let (device_label, file_label) = (
                i18n.tr("settings-connection-device"),
                i18n.tr("settings-connection-file"),
            );
            let picker = Button::new("connection-method")
                .label(current)
                .small()
                .outline()
                .dropdown_caret(true)
                .dropdown_menu(move |menu, _, _| {
                    let item = |label: &str, value: ConnectionMethod| {
                        let entity = entity.clone();
                        PopupMenuItem::new(label.to_owned())
                            .checked(value == method)
                            .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.set_method(value, cx)))
                    };
                    menu.item(item(&device_label, ConnectionMethod::SavedDevice))
                        .item(item(&file_label, ConnectionMethod::File))
                });
            connection_rows.push(widgets::labeled(i18n.tr("settings-connection-method"), picker).into_any_element());
        }
        if method == ConnectionMethod::SavedDevice && device_allowed {
            connection_rows.push(
                widgets::labeled(
                    i18n.tr("settings-device-name"),
                    div().w(px(260.0)).child(Input::new(&self.device)),
                )
                .into_any_element(),
            );
            connection_rows.push(widgets::caption(i18n.tr("settings-device-hint"), cx).into_any_element());
        } else if file_allowed {
            let name = file_path.map(|p| {
                std::path::Path::new(p)
                    .file_name()
                    .map_or_else(|| p.to_owned(), |n| n.to_string_lossy().into_owned())
            });
            let mut controls = div().flex().items_center().gap(theme::space_sm());
            controls = controls.child(
                div()
                    .max_w(px(200.0))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_color(theme::muted_text(cx))
                    .child(name.unwrap_or_else(|| i18n.tr("settings-file-none"))),
            );
            controls = controls.child(
                Button::new("choose-file")
                    .label(i18n.tr("settings-file-choose"))
                    .small()
                    .outline()
                    .on_click(cx.listener(|_, _: &ClickEvent, window, cx| Self::choose_file(window, cx))),
            );
            if file_path.is_some() {
                controls = controls.child(
                    Button::new("clear-file")
                        .icon(IconName::Close)
                        .small()
                        .ghost()
                        .tooltip(i18n.tr("settings-file-clear"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.bind_file(None, cx))),
                );
            }
            connection_rows.push(widgets::labeled(i18n.tr("settings-file-label"), controls).into_any_element());
            connection_rows.push(widgets::caption(i18n.tr("settings-file-hint"), cx).into_any_element());
        }
        connection_rows
    }
}

impl Render for ChatSettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let host = self.host.read(cx);
        let i18n = host.i18n().clone();
        let capabilities = host.model().capabilities();
        let Some(row) = host.model().row(self.chat_id) else {
            return div().into_any_element();
        };
        let chat = &row.chat;
        let settings = chat.settings;
        let is_windows_app = chat.client_id == WINDOWS_APP_CLIENT_ID;
        let method = chat.effective_connection_method();
        let file_path = chat.connection_file_path.clone();
        let title = if chat.title.is_empty() {
            i18n.tr("settings-chat-fallback-title")
        } else {
            chat.title.clone()
        };

        // Способы запуска, допустимые для клиента и ОС.
        let device_allowed = is_windows_app && capabilities.launch_saved_device;
        let file_allowed = capabilities.launch_file;

        let connection_rows =
            self.connection_rows(&i18n, method, device_allowed, file_allowed, file_path.as_deref(), cx);

        let fields = widgets::chat_fields(
            "chat",
            settings,
            false,
            &i18n,
            |this: &mut Self, settings, window, cx| this.set_settings(settings, window, cx),
            cx,
        );

        let mut body = div()
            .id("chat-settings")
            .w_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus_handle)
            .child(widgets::section_title(title, cx).pt(px(0.0)))
            .child(widgets::card(fields, cx))
            .child(widgets::footer(i18n.tr("settings-chat-saved"), cx));
        if !connection_rows.is_empty() {
            body = body
                .child(widgets::section_title(i18n.tr("settings-connection-title"), cx))
                .child(widgets::card(connection_rows, cx));
        }
        if let Some(problem) = &self.problem {
            body = body.child(
                widgets::error_line(SharedString::from(problem.clone()), cx)
                    .px(theme::space_md())
                    .pt(theme::space_sm()),
            );
        }
        body.child(
            DialogFooter::new().pt(theme::space_lg()).child(
                Button::new("done")
                    .label(i18n.tr("settings-done"))
                    .primary()
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.done(window, cx))),
            ),
        )
        .into_any_element()
    }
}
