//! Учётные данные: кнопка с ключом и меню записей ([`CredentialKey`]) и окно
//! редактора ([`CredentialEditorView`]); порт `CredentialViews.swift`.
//!
//! Окно редактора показывает состояние `AppModel::credential_editor`. Поля
//! ввода (название, логин, пароль) живут только пока доступ открыт: при
//! блокировке они уничтожаются вместе с введённым в них текстом, окно
//! показывает «Учётные данные заблокированы», а правки остаются в модели.
//! Логин и пароль скрыты, пока их не открыла кнопка с глазом; модель сама
//! скрывает их при смене записи и блокировке.

mod icons;
mod key;

pub use key::CredentialKey;

use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, InteractiveElement as _, IntoElement,
    KeyDownEvent, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Window, div, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_component::switch::Switch;
use gpui_component::tooltip::Tooltip;
use gpui_component::{Disableable as _, Sizable as _};
use typer_core::{Credential, CredentialTransition};
use typer_model::{AppModel, CredentialAccessState, CredentialField};
use uuid::Uuid;

use crate::host::ModelHost;
use crate::i18n::I18n;
use crate::ui::chat::localize;
use crate::ui::settings::widgets;
use crate::ui::{observe_host, theme};

/// Ширина списка записей слева.
const LIST_WIDTH: f32 = 200.0;
/// Высота строки списка.
const LIST_ROW: f32 = 28.0;
/// Ширина поля названия и полей логина и пароля (там ещё кнопка глаза).
const NAME_WIDTH: f32 = 210.0;
const SECRET_WIDTH: f32 = 262.0;

/// Поля ввода выбранной записи.
struct Fields {
    /// Запись, для которой созданы поля; `Uuid::nil` — записи нет, форма выключена.
    record: Uuid,
    name: Entity<InputState>,
    login: Entity<InputState>,
    password: Entity<InputState>,
    /// Скрыт ли текст в полях логина и пароля сейчас.
    masked: [bool; 2],
    _subscriptions: Vec<Subscription>,
}

