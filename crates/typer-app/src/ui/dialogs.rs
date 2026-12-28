//! Диалоги: подтверждение длинного текста, продолжение набора, список
//! закреплённых (владелец: U3).
//!
//! `DialogsHost` стоит в главном окне невидимым слоем. Диалоги открываются
//! через `window.open_dialog(cx, …)` из `gpui_component::WindowExt`; слой
//! диалогов даёт `Root`. Подтверждение длинного текста определяется
//! состоянием модели: `DialogsHost` подписан на `ModelHost` и при появлении
//! `pending_confirmation` открывает диалог один раз на номер подтверждения,
//! а когда модель его сбросила, закрывает. Окно продолжения набора и список
//! закреплённых открывают по действию пользователя функции
//! [`open_resume_review`] и [`open_pinned_list`].
//!
//! Enter подтверждает, Escape отменяет: так ведут себя диалоги `gpui-component`.

// Публичные функции подключают чат и список (U1b), пока они не вызываются.
#![allow(dead_code)]

mod format;

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_component::button::Button;
use gpui_component::dialog::{DialogButtonProps, DialogId};
use gpui_component::input::{InputEvent, Textarea, TextareaState};
use gpui_component::{ActiveTheme as _, Disableable as _, WindowExt as _};
use typer_core::Date;
use typer_model::{LongTextConfirmation, PinnedPreview, ResumeReview};
use uuid::Uuid;

use crate::host::ModelHost;
use crate::i18n::I18n;
use crate::ui::{observe_host, theme};

pub struct DialogsHost {
    host: Entity<ModelHost>,
    /// Диалог подтверждения, открытый для этого номера.
    confirmation: Option<(u64, DialogId)>,
}

impl DialogsHost {
    pub fn new(host: Entity<ModelHost>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_host(&host, cx);
        cx.observe_in(&host, window, |this, _, window, cx| this.sync(window, cx))
            .detach();
        // Подтверждение могло появиться до создания окна.
        cx.defer_in(window, Self::sync);
        Self {
            host,
            confirmation: None,
        }
    }

    /// Приводит открытые диалоги в соответствие с моделью.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pending = self.host.read(cx).model().pending_confirmation().cloned();
        match (pending, self.confirmation) {
            (Some(c), Some((id, _))) if c.id == id => {}
            (Some(c), shown) => {
                if let Some((_, dialog)) = shown {
                    window.close_dialog_by_id(dialog, cx);
                }
                let dialog = open_confirmation(&self.host, &c, window, cx);
                self.confirmation = Some((c.id, dialog));
            }
            (None, Some((_, dialog))) => {
                window.close_dialog_by_id(dialog, cx);
                self.confirmation = None;
            }
            (None, None) => {}
        }
    }
}

impl Render for DialogsHost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // Невидимый слой: диалоги рисует `Root`.
        div()
    }
}

/// Изменение модели из обработчика диалога.
fn act(host: &Entity<ModelHost>, cx: &mut App, f: impl FnOnce(&mut typer_model::AppModel)) {
    host.update(cx, |h, cx| h.act(cx, f));
}

/// «Набрать 15 230 символов (~40 с)?»
fn open_confirmation(
    host: &Entity<ModelHost>,
    confirmation: &LongTextConfirmation,
    window: &mut Window,
    cx: &mut App,
) -> DialogId {
    let i18n = host.read(cx).i18n().clone();
    let title = SharedString::from(i18n.tr_with(
        "dialogs-confirm-title",
        [
            ("chars", i18n.chars_count(confirmation.characters as u64).into()),
            ("duration", format::duration(&i18n, confirmation.seconds).into()),
        ],
    ));
    let message = SharedString::from(i18n.tr_with(
        "dialogs-confirm-message",
        [("threshold", i18n.chars_count(confirmation.threshold as u64).into())],
    ));
    let (ok, cancel) = (
        SharedString::from(i18n.tr("dialogs-confirm-ok")),
        SharedString::from(i18n.tr("dialogs-cancel")),
    );
    let id = confirmation.id;
    let (host_ok, host_close) = (host.clone(), host.clone());
    window.open_alert_dialog(cx, move |alert, _, _| {
        let host_ok = host_ok.clone();
        let host_close = host_close.clone();
        alert
            .title(title.clone())
            .description(message.clone())
            .show_cancel(true)
            .ok_text(ok.clone())
            .cancel_text(cancel.clone())
            .on_ok(move |_, _, cx| {
                act(&host_ok, cx, |m| m.confirm(id));
                true
            })
            // Закрытие любым способом (кнопка, Escape) — отказ; после подтверждения это пустой вызов.
            .on_close(move |_, _, cx| act(&host_close, cx, |m| m.cancel_pending_confirmation(id)))
    })
}

