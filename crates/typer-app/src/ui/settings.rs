//! Окно глобальных настроек и настройки сессии (владелец: U2).
//!
//! Как `GlobalSettingsView` в Swift: форма работает с черновиком, а изменения
//! применяются сразу через `AppModel::apply_settings_edit`. Поля клиентов
//! (название, идентификатор, служебные окна) применяются, когда закончено
//! редактирование: потеря фокуса, Enter или закрытие окна. Пока поле клиента
//! в фокусе, остальные изменения идут без списка клиентов. Совпавшие сочетания
//! и клиенты с повторным или пустым идентификатором не применяются.
//!
//! Раздел «Запрос Touch ID или пароля» (учётные данные) виден, только когда на
//! этой ОС работают учётные данные.
//!
//! Начальный фокус, как `SettingsInitialFocus`: при открытии окна ни одно
//! текстовое поле не выбрано (фокус у корня формы).

mod chat_dialog;
mod hotkey;
pub(crate) mod widgets;

use std::collections::HashSet;

use gpui::{
    AnyElement, AppContext as _, ClickEvent, Context, Entity, FocusHandle, Focusable as _, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription,
    Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::{IconName, Sizable as _};
use typer_core::{
    CredentialAuthenticationMode, CredentialAuthenticationSettings, GlobalSettings, HotKey, HotKeyAction, Platform,
    RdpClient,
};
use typer_model::{
    AppModel, CONFIRM_THRESHOLD_RANGE, CONFIRM_THRESHOLD_STEP, EditableClient, HISTORY_LIMIT_RANGE,
    INACTIVE_DAYS_RANGE, has_invalid_clients, step_in_range, validate_recorded_hot_key,
};
use typer_platform::{HotKeyError, LoginItemError};

use crate::host::ModelHost;
use crate::i18n::format_number;
use crate::ui::{observe_host, theme};

/// Ширина полей клиента и места под кнопку удаления справа от них, px.
const INPUT_WIDTH: f32 = 280.0;
const REMOVE_SLOT_WIDTH: f32 = 28.0;

/// Одна строка списка клиентов: три поля ввода и флаг режимов клавиатуры.
struct ClientRow {
    name: Entity<InputState>,
    client_id: Entity<InputState>,
    titles: Entity<InputState>,
    has_keyboard_modes: bool,
    _subscriptions: Vec<Subscription>,
}

impl ClientRow {
    fn editable(&self, cx: &gpui::App) -> EditableClient {
        EditableClient {
            client_id: self.client_id.read(cx).value().to_string(),
            name: self.name.read(cx).value().to_string(),
            titles_text: self.titles.read(cx).value().to_string(),
            has_keyboard_modes: self.has_keyboard_modes,
        }
    }

    fn any_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        [&self.name, &self.client_id, &self.titles]
            .into_iter()
            .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }
}

pub struct SettingsView {
    host: Entity<ModelHost>,
    /// Черновик; список клиентов в нём не используется (см. `clients`).
    draft: GlobalSettings,
    clients: Vec<ClientRow>,
    /// Идёт запись сочетания этого действия.
    recording: Option<HotKeyAction>,
    hint: Option<String>,
    recorder_focus: [FocusHandle; 2],
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(host: Entity<ModelHost>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_host(&host, cx);
        let draft = host.read(cx).model().settings().clone();
        let focus_handle = cx.focus_handle();
        // Начальный фокус у корня формы, а не у первого текстового поля.
        focus_handle.focus(window, cx);
        let recorder_focus = [cx.focus_handle(), cx.focus_handle()];
        let mut subscriptions: Vec<Subscription> = recorder_focus
            .iter()
            .map(|handle| {
                cx.on_blur(handle, window, |this, _, cx| {
                    this.stop_recording(cx);
                })
            })
            .collect();
        // Закрытие окна: применить правки полей клиентов и снять запись сочетания.
        subscriptions.push(cx.on_release(|this, cx| {
            let edited = this.edited(cx);
            this.host.update(cx, |host, cx| {
                host.act(cx, |m| {
                    m.set_recording_hot_key(false);
                    m.apply_settings_edit(edited, true);
                });
            });
        }));
        let mut view = Self {
            host,
            draft,
            clients: Vec::new(),
            recording: None,
            hint: None,
            recorder_focus,
            focus_handle,
            _subscriptions: subscriptions,
        };
        let clients = view.draft.clients.clone();
        for client in &clients {
            let row = view.client_row(client, window, cx);
            view.clients.push(row);
        }
        view
    }