pub struct CredentialEditorView {
    host: Entity<ModelHost>,
    fields: Option<Fields>,
    /// Ошибка последнего сохранения или удаления: показывается под полями.
    error: Option<String>,
    focus: gpui::FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl CredentialEditorView {
    pub fn new(host: Entity<ModelHost>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_host(&host, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // Окно закрыто: правки без сохранения пропадают, как в Swift (`closeCredentialSettings`).
        let release_host = host.clone();
        let session = host
            .read(cx)
            .model()
            .credential_editor()
            .map(|editor| editor.session().clone());
        let release = cx.on_release(move |_, cx| {
            release_host.update(cx, |host, cx| {
                // Окно могло быть закрыто после того, как редактор открыли для другой сессии.
                let same = host.model().credential_editor().map(|e| e.session().clone()) == session;
                if same {
                    host.act(cx, AppModel::close_credential_editor);
                }
            });
        });
        Self {
            host,
            fields: None,
            error: None,
            focus,
            _subscriptions: vec![release],
        }
    }

    fn act<R>(&self, cx: &mut App, f: impl FnOnce(&mut AppModel) -> R) -> R {
        self.host.update(cx, |host, cx| host.act(cx, f))
    }

    /// Поля под выбранную запись: пересоздаются при смене записи, уничтожаются без доступа.
    fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.read(cx);
        let model = host.model();
        let unlocked = model.credential_access() == CredentialAccessState::Unlocked;
        let record = model
            .credential_editor()
            .filter(|_| unlocked)
            .and_then(|editor| editor.selected_record().cloned());
        let want = unlocked.then(|| record.as_ref().map_or(Uuid::nil(), |r| r.id));
        let (shows_login, shows_password) = model
            .credential_editor()
            .map_or((false, false), |e| (e.shows_login(), e.shows_password()));
        if self.fields.as_ref().map(|f| f.record) != want {
            // Старые поля уходят, а с ними и пароль в их буферах.
            self.fields = want.map(|_| self.make_fields(record.as_ref(), window, cx));
        }
        // Логин и пароль видны только когда модель их открыла.
        if let Some(fields) = &mut self.fields {
            let inputs = [(&fields.login, shows_login), (&fields.password, shows_password)];
            for (index, (input, shown)) in inputs.into_iter().enumerate() {
                if fields.masked[index] == shown {
                    fields.masked[index] = !shown;
                    input.update(cx, |state, cx| state.set_masked(!shown, window, cx));
                }
            }
        }
    }

    fn make_fields(&self, record: Option<&Credential>, window: &mut Window, cx: &mut Context<Self>) -> Fields {
        let blank = Credential::default();
        let shown = record.unwrap_or(&blank);
        let (shows_login, shows_password) = self
            .host
            .read(cx)
            .model()
            .credential_editor()
            .map_or((false, false), |e| (e.shows_login(), e.shows_password()));
        let make = |text: &str, masked: bool, window: &mut Window, cx: &mut Context<Self>| {
            let state = cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(text.to_owned())
                    .masked(masked)
            });
            let subscription = cx.subscribe_in(&state, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.fields_changed(cx),
                InputEvent::PressEnter { .. } => this.apply(window, cx),
                _ => {}
            });
            (state, subscription)
        };
        let (name, s1) = make(&shown.name, false, window, cx);
        let (login, s2) = make(&shown.login, !shows_login, window, cx);
        let (password, s3) = make(&shown.password, !shows_password, window, cx);
        Fields {
            record: record.map_or(Uuid::nil(), |r| r.id),
            name,
            login,
            password,
            masked: [!shows_login, !shows_password],
            _subscriptions: vec![s1, s2, s3],
        }
    }

    /// Текст в полях изменился: переносим его в запись модели.
    fn fields_changed(&mut self, cx: &mut Context<Self>) {
        let Some(fields) = &self.fields else { return };
        let (name, login, password) = (
            fields.name.read(cx).value().to_string(),
            fields.login.read(cx).value().to_string(),
            fields.password.read(cx).value().to_string(),
        );
        self.edit(cx, move |record| {
            record.name = name;
            record.login = login;
            record.password = password;
        });
    }

    /// Правка выбранной записи; закрытый доступ правку отбрасывает.
    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Credential)) {
        self.act(cx, |model| {
            if !model.note_credential_activity() {
                return;
            }
            let Some(mut record) = model
                .credential_editor()
                .and_then(|editor| editor.selected_record().cloned())
            else {
                return;
            };
            let before = record.clone();
            change(&mut record);
            if record != before {
                model.update_credential(record);
            }
        });
    }

    fn select(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.error = None;
        self.act(cx, |model| {
            model.note_credential_activity();
            model.select_credential(Some(id));
        });
    }

    fn start_adding(&mut self, cx: &mut Context<Self>) {
        let allowed = self.act(cx, AppModel::note_credential_activity);
        if allowed {
            self.error = None;
            self.act(cx, AppModel::start_adding_credential);
        }
    }

    fn remove(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let result = self.act(cx, |model| model.remove_credential(id));
        self.error = result
            .err()
            .map(|e| localize::credential_error(self.host.read(cx).i18n(), &e));
        cx.notify();
    }

    fn apply(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let result = self.act(cx, AppModel::save_credential_selection);
        self.error = result
            .err()
            .map(|e| localize::credential_error(self.host.read(cx).i18n(), &e));
        cx.notify();
    }

    fn toggle_revealed(&mut self, field: CredentialField, cx: &mut Context<Self>) {
        self.act(cx, |model| {
            if !model.note_credential_activity() {
                return;
            }
            let Some(editor) = model.credential_editor() else {
                return;
            };
            let shown = match field {
                CredentialField::Login => editor.shows_login(),
                CredentialField::Password => editor.shows_password(),
            };
            model.set_credential_revealed(field, !shown);
        });
    }

    // MARK: Отрисовка

    fn render_locked(i18n: &I18n, cx: &App) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(theme::space_sm())
            .text_color(theme::muted_text(cx))
            .child(icons::lock().size(px(36.0)))
            .child(
                div()
                    .text_size(theme::text_title())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::text(cx))
                    .child(i18n.tr("credentials-locked-title")),
            )
            .child(
                div()
                    .text_size(theme::text_body())
                    .child(i18n.tr("credentials-locked-description")),
            )
            .into_any_element()
    }

    fn render_list(&self, i18n: &I18n, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let host = self.host.read(cx);
        let Some(editor) = host.model().credential_editor() else {
            return div().into_any_element();
        };
        let selected = editor.selected_id();
        let rows = editor.choices().into_iter().enumerate().map(|(ix, choice)| {
            let id = choice.id;
            let name = if choice.name.is_empty() {
                i18n.tr("credentials-new-record-name")
            } else {
                choice.name.clone()
            };
            let tip = SharedString::from(i18n.tr_with("credentials-delete-record", [("name", name.as_str().into())]));
            let mut row = div()
                .id(ElementId::from(("credential-row", ix)))
                .flex_none()
                .h(px(LIST_ROW))
                .px(px(8.0))
                .flex()
                .items_center()
                .gap(px(4.0))
                .rounded(theme::radius_sm())
                .cursor_pointer()
                .text_size(theme::text_body())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select(id, cx)));
            row = if selected == Some(id) {
                row.bg(theme::selected_background(cx))
            } else {
                row.hover(|s| s.bg(theme::hover_background(cx)))
            };
            let trash = div()
                .id(ElementId::from(("credential-delete", ix)))
                .flex_none()
                .size(px(22.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme::radius_sm())
                .cursor_pointer()
                .hover(|s| s.bg(theme::hover_background(cx)))
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.remove(id, cx);
                }))
                .child(icons::trash().size_3p5().text_color(theme::muted_text(cx)));
            row.child(div().flex_1().min_w_0().truncate().child(name)).child(trash)
        });
        let add_tip = SharedString::from(i18n.tr("credentials-new-record"));
        let add = div()
            .id("credential-add")
            .flex_none()
            .h(px(LIST_ROW))
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::radius_sm())
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover_background(cx)))
            .tooltip(move |window, cx| Tooltip::new(add_tip.clone()).build(window, cx))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.start_adding(cx)))
            .child(icons::plus().size_4().text_color(theme::muted_text(cx)));
        div()
            .id("credential-list")
            .w(px(LIST_WIDTH))
            .h_full()
            .flex_none()
            .overflow_y_scroll()
            .p(theme::space_sm())
            .flex()
            .flex_col()
            .gap(px(2.0))
            .bg(theme::sidebar_background(cx))
            .border_r_1()
            .border_color(theme::border(cx))
            .children(rows)
            .child(add)
            .into_any_element()
    }

    /// Поле с глазом: логин и пароль скрыты, пока их не открыли.
    #[allow(clippy::too_many_arguments, clippy::unused_self)] // собирается из полей формы в одном месте
    fn secret_field(
        &self,
        id: &'static str,
        input: &Entity<InputState>,
        field: CredentialField,
        shown: bool,
        enabled: bool,
        i18n: &I18n,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = match (field, shown) {
            (CredentialField::Login, false) => "credentials-show-login",
            (CredentialField::Login, true) => "credentials-hide-login",
            (CredentialField::Password, false) => "credentials-show-password",
            (CredentialField::Password, true) => "credentials-hide-password",
        };
        div()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(div().w(px(SECRET_WIDTH)).child(Input::new(input).disabled(!enabled)))
            .child(
                Button::new(id)
                    .icon(if shown { icons::eye_off() } else { icons::eye() })
                    .ghost()
                    .small()
                    .disabled(!enabled)
                    .tooltip(i18n.tr(key))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_revealed(field, cx))),
            )
    }
}