// MARK: Продолжение набора

/// Открыть окно продолжения прерванного набора сообщения. Ничего не делает,
/// если продолжить нельзя (`resume_review` вернул `None`).
pub fn open_resume_review(
    host: &Entity<ModelHost>,
    chat_id: Uuid,
    message_id: Uuid,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(review) = host.read(cx).model().resume_review(message_id, chat_id) else {
        return;
    };
    let i18n = host.read(cx).i18n().clone();
    let area = cx.new(|cx| {
        let mut state = TextareaState::new(window, cx);
        state.set_rows(8, cx);
        state
    });
    area.update(cx, |state, cx| state.set_value(review.text.clone(), window, cx));
    let body = cx.new(|cx| ResumeBody::new(host.clone(), review.clone(), area.clone(), cx));
    let title = SharedString::from(i18n.tr_with(
        "dialogs-resume-title",
        [("title", review.session.title.as_str().into())],
    ));
    let props = DialogButtonProps::default()
        .ok_text(i18n.tr("dialogs-resume-ok"))
        .cancel_text(i18n.tr("dialogs-cancel"))
        .show_cancel(true);
    let focus_once = Cell::new(true);
    let host = host.clone();
    window.open_dialog(cx, move |dialog, window, cx| {
        if focus_once.replace(false) {
            area.update(cx, |state, cx| state.focus(window, cx));
        }
        let (host, review, area) = (host.clone(), review.clone(), area.clone());
        dialog
            .title(title.clone())
            .w(px(520.0))
            .button_props(props.clone())
            .child(body.clone())
            .on_ok(move |_, _, cx| {
                let text = area.read(cx).value().to_string();
                let can_send = host.read(cx).model().can_send(review.chat_id);
                if text.is_empty() || !can_send {
                    return false;
                }
                act(&host, cx, |m| m.resume(&review, &text));
                true
            })
    });
}

/// Содержимое окна продолжения: сведения, поле остатка и оценка.
struct ResumeBody {
    host: Entity<ModelHost>,
    review: ResumeReview,
    area: Entity<TextareaState>,
}

impl ResumeBody {
    fn new(host: Entity<ModelHost>, review: ResumeReview, area: Entity<TextareaState>, cx: &mut Context<Self>) -> Self {
        observe_host(&host, cx);
        // Оценка пересчитывается при каждой правке.
        cx.subscribe(&area, |_, _, _: &InputEvent, cx| cx.notify()).detach();
        Self { host, review, area }
    }
}

impl Render for ResumeBody {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let host = self.host.read(cx);
        let i18n = host.i18n().clone();
        let can_show = host.model().can_show_session_window(self.review.chat_id);
        let text = self.area.read(cx).value();
        let (characters, seconds) = self.review.estimate(&text);
        let estimate = i18n.tr_with(
            "dialogs-resume-estimate",
            [
                ("chars", i18n.chars_count(characters as u64).into()),
                ("duration", format::duration(&i18n, seconds).into()),
            ],
        );
        let progress = i18n.tr_with(
            "dialogs-resume-progress",
            [
                ("typed", format::number(&i18n, self.review.typed()).into()),
                ("total", format::number(&i18n, self.review.stopped_length()).into()),
            ],
        );
        let chat_id = self.review.chat_id;
        let host_entity = self.host.clone();
        let mut column = div()
            .flex()
            .flex_col()
            .gap(theme::space_md())
            .child(
                div()
                    .text_size(theme::text_body())
                    .text_color(theme::muted_text(cx))
                    .child(progress),
            )
            .child(
                div()
                    .text_size(theme::text_body())
                    .child(i18n.tr("dialogs-resume-hint")),
            );
        if self.review.settings_unknown() {
            column = column.child(
                div()
                    .text_size(theme::text_body())
                    .text_color(cx.theme().warning)
                    .child(format!("⚠ {}", i18n.tr("dialogs-resume-unknown-settings"))),
            );
        }
        column
            .child(
                div().flex().child(
                    Button::new("resume-show-window")
                        .label(i18n.tr("dialogs-resume-show-window"))
                        .disabled(!can_show)
                        .on_click(move |_, _, cx| act(&host_entity, cx, |m| m.show_session_window(chat_id))),
                ),
            )
            .child(
                Textarea::new(&self.area)
                    .h(px(180.0))
                    .aria_label(i18n.tr("dialogs-resume-text-label")),
            )
            .child(
                div()
                    .text_size(theme::text_caption())
                    .text_color(theme::muted_text(cx))
                    .child(estimate),
            )
    }
}