    fn client_row(&self, client: &RdpClient, window: &mut Window, cx: &mut Context<Self>) -> ClientRow {
        let editable = EditableClient::new(client);
        let i18n = self.host.read(cx).i18n().clone();
        let make = |placeholder: &str, text: String, window: &mut Window, cx: &mut Context<Self>| {
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder.to_owned())
                    .default_value(text)
            });
            let subscription = cx.subscribe_in(&state, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Blur => this.commit(true, cx),
                InputEvent::PressEnter { .. } => this.focus_handle.focus(window, cx),
                _ => {}
            });
            (state, subscription)
        };
        let (name, s1) = make(&i18n.tr("settings-client-name"), editable.name, window, cx);
        let (client_id, s2) = make(&i18n.tr("settings-client-id"), editable.client_id, window, cx);
        let (titles, s3) = make(&i18n.tr("settings-client-titles"), editable.titles_text, window, cx);
        ClientRow {
            name,
            client_id,
            titles,
            has_keyboard_modes: editable.has_keyboard_modes,
            _subscriptions: vec![s1, s2, s3],
        }
    }

    /// Черновик с клиентами из редактора.
    fn edited(&self, cx: &gpui::App) -> GlobalSettings {
        let mut settings = self.draft.clone();
        settings.clients = self.clients.iter().map(|c| c.editable(cx).result()).collect();
        settings
    }

    /// Применяет черновик. Клиенты входят, если ни одно их поле не в фокусе
    /// (или `force_clients`: редактирование только что закончено).
    fn commit(&mut self, force_clients: bool, cx: &mut Context<Self>) {
        let edited = self.edited(cx);
        self.host.update(cx, |host, cx| {
            host.act(cx, |m| m.apply_settings_edit(edited, force_clients));
        });
    }

    fn commit_in(&mut self, window: &Window, cx: &mut Context<Self>) {
        let editing = self.clients.iter().any(|c| c.any_focused(window, cx));
        self.commit(!editing, cx);
    }

    fn update_draft(&mut self, window: &mut Window, cx: &mut Context<Self>, change: impl FnOnce(&mut GlobalSettings)) {
        change(&mut self.draft);
        self.commit_in(window, cx);
        cx.notify();
    }

    // MARK: Клиенты

    fn add_client(&mut self, app: &typer_platform::AppInfo, window: &mut Window, cx: &mut Context<Self>) {
        let client = RdpClient {
            client_id: app.client_id.clone(),
            name: app.name.clone(),
            service_window_titles: Vec::new(),
            has_keyboard_modes: false,
        };
        let row = self.client_row(&client, window, cx);
        self.clients.push(row);
        self.focus_handle.focus(window, cx);
        self.commit(true, cx);
        cx.notify();
    }

    fn remove_client(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.clients.len() {
            self.clients.remove(index);
        }
        self.focus_handle.focus(window, cx);
        self.commit(true, cx);
        cx.notify();
    }

    fn set_client_modes(&mut self, index: usize, value: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.clients.get_mut(index) {
            row.has_keyboard_modes = value;
        }
        self.commit_in(window, cx);
        cx.notify();
    }

    // MARK: Запись сочетания

    fn toggle_recording(&mut self, action: HotKeyAction, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording == Some(action) {
            self.stop_recording(cx);
            self.focus_handle.focus(window, cx);
            return;
        }
        self.recording = Some(action);
        self.hint = None;
        self.recorder_focus[action_index(action)].focus(window, cx);
        self.host
            .update(cx, |host, cx| host.act(cx, |m| m.set_recording_hot_key(true)));
        cx.notify();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_none() {
            return;
        }
        self.hint = None;
        self.host
            .update(cx, |host, cx| host.act(cx, |m| m.set_recording_hot_key(false)));
        cx.notify();
    }

    fn hot_key_down(
        &mut self,
        action: HotKeyAction,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.recording != Some(action) {
            return;
        }
        cx.stop_propagation();
        let keystroke = &event.keystroke;
        if keystroke.key == "escape" {
            self.stop_recording(cx);
            self.focus_handle.focus(window, cx);
            return;
        }
        let i18n = self.host.read(cx).i18n().clone();
        let modifiers = hotkey::modifiers_of(keystroke.modifiers);
        let key = hotkey::recorded_key_name(keystroke);
        // Сначала проверяет модель (нужен Ctrl, Alt или Super), потом имя клавиши.
        let checked = validate_recorded_hot_key(key.clone().unwrap_or_default(), modifiers);
        match (checked, key) {
            (Err(_), _) => {
                self.hint = Some(i18n.tr(if Platform::current() == Platform::MacOs {
                    "settings-hotkey-need-mac"
                } else {
                    "settings-hotkey-need-other"
                }));
                cx.notify();
            }
            (Ok(_), None) => {
                self.hint = Some(i18n.tr("settings-hotkey-unknown-key"));
                cx.notify();
            }
            (Ok(hot_key), Some(_)) => {
                self.draft.hot_keys.set(action, hot_key);
                self.stop_recording(cx);
                self.focus_handle.focus(window, cx);
                self.commit_in(window, cx);
                cx.notify();
            }
        }
    }

    // MARK: Разделы

    fn clients_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let host = self.host.read(cx);
        let i18n = host.i18n().clone();
        let capabilities = host.model().capabilities();
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.clients.is_empty() {
            rows.push(
                widgets::caption(i18n.tr("settings-clients-empty"), cx)
                    .text_size(theme::text_body())
                    .into_any_element(),
            );
        }
        for (index, client) in self.clients.iter().enumerate() {
            // Все три поля одной ширины и с одним левым краем: справа у каждого
            // зарезервировано место под кнопку удаления, она есть только в первой строке.
            let field = |input: &Entity<InputState>, button: Option<Button>| {
                div()
                    .flex()
                    .items_center()
                    .gap(theme::space_xs())
                    .child(div().flex_none().w(px(INPUT_WIDTH)).child(Input::new(input)))
                    .child(div().flex_none().w(px(REMOVE_SLOT_WIDTH)).children(button))
            };
            let remove = Button::new(("remove-client", index))
                .icon(IconName::Close)
                .small()
                .ghost()
                .tooltip(i18n.tr("settings-client-remove"))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.remove_client(index, window, cx);
                }));
            let mut editor = div()
                .w_full()
                .flex()
                .flex_col()
                .child(widgets::labeled(
                    i18n.tr("settings-client-name"),
                    field(&client.name, Some(remove)),
                ))
                .child(widgets::labeled(
                    i18n.tr("settings-client-id"),
                    field(&client.client_id, None),
                ))
                .child(widgets::labeled(
                    i18n.tr("settings-client-titles"),
                    field(&client.titles, None),
                ));
            if capabilities.keyboard_mode {
                editor = editor.child(widgets::switch_row(
                    &format!("client-modes-{index}"),
                    i18n.tr("settings-client-modes"),
                    client.has_keyboard_modes,
                    move |this: &mut Self, value, window, cx| this.set_client_modes(index, value, window, cx),
                    cx,
                ));
            }
            rows.push(editor.into_any_element());
        }

        // «Добавить из запущенных приложений»: меню строится при открытии.
        let entity = cx.entity();
        let add_label = i18n.tr("settings-clients-add");
        let none_label = i18n.tr("settings-clients-add-none");
        let add = Button::new("add-client")
            .label(add_label)
            .small()
            .outline()
            .dropdown_caret(true)
            .dropdown_menu({
                let host = self.host.clone();
                move |menu, _, cx| {
                    let known: HashSet<String> = entity
                        .read(cx)
                        .clients
                        .iter()
                        .map(|c| c.client_id.read(cx).value().trim().to_owned())
                        .collect();
                    let apps: Vec<_> = host
                        .read(cx)
                        .model()
                        .running_applications()
                        .into_iter()
                        .filter(|app| !known.contains(&app.client_id))
                        .collect();
                    if apps.is_empty() {
                        return menu.item(PopupMenuItem::new(none_label.clone()).disabled(true));
                    }
                    apps.into_iter().fold(menu, |menu, app| {
                        let entity = entity.clone();
                        let label = app.name.clone();
                        menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                            entity.update(cx, |this, cx| this.add_client(&app, window, cx));
                        }))
                    })
                }
            });
        rows.push(div().w_full().flex().justify_center().child(add).into_any_element());
        rows
    }

    fn hot_key_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let host = self.host.read(cx);
        let i18n = host.i18n().clone();
        let errors: Vec<(HotKeyAction, HotKeyError)> = host.model().hot_key_errors().to_vec();
        let platform = Platform::current();
        let space = i18n.tr("settings-hotkey-space");
        let mut rows: Vec<AnyElement> = Vec::new();
        for action in HotKeyAction::ALL {
            let recording = self.recording == Some(action);
            let hot_key: &HotKey = self.draft.hot_keys.get(action);
            let text = if recording {
                i18n.tr("settings-hotkey-recording")
            } else {
                hotkey::format_hot_key(hot_key, platform, &space)
            };
            let title = i18n.tr(match action {
                HotKeyAction::TypeClipboard => "settings-hotkey-type-clipboard",
                HotKeyAction::TypeClipboardSecret => "settings-hotkey-type-clipboard-secret",
            });
            let index = action_index(action);
            let mut recorder = div()
                .id(("hot-key", index))
                .track_focus(&self.recorder_focus[index])
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    this.hot_key_down(action, event, window, cx);
                }))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle_recording(action, window, cx)),
                )
                .min_w(px(150.0))
                .px(theme::space_md())
                .py(px(4.0))
                .flex()
                .justify_center()
                .rounded(theme::radius_sm())
                .cursor_pointer()
                .bg(theme::control_background(cx))
                .text_color(theme::text(cx))
                .child(text);
            if recording {
                recorder = recorder.border_1().border_color(theme::accent(cx));
            }
            let mut controls = div().flex().items_center().gap(theme::space_sm());
            if recording {
                let hint = self
                    .hint
                    .clone()
                    .unwrap_or_else(|| i18n.tr("settings-hotkey-cancel-hint"));
                controls = controls.child(
                    div()
                        .text_size(theme::text_caption())
                        .text_color(theme::muted_text(cx))
                        .child(hint),
                );
            }
            controls = controls.child(recorder);
            let mut block = div().w_full().flex().flex_col().gap(theme::space_xs());
            block = block.child(widgets::labeled(title, controls));
            if let Some((_, error)) = errors.iter().find(|(a, _)| *a == action) {
                block = block.child(widgets::error_line(hot_key_error_text(&i18n, error), cx));
            }
            rows.push(block.into_any_element());
        }
        if self.draft.hot_keys.type_clipboard == self.draft.hot_keys.type_clipboard_secret {
            rows.push(widgets::error_line(i18n.tr("settings-hotkey-collide"), cx).into_any_element());
        }
        rows.push(widgets::caption(i18n.tr("settings-hotkeys-footer"), cx).into_any_element());
        rows
    }

    fn typing_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let host = self.host.read(cx);
        let i18n = host.i18n().clone();
        let capabilities = host.model().capabilities();
        let mut rows: Vec<AnyElement> = Vec::new();
        if capabilities.keyboard_mode {
            rows.push(
                widgets::switch_row(
                    "switch-keyboard-mode",
                    widgets::label_with_hint(
                        i18n.tr("settings-keyboard-mode"),
                        i18n.tr("settings-keyboard-mode-hint"),
                        cx,
                    ),
                    self.draft.switch_keyboard_mode,
                    |this: &mut Self, value, window, cx| {
                        this.update_draft(window, cx, |d| d.switch_keyboard_mode = value);
                    },
                    cx,
                )
                .into_any_element(),
            );
        }
        let threshold = self.draft.confirm_threshold;
        let range = CONFIRM_THRESHOLD_RANGE;
        let buttons = widgets::stepper(
            "confirm-threshold",
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                let value = step_in_range(threshold, false, CONFIRM_THRESHOLD_STEP, &CONFIRM_THRESHOLD_RANGE);
                this.update_draft(window, cx, |d| d.confirm_threshold = value);
            }),
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                let value = step_in_range(threshold, true, CONFIRM_THRESHOLD_STEP, &CONFIRM_THRESHOLD_RANGE);
                this.update_draft(window, cx, |d| d.confirm_threshold = value);
            }),
            threshold > *range.start(),
            threshold < *range.end(),
        );
        rows.push(
            widgets::stepper_row(
                "confirm-threshold",
                i18n.tr("settings-confirm-threshold"),
                i18n.chars_count(threshold as u64),
                buttons,
                cx,
            )
            .into_any_element(),
        );
        rows
    }

    fn history_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let i18n = self.host.read(cx).i18n().clone();
        let limit = self.draft.history_limit;
        let days = self.draft.inactive_chat_days;
        let limit_buttons = widgets::stepper(
            "history-limit",
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                let value = step_in_range(limit, false, 1, &HISTORY_LIMIT_RANGE);
                this.update_draft(window, cx, |d| d.history_limit = value);
            }),
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                let value = step_in_range(limit, true, 1, &HISTORY_LIMIT_RANGE);
                this.update_draft(window, cx, |d| d.history_limit = value);
            }),
            limit > *HISTORY_LIMIT_RANGE.start(),
            limit < *HISTORY_LIMIT_RANGE.end(),
        );
        let days_buttons = widgets::stepper(
            "inactive-days",
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                let value = days.saturating_sub(1).max(*INACTIVE_DAYS_RANGE.start());
                this.update_draft(window, cx, |d| d.inactive_chat_days = value);
            }),
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                let value = days.saturating_add(1).min(*INACTIVE_DAYS_RANGE.end());
                this.update_draft(window, cx, |d| d.inactive_chat_days = value);
            }),
            days > *INACTIVE_DAYS_RANGE.start(),
            days < *INACTIVE_DAYS_RANGE.end(),
        );
        let days_text = i18n.tr_with(
            "settings-days-count",
            [
                ("count", u64::from(days).into()),
                ("formatted", format_number(i18n.lang(), u64::from(days)).into()),
            ],
        );
        vec![
            widgets::stepper_row(
                "history-limit",
                i18n.tr("settings-history-limit"),
                format_number(i18n.lang(), limit as u64),
                limit_buttons,
                cx,
            )
            .into_any_element(),
            widgets::stepper_row(
                "inactive-days",
                i18n.tr("settings-inactive-days"),
                days_text,
                days_buttons,
                cx,
            )
            .into_any_element(),
        ]
    }

    /// Строки раздела «Запрос Touch ID или пароля macOS»: события, «всегда» и «никогда».
    fn credential_authentication_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let i18n = self.host.read(cx).i18n().clone();
        let auth = self.draft.credential_authentication;
        let events = auth.mode == CredentialAuthenticationMode::Events;
        let minutes = u64::from(CredentialAuthenticationSettings::INACTIVITY_MINUTES);
        let inactivity = i18n.tr_with("credentials-auth-inactivity", [("minutes", minutes.into())]);
        vec![
            widgets::switch_row_enabled(
                "auth-opening",
                i18n.tr("credentials-auth-opening"),
                auth.after_opening,
                events,
                |this: &mut Self, value, window, cx| {
                    this.update_draft(window, cx, |d| d.credential_authentication.after_opening = value);
                },
                cx,
            )
            .into_any_element(),
            widgets::switch_row_enabled(
                "auth-system-unlock",
                i18n.tr("credentials-auth-system-unlock"),
                auth.after_system_unlock,
                events,
                |this: &mut Self, value, window, cx| {
                    this.update_draft(window, cx, |d| d.credential_authentication.after_system_unlock = value);
                },
                cx,
            )
            .into_any_element(),
            widgets::switch_row_enabled(
                "auth-inactivity",
                inactivity,
                auth.after_inactivity,
                events,
                |this: &mut Self, value, window, cx| {
                    this.update_draft(window, cx, |d| d.credential_authentication.after_inactivity = value);
                },
                cx,
            )
            .into_any_element(),
            widgets::switch_row_enabled(
                "auth-always",
                i18n.tr("credentials-auth-always"),
                auth.mode == CredentialAuthenticationMode::Always,
                auth.mode != CredentialAuthenticationMode::Never,
                |this: &mut Self, value, window, cx| {
                    this.update_draft(window, cx, |d| {
                        d.credential_authentication.mode = if value {
                            CredentialAuthenticationMode::Always
                        } else {
                            CredentialAuthenticationMode::Events
                        };
                    });
                },
                cx,
            )
            .into_any_element(),
            widgets::switch_row_enabled(
                "auth-never",
                i18n.tr("credentials-auth-never"),
                auth.mode == CredentialAuthenticationMode::Never,
                auth.mode != CredentialAuthenticationMode::Always,
                |this: &mut Self, value, window, cx| {
                    this.update_draft(window, cx, |d| {
                        d.credential_authentication.mode = if value {
                            CredentialAuthenticationMode::Never
                        } else {
                            CredentialAuthenticationMode::Events
                        };
                    });
                },
                cx,
            )
            .into_any_element(),
        ]
    }

    fn login_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let host = self.host.read(cx);
        let i18n = host.i18n().clone();
        let error = host.model().login_item_error().cloned();
        let mut rows: Vec<AnyElement> = vec![
            widgets::switch_row(
                "launch-at-login",
                i18n.tr("settings-login"),
                self.draft.launch_at_login,
                |this: &mut Self, value, window, cx| this.update_draft(window, cx, |d| d.launch_at_login = value),
                cx,
            )
            .into_any_element(),
        ];
        if let Some(error) = error {
            let text = match &error {
                LoginItemError::Unsupported => i18n.tr("settings-login-error-unsupported"),
                LoginItemError::RequiresApproval => i18n.tr("settings-login-error-approval"),
                LoginItemError::Failed(message) => {
                    i18n.tr_with("settings-login-error-failed", [("message", message.as_str().into())])
                }
            };
            rows.push(widgets::error_line(text, cx).into_any_element());
        }
        rows
    }

    fn permission_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let host = self.host.read(cx);
        let i18n = host.i18n().clone();
        let state = host.model().permissions();
        let status = |granted: bool, cx: &gpui::App| {
            let (key, color) = if granted {
                ("settings-permission-granted", theme::status_open(cx))
            } else {
                ("settings-permission-missing", theme::warning(cx))
            };
            div().text_color(color).child(i18n.tr(key))
        };
        let mut rows: Vec<AnyElement> = vec![
            widgets::labeled(
                i18n.tr("settings-permission-accessibility"),
                status(state.accessibility, cx),
            )
            .into_any_element(),
            widgets::labeled(
                i18n.tr("settings-permission-input-monitoring"),
                status(state.input_monitoring, cx),
            )
            .into_any_element(),
        ];
        let buttons = div()
            .flex()
            .gap(theme::space_sm())
            .child(
                Button::new("request-permissions")
                    .label(i18n.tr("settings-permission-request"))
                    .small()
                    .outline()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.host
                            .update(cx, |host, cx| host.act(cx, AppModel::request_permissions));
                    })),
            )
            .child(
                Button::new("open-permission-settings")
                    .label(i18n.tr("settings-permission-open-settings"))
                    .small()
                    .outline()
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.host.read(cx).model().open_permission_settings();
                    })),
            );
        rows.push(div().w_full().flex().justify_end().child(buttons).into_any_element());
        rows
    }
}