impl CredentialEditorView {
    /// Выбор из трёх нажатий после поля.
    #[allow(clippy::unused_self)]
    fn transition_picker(
        &self,
        id: &'static str,
        current: CredentialTransition,
        enabled: bool,
        set: fn(&mut Credential, CredentialTransition),
        i18n: &I18n,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let entity = cx.entity();
        let label = |value: CredentialTransition| {
            i18n.tr(match value {
                CredentialTransition::Tab => "credentials-transition-tab",
                CredentialTransition::Enter => "credentials-transition-enter",
                CredentialTransition::None => "credentials-transition-none",
            })
        };
        let labels: Vec<(CredentialTransition, String)> =
            CredentialTransition::ALL.iter().map(|v| (*v, label(*v))).collect();
        Button::new(id)
            .label(label(current))
            .small()
            .outline()
            .dropdown_caret(true)
            .disabled(!enabled)
            .dropdown_menu(move |menu, _, _| {
                labels.iter().fold(menu, |menu, (value, text)| {
                    let (entity, value) = (entity.clone(), *value);
                    menu.item(
                        PopupMenuItem::new(text.clone())
                            .checked(value == current)
                            .on_click(move |_, _, cx| entity.update(cx, |this, cx| this.edit(cx, |r| set(r, value)))),
                    )
                })
            })
    }

    /// Строка с переключателем.
    #[allow(clippy::unused_self)]
    fn switch(
        &self,
        id: &'static str,
        checked: bool,
        enabled: bool,
        set: fn(&mut Credential, bool),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        Switch::new(id)
            .checked(checked)
            .disabled(!enabled)
            .on_click(cx.listener(move |this, value: &bool, _, cx| {
                let value = *value;
                this.edit(cx, |r| set(r, value));
            }))
    }