// MARK: Закреплённые

/// Переход к сообщению из списка закреплённых: прокрутку делает чат.
pub type JumpToMessage = Rc<dyn Fn(Uuid, &mut Window, &mut App)>;

/// Высота строки списка закреплённых.
const PINNED_ROW_HEIGHT: f32 = 44.0;
/// Сколько строк видно без прокрутки.
const PINNED_VISIBLE_ROWS: usize = 6;

/// Открыть список всех закреплённых сообщений сессии. Вызывает панель
/// закреплённых в чате (U1b). Выбор сообщения — прокрутка к нему через
/// `on_jump` (её делает чат) и закрытие списка.
pub fn open_pinned_list(
    host: &Entity<ModelHost>,
    chat_id: Uuid,
    on_jump: JumpToMessage,
    window: &mut Window,
    cx: &mut App,
) {
    if host.read(cx).model().pinned_panel(chat_id).is_none() {
        return;
    }
    let i18n = host.read(cx).i18n().clone();
    let body = cx.new(|cx| PinnedBody::new(host.clone(), chat_id, on_jump, cx));
    let title = SharedString::from(i18n.tr("dialogs-pinned-title"));
    let props = DialogButtonProps::default().ok_text(i18n.tr("dialogs-close"));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(title.clone())
            .w(px(420.0))
            .button_props(props.clone())
            .child(body.clone())
    });
}

struct PinnedBody {
    host: Entity<ModelHost>,
    chat_id: Uuid,
    on_jump: JumpToMessage,
}

impl PinnedBody {
    fn new(host: Entity<ModelHost>, chat_id: Uuid, on_jump: JumpToMessage, cx: &mut Context<Self>) -> Self {
        observe_host(&host, cx);
        Self { host, chat_id, on_jump }
    }
}

fn preview_text(i18n: &I18n, preview: &PinnedPreview) -> String {
    match preview {
        PinnedPreview::Text(text) => text.clone(),
        PinnedPreview::Secret { length } => i18n.tr_with(
            "dialogs-pinned-secret",
            [("chars", i18n.chars_count(*length as u64).into())],
        ),
        PinnedPreview::Blank { length } => i18n.chars_count(*length as u64),
    }
}

impl Render for PinnedBody {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let host = self.host.read(cx);
        let i18n = host.i18n().clone();
        let items = host
            .model()
            .pinned_panel(self.chat_id)
            .map_or_else(Vec::new, |panel| panel.items);
        let rows = items.iter().enumerate().map(|(index, item)| {
            let (host, on_jump, chat_id, message_id) =
                (self.host.clone(), self.on_jump.clone(), self.chat_id, item.message_id);
            let date: &Date = &item.date;
            div()
                .id(("pinned-row", index))
                .flex()
                .flex_col()
                .justify_center()
                .h(px(PINNED_ROW_HEIGHT))
                .px(theme::space_md())
                .rounded(theme::radius_sm())
                .cursor_pointer()
                .hover(|style| style.bg(cx.theme().list_hover))
                .child(
                    div()
                        .text_size(theme::text_body())
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(preview_text(&i18n, &item.preview)),
                )
                .child(
                    div()
                        .text_size(theme::text_caption())
                        .text_color(theme::muted_text(cx))
                        .child(format::message_time(&i18n, date)),
                )
                .on_click(move |_, window, cx| {
                    // Курсор полосы закреплённых сдвигается так же, как при переходе из неё.
                    let target = host
                        .update(cx, |h, cx| h.act(cx, |m| m.jump_to_pinned(chat_id, index)))
                        .unwrap_or(message_id);
                    window.close_dialog(cx);
                    on_jump(target, window, cx);
                })
        });
        let height = items.len().min(PINNED_VISIBLE_ROWS) as f32 * PINNED_ROW_HEIGHT;
        div().id("pinned-list").h(px(height)).overflow_y_scroll().children(rows)
    }
}