fn action_index(action: HotKeyAction) -> usize {
    match action {
        HotKeyAction::TypeClipboard => 0,
        HotKeyAction::TypeClipboardSecret => 1,
    }
}

fn hot_key_error_text(i18n: &crate::i18n::I18n, error: &HotKeyError) -> String {
    match error {
        HotKeyError::Unsupported => i18n.tr("settings-hotkey-error-unsupported"),
        HotKeyError::Occupied => i18n.tr("settings-hotkey-error-occupied"),
        HotKeyError::UnknownKey(key) => {
            i18n.tr_with("settings-hotkey-error-unknown-key", [("key", key.as_str().into())])
        }
        HotKeyError::Failed(message) => {
            i18n.tr_with("settings-hotkey-error-failed", [("message", message.as_str().into())])
        }
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let host = self.host.read(cx);
        let i18n = host.i18n().clone();
        let capabilities = host.model().capabilities();
        let host_credentials = host.model().credentials_available();

        let invalid_clients =
            has_invalid_clients(&self.clients.iter().map(|c| c.editable(cx).result()).collect::<Vec<_>>());

        let mut form = div().w_full().flex().flex_col().pb(theme::space_xl());

        // Проблема файла настроек (Swift `settingsStorageIssue`).
        if let Some(issue) = host.model().settings_storage_issue() {
            form = form.child(
                widgets::error_line(i18n.storage_issue(&issue), cx)
                    .px(theme::space_md())
                    .pt(theme::space_lg()),
            );
        }

        // Клиенты.
        form = form
            .child(widgets::section_title(i18n.tr("settings-clients-title"), cx))
            .child(widgets::card(self.clients_section(cx), cx));
        if invalid_clients {
            form = form.child(
                widgets::error_line(i18n.tr("settings-clients-invalid"), cx)
                    .px(theme::space_md())
                    .pt(theme::space_sm()),
            );
        }
        form = form.child(widgets::footer(i18n.tr("settings-clients-footer"), cx));

        // Настройки новой сессии.
        let fields = widgets::chat_fields(
            "default-chat",
            self.draft.default_chat_settings,
            true,
            &i18n,
            |this: &mut Self, settings, window, cx| {
                this.update_draft(window, cx, |d| d.default_chat_settings = settings);
            },
            cx,
        );
        form = form
            .child(widgets::section_title(i18n.tr("settings-new-session-title"), cx))
            .child(widgets::card(fields, cx))
            .child(widgets::footer(i18n.tr("settings-new-session-footer"), cx));

        // Сочетания.
        if capabilities.hotkeys {
            form = form
                .child(widgets::section_title(i18n.tr("settings-hotkeys-title"), cx))
                .child(widgets::card(self.hot_key_rows(cx), cx));
        }

        // Набор и история.
        form = form
            .child(widgets::section_title(i18n.tr("settings-typing-title"), cx))
            .child(widgets::card(self.typing_rows(cx), cx))
            .child(widgets::section_title(i18n.tr("settings-history-title"), cx))
            .child(widgets::card(self.history_rows(cx), cx));

        // Запрос Touch ID или пароля: между историей и автозапуском, как в Swift.
        if host_credentials {
            form = form
                .child(widgets::section_title(i18n.tr("credentials-auth-title"), cx))
                .child(widgets::card(self.credential_authentication_rows(cx), cx))
                .child(widgets::footer(i18n.tr("credentials-auth-footer"), cx));
        }

        // Автозапуск и разрешения.
        if capabilities.login_item {
            form = form
                .child(div().h(theme::space_lg()))
                .child(widgets::card(self.login_rows(cx), cx));
        }
        if capabilities.permissions {
            form = form
                .child(widgets::section_title(i18n.tr("settings-permissions-title"), cx))
                .child(widgets::card(self.permission_rows(cx), cx))
                .child(widgets::footer(i18n.tr("settings-permissions-footer"), cx));
        }

        div()
            .id("settings")
            .size_full()
            .track_focus(&self.focus_handle)
            // Escape закрывает окно, как в Swift; пока пишется сочетание, его забирает запись.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, _cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() && this.recording.is_none()
                {
                    window.remove_window();
                }
            }))
            .bg(theme::window_background(cx))
            .text_color(theme::text(cx))
            .child(
                div()
                    .id("settings-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .px(theme::space_lg())
                    .child(form),
            )
    }
}

/// Открыть настройки сессии `chat_id` поверх главного окна. Вызывает шапка чата
/// (U1b) и контекстное меню строки (U1a).
pub fn open_chat_settings(host: &Entity<ModelHost>, chat_id: uuid::Uuid, window: &mut Window, cx: &mut gpui::App) {
    chat_dialog::open(host, chat_id, window, cx);
}