    #[allow(clippy::too_many_lines)] // разметка формы целиком
    fn render_form(&self, i18n: &I18n, cx: &mut Context<Self>) -> AnyElement {
        let host = self.host.read(cx);
        let Some(editor) = host.model().credential_editor() else {
            return div().into_any_element();
        };
        let record = editor.selected_record().cloned();
        let creating = editor.is_creating();
        let (shows_login, shows_password) = (editor.shows_login(), editor.shows_password());
        let Some(fields) = &self.fields else {
            return div().into_any_element();
        };
        let (name, login, password) = (fields.name.clone(), fields.login.clone(), fields.password.clone());
        let enabled = record.is_some();
        let value = record.unwrap_or_default();
        let apply_label = if enabled && !creating {
            i18n.tr("credentials-apply")
        } else {
            i18n.tr("credentials-add")
        };

        let rows: Vec<AnyElement> = vec![
            widgets::labeled(
                i18n.tr("credentials-field-name"),
                div().w(px(NAME_WIDTH)).child(Input::new(&name).disabled(!enabled)),
            )
            .into_any_element(),
            widgets::labeled(
                i18n.tr("credentials-field-login"),
                self.secret_field(
                    "reveal-login",
                    &login,
                    CredentialField::Login,
                    shows_login,
                    enabled,
                    i18n,
                    cx,
                ),
            )
            .into_any_element(),
            widgets::labeled(
                i18n.tr("credentials-field-types-login"),
                self.switch("types-login", value.types_login, enabled, |r, v| r.types_login = v, cx),
            )
            .into_any_element(),
            widgets::labeled(
                i18n.tr("credentials-field-after-login"),
                self.transition_picker(
                    "after-login",
                    value.after_login,
                    enabled && value.types_login,
                    |r, v| r.after_login = v,
                    i18n,
                    cx,
                ),
            )
            .into_any_element(),
            widgets::labeled(
                i18n.tr("credentials-field-password"),
                self.secret_field(
                    "reveal-password",
                    &password,
                    CredentialField::Password,
                    shows_password,
                    enabled,
                    i18n,
                    cx,
                ),
            )
            .into_any_element(),
            widgets::labeled(
                i18n.tr("credentials-field-after-password"),
                self.transition_picker(
                    "after-password",
                    value.after_password,
                    enabled,
                    |r, v| r.after_password = v,
                    i18n,
                    cx,
                ),
            )
            .into_any_element(),
            // Как в Swift: единственный вариант, менять нечего.
            widgets::labeled(
                i18n.tr("credentials-field-authorize"),
                Button::new("authorize")
                    .label(i18n.tr("credentials-transition-enter"))
                    .small()
                    .outline()
                    .dropdown_caret(true)
                    .disabled(!enabled)
                    .dropdown_menu({
                        let text = i18n.tr("credentials-transition-enter");
                        move |menu, _, _| menu.item(PopupMenuItem::new(text.clone()).checked(true))
                    }),
            )
            .into_any_element(),
            widgets::labeled(
                i18n.tr("credentials-field-records-history"),
                self.switch(
                    "records-history",
                    value.records_history,
                    enabled,
                    |r, v| r.records_history = v,
                    cx,
                ),
            )
            .into_any_element(),
            div()
                .w_full()
                .flex()
                .justify_end()
                .child(
                    Button::new("apply")
                        .label(apply_label)
                        .primary()
                        .disabled(!enabled)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.apply(window, cx))),
                )
                .into_any_element(),
        ];
        let mut form = div()
            .id("credential-form")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .p(theme::space_lg())
            .flex()
            .flex_col()
            .child(widgets::card(rows, cx));
        if let Some(error) = &self.error {
            form = form.child(
                div()
                    .px(theme::space_md())
                    .pt(theme::space_sm())
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .text_color(theme::danger(cx))
                    .child(icons::alert().size_4())
                    .child(div().text_size(theme::text_caption()).child(error.clone())),
            );
        }
        form.into_any_element()
    }
}

impl Render for CredentialEditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_fields(window, cx);
        let i18n = self.host.read(cx).i18n().clone();
        let unlocked = self.host.read(cx).model().credential_access() == CredentialAccessState::Unlocked;
        let root = div()
            .id("credential-editor")
            .size_full()
            .track_focus(&self.focus)
            // Escape закрывает окно, как `performClose` в Swift.
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, _| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    window.remove_window();
                }
            }))
            .bg(theme::window_background(cx))
            .text_color(theme::text(cx));
        if !unlocked {
            return root.child(Self::render_locked(&i18n, cx));
        }
        root.flex()
            .child(self.render_list(&i18n, cx))
            .child(self.render_form(&i18n, cx))
    }
}
