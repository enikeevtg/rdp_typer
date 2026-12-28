//! Окно чата: шапка, полосы, закреплённые, история, поле ввода (владелец: U1b).
//!
//! Порт `ChatView.swift` и `InputTextView.swift`. Состояние чата живёт в модели;
//! здесь только то, чего в модели нет: прокрутка, развёрнутые длинные
//! сообщения, пометка «скопировано», поле ввода (`TextareaState`).
//!
//! - Шапка: название, клиент и состояние окна; справа показ окна и настройки
//!   (слот учётных данных — этап 5).
//! - Полосы над историей берутся из `AppModel::banners`.
//! - История — `gpui::list` с переменной высотой строк. Список синхронизируется
//!   с `HistoryView` по общим началу и концу (вставка и удаление сообщений не
//!   сбрасывают прокрутку); новое сообщение прокручивает к концу.
//! - Поле ввода: черновик хранится в модели. `TextareaState` → модель по
//!   событию `Change`, модель → поле при расхождении (вставка из истории,
//!   очистка после подтверждения фокуса, смена чата).
//! - Escape очищает выбор чата, пока фокус внутри окна чата.

// Отрисовка — длинные цепочки элементов; замыкания над моделью читаются яснее вызовов методов.
#![allow(
    clippy::too_many_lines,
    clippy::redundant_closure_for_method_calls,
    clippy::type_complexity,
    clippy::unused_self,
    clippy::needless_pass_by_value,
    clippy::struct_excessive_bools
)]

mod icons;
mod localize;
mod rows;
pub mod texts;

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use chrono::FixedOffset;
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Div, ElementId, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, KeyDownEvent, ListAlignment, ListState, Modifiers, MouseButton,
    ParentElement as _, Render, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Subscription,
    Window, div, list, prelude::FluentBuilder as _, px, relative,
};
use gpui_component::ActiveTheme as _;
use gpui_component::input::{Escape, InputEvent, Textarea, TextareaState};
use gpui_component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_component::scroll::Scrollbar;
use gpui_component::tooltip::Tooltip;
use typer_core::DeliveryResult;
use typer_model::{
    Banners, ChatHeader, HistoryItem, HistoryView, InputView, PinnedPanel, PinnedPreview, TypingBanner, WindowStatus,
};
use uuid::Uuid;

use crate::host::ModelHost;
use crate::i18n::I18n;
use crate::ui::dialogs::JumpToMessage;
use crate::ui::theme::{self, Tone};
use crate::ui::{dialogs, observe_host, settings};

/// Размер кнопок-значков в шапке и панели закреплённых.
const HEADER_BUTTON: f32 = 28.0;
/// Размер кнопок под сообщением.
const ACTION_BUTTON: f32 = 24.0;
/// Круглая кнопка отправки.
const SEND_BUTTON: f32 = 30.0;
/// Левый отступ плашки сообщения: пустое место слева от длинного пузыря.
const BUBBLE_GAP: f32 = 60.0;
/// Сколько строк видно у свёрнутого длинного сообщения.
const COLLAPSED_LINES: usize = 10;
/// Сколько держится отметка «скопировано».
const COPIED_FOR: Duration = Duration::from_millis(1200);

/// Действие над сообщением (кнопки под ним и контекстное меню).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MessageAction {
    Resume,
    Resend,
    Copy,
    Insert,
    TogglePin { pin: bool },
    Delete,
}

pub struct ChatView {
    host: Entity<ModelHost>,
    input: Entity<TextareaState>,
    list: ListState,
    /// Фокус окна чата: без него Escape не дойдёт, если щёлкнули мимо поля.
    focus: FocusHandle,
    /// Чат, который сейчас показан.
    chat_id: Option<Uuid>,
    history: Option<HistoryView>,
    /// Часовой пояс последней отрисовки (по нему же раскладка по дням).
    offset: FixedOffset,
    /// Текст поля, как его знает модель.
    synced: String,
    /// Развёрнутые длинные сообщения.
    expanded: HashSet<Uuid>,
    /// Сообщение, текст которого только что скопирован.
    copied: Option<Uuid>,
    _subscriptions: Vec<Subscription>,
}

impl ChatView {
    pub fn new(host: Entity<ModelHost>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_host(&host, cx);
        let placeholder = host.read(cx).i18n().tr("chat-input-placeholder");
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(rows::MIN_ROWS, rows::MAX_ROWS)
                .submit_on_enter(true)
                .autocorrect(false)
                .placeholder(placeholder)
        });
        let subscription = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _window, cx| {
            this.on_input_event(event, cx);
        });
        Self {
            host,
            input,
            list: ListState::new(0, ListAlignment::Bottom, px(600.0)),
            focus: cx.focus_handle(),
            chat_id: None,
            history: None,
            offset: texts::local_offset(),
            synced: String::new(),
            expanded: HashSet::new(),
            copied: None,
            _subscriptions: vec![subscription],
        }
    }

    // MARK: Синхронизация с моделью

    fn act<R>(&self, cx: &mut App, f: impl FnOnce(&mut typer_model::AppModel) -> R) -> R {
        self.host.update(cx, |host, cx| host.act(cx, f))
    }

    /// Подгоняет показанный чат, список истории и поле ввода под модель.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.host.read(cx).model().selected_chat_id();
        let chat_changed = selected != self.chat_id;
        if chat_changed {
            self.chat_id = selected;
            self.history = None;
            self.list.reset(0);
            self.synced.clear();
            self.input.update(cx, |state, cx| state.set_value("", window, cx));
            if selected.is_some() {
                // Как `FieldTextView` в Swift: открытый чат берёт фокус в поле.
                self.input.update(cx, |state, cx| state.focus(window, cx));
            }
        }
        self.offset = texts::local_offset();
        let history = selected.and_then(|id| self.host.read(cx).model().history(id, self.offset));
        self.sync_list(history.as_ref(), chat_changed);
        self.history = history;
        self.sync_input(window, cx);
    }

    fn sync_list(&mut self, new: Option<&HistoryView>, chat_changed: bool) {
        let new_items: &[HistoryItem] = new.map_or(&[], |h| &h.items);
        let old_items: &[HistoryItem] = self.history.as_ref().map_or(&[], |h| &h.items);
        let id = |item: &HistoryItem| item.message.id;
        let prefix = old_items
            .iter()
            .zip(new_items)
            .take_while(|(a, b)| id(a) == id(b))
            .count();
        let suffix = old_items[prefix..]
            .iter()
            .rev()
            .zip(new_items[prefix..].iter().rev())
            .take_while(|(a, b)| id(a) == id(b))
            .count();
        let old_middle = prefix..old_items.len() - suffix;
        let new_middle = prefix..new_items.len() - suffix;
        if !old_middle.is_empty() || !new_middle.is_empty() {
            self.list.splice(old_middle.clone(), new_middle.len());
        }
        // Общие сообщения могли измениться (итог набора, счётчик, закрепление): высота другая.
        for (old_ix, old) in old_items.iter().enumerate() {
            let new_ix = if old_ix < prefix {
                old_ix
            } else if old_ix >= old_items.len() - suffix {
                new_items.len() - (old_items.len() - old_ix)
            } else {
                continue;
            };
            if *old != new_items[new_ix] {
                self.list.remeasure_items(new_ix..new_ix + 1);
            }
        }
        let new_last = new_items.last().map(id);
        let old_last = old_items.last().map(id);
        if new_last.is_some() && (chat_changed || new_last != old_last) {
            self.list.scroll_to_end();
        }
    }

    fn sync_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat_id) = self.chat_id else { return };
        let draft = self.host.read(cx).model().draft(chat_id).to_owned();
        if draft == self.synced {
            return;
        }
        self.synced.clone_from(&draft);
        self.input.update(cx, |state, cx| {
            state.set_value(SharedString::from(draft), window, cx);
            let end = state.value().len();
            state.set_selected_range(end..end, cx);
        });
    }

    fn on_input_event(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                let Some(chat_id) = self.chat_id else { return };
                let text = self.input.read(cx).value().to_string();
                self.synced.clone_from(&text);
                self.act(cx, |m| m.set_draft(&text, chat_id));
            }
            // Enter отправляет, ⇧Enter — перевод строки (его поле вставляет само).
            InputEvent::PressEnter { secondary, shift } if !secondary && !shift => self.send(false, cx),
            _ => {}
        }
    }

    fn send(&mut self, secret: bool, cx: &mut Context<Self>) {
        let Some(chat_id) = self.chat_id else { return };
        let text = self.input.read(cx).value().to_string();
        self.synced.clone_from(&text);
        self.act(cx, |m| {
            if m.draft(chat_id) != text {
                m.set_draft(&text, chat_id);
            }
            m.send(chat_id, secret);
        });
    }

    // MARK: Действия

    fn scroll_to_message(&mut self, message_id: Uuid, cx: &mut Context<Self>) {
        let index = self
            .history
            .as_ref()
            .and_then(|h| h.items.iter().position(|i| i.message.id == message_id));
        if let Some(index) = index {
            self.list.scroll_to_reveal_item(index);
            cx.notify();
        }
    }

    fn jump_to_shown_pinned(&mut self, cx: &mut Context<Self>) {
        let Some(chat_id) = self.chat_id else { return };
        if let Some(target) = self.act(cx, |m| m.jump_to_shown_pinned(chat_id)) {
            self.scroll_to_message(target, cx);
        }
    }

    fn open_pinned_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat_id) = self.chat_id else { return };
        let view = cx.weak_entity();
        let on_jump: JumpToMessage = Rc::new(move |message_id, _window, cx| {
            view.update(cx, |this, cx| this.scroll_to_message(message_id, cx)).ok();
        });
        dialogs::open_pinned_list(&self.host, chat_id, on_jump, window, cx);
    }

    fn perform(&mut self, action: MessageAction, message_id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat_id) = self.chat_id else { return };
        match action {
            MessageAction::Resume => dialogs::open_resume_review(&self.host, chat_id, message_id, window, cx),
            MessageAction::Resend => self.act(cx, |m| m.resend(message_id, chat_id)),
            MessageAction::Copy => {
                self.act(cx, |m| m.copy(message_id, chat_id));
                self.copied = Some(message_id);
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(COPIED_FOR).await;
                    this.update(cx, |this, cx| {
                        if this.copied == Some(message_id) {
                            this.copied = None;
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
            MessageAction::Insert => {
                self.act(cx, |m| m.insert_into_field(message_id, chat_id));
                self.input.update(cx, |state, cx| state.focus(window, cx));
            }
            MessageAction::TogglePin { pin } => self.act(cx, |m| m.set_message_pinned(pin, message_id, chat_id)),
            MessageAction::Delete => {
                self.expanded.remove(&message_id);
                self.act(cx, |m| m.delete_message(message_id, chat_id));
            }
        }
        cx.notify();
    }

    fn toggle_expanded(&mut self, message_id: Uuid, cx: &mut Context<Self>) {
        if !self.expanded.remove(&message_id) {
            self.expanded.insert(message_id);
        }
        if let Some(index) = self
            .history
            .as_ref()
            .and_then(|h| h.items.iter().position(|i| i.message.id == message_id))
        {
            self.list.remeasure_items(index..index + 1);
        }
        cx.notify();
    }

    fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.act(cx, typer_model::AppModel::clear_chat_selection);
    }
}

// MARK: Мелкие элементы

/// Кнопка-значок без рамки с подсказкой.
#[allow(clippy::too_many_arguments)] // значок, подсказка, цвет, размер, состояние и обработчик
fn icon_button(
    id: impl Into<ElementId>,
    svg: &'static str,
    tip: String,
    color: gpui::Hsla,
    size: f32,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let tip = SharedString::from(tip);
    div()
        .id(id)
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::radius_sm())
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(theme::hover_background(cx)))
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    on_click(event, window, cx);
                })
        })
        .when(!enabled, |d| d.opacity(0.4))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .child(icons::icon(svg).size_4().text_color(color))
}

/// Текстовая кнопка в полосе.
fn text_button(
    id: &'static str,
    label: String,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .px(theme::space_md())
        .py(px(3.0))
        .rounded(theme::radius_sm())
        .border_1()
        .border_color(theme::border(cx))
        .bg(cx.theme().background)
        .text_color(theme::text(cx))
        .text_size(theme::text_body())
        .cursor_pointer()
        .hover(|s| s.bg(theme::hover_background(cx)))
        .on_click(on_click)
        .child(label)
}

fn pinned_preview_text(i18n: &I18n, preview: &PinnedPreview) -> String {
    match preview {
        PinnedPreview::Text(text) => text.clone(),
        PinnedPreview::Secret { length } => texts::secret(i18n, *length),
        PinnedPreview::Blank { length } => i18n.chars_count(*length as u64),
    }
}

/// Сочетание отправки без сохранения: ⌥⌘Enter на macOS, Ctrl+Alt+Enter на остальных ОС.
fn is_secret_chord(modifiers: Modifiers) -> bool {
    let main = if cfg!(target_os = "macos") {
        modifiers.platform && !modifiers.control
    } else {
        modifiers.control && !modifiers.platform
    };
    main && modifiers.alt && !modifiers.shift
}

// MARK: Отрисовка

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(window, cx);
        let i18n = self.host.read(cx).i18n().clone();
        let banners = self.render_banners(&i18n, cx);
        let root = div()
            .id("chat")
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::window_background(cx))
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &Escape, _window, cx| this.clear_selection(cx)))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                if event.keystroke.key == "escape" {
                    this.clear_selection(cx);
                }
            }));
        let Some(chat_id) = self.chat_id else {
            return root
                .child(banners)
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(theme::muted_text(cx))
                        .text_size(theme::text_title())
                        .child(i18n.tr("chat-no-selection")),
                )
                .into_any_element();
        };
        let model = self.host.read(cx).model();
        let header = model.header(chat_id);
        let input = model.input(chat_id);
        let pinned = self.history.as_ref().and_then(|h| h.pinned.clone());
        let has_messages = self.history.as_ref().is_some_and(|h| !h.items.is_empty());
        root.when_some(header, |d, header| d.child(self.render_header(&header, &i18n, cx)))
            .child(banners)
            .when_some(pinned, |d, panel| d.child(self.render_pinned(&panel, &i18n, cx)))
            .child(if has_messages {
                self.render_history(cx).into_any_element()
            } else {
                Self::render_empty_history(&i18n, cx).into_any_element()
            })
            .when_some(input, |d, input| d.child(self.render_input(&input, &i18n, cx)))
            .into_any_element()
    }
}

impl ChatView {
    fn render_header(&self, header: &ChatHeader, i18n: &I18n, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let title = if header.title.is_empty() {
            i18n.tr("chat-untitled")
        } else {
            header.title.clone()
        };
        let dot = match header.status {
            WindowStatus::Connecting | WindowStatus::NeedsVisit => theme::warning(cx),
            WindowStatus::Closed => theme::muted_text(cx),
            WindowStatus::Open => theme::status_open(cx),
        };
        let subtitle = format!(
            "{} · {}",
            header.client_name,
            localize::window_status(i18n, header.status)
        );
        let chat_id = header.chat_id;
        let (open_icon, open_tip) = if header.active {
            (icons::APP_WINDOW, i18n.tr("chat-show-window"))
        } else {
            (icons::PLAY, i18n.tr("chat-connect"))
        };
        let muted = theme::muted_text(cx);
        theme::pane_header(cx)
            .gap(px(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(theme::text_title())
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .when(header.pinned, |d| {
                                d.child(icons::icon(icons::PIN).size_3().text_color(muted))
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.0))
                            .text_size(theme::text_caption())
                            .text_color(muted)
                            .child(div().flex_none().size(px(7.0)).rounded_full().bg(dot))
                            .child(div().min_w_0().truncate().child(subtitle)),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(icon_button(
                        "chat-open-session",
                        open_icon,
                        open_tip,
                        muted,
                        HEADER_BUTTON,
                        header.can_open_session,
                        {
                            let host = self.host.clone();
                            move |_, _, cx| host.update(cx, |h, cx| h.act(cx, |m| m.open_session(chat_id)))
                        },
                        cx,
                    ))
                    // Здесь будет кнопка учётных данных (этап 5).
                    .child(icon_button(
                        "chat-settings",
                        icons::SLIDERS,
                        i18n.tr("chat-settings"),
                        muted,
                        HEADER_BUTTON,
                        true,
                        {
                            let host = self.host.clone();
                            move |_, window, cx| settings::open_chat_settings(&host, chat_id, window, cx)
                        },
                        cx,
                    )),
            )
    }
}

impl ChatView {
    // MARK: Закреплённые

    #[allow(clippy::unused_self)]
    fn render_pinned(&self, panel: &PinnedPanel, i18n: &I18n, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let accent = theme::accent(cx);
        let preview = panel
            .items
            .get(panel.shown)
            .map_or_else(String::new, |item| pinned_preview_text(i18n, &item.preview));
        div()
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .gap(theme::space_md())
            .px(theme::space_lg())
            .py(px(7.0))
            .bg(accent.opacity(0.06))
            .border_b_1()
            .border_color(theme::border(cx))
            .child(
                div()
                    .id("chat-pinned-jump")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .cursor_pointer()
                    .tooltip({
                        let tip = SharedString::from(i18n.tr("chat-pinned-jump"));
                        move |window, cx| Tooltip::new(tip.clone()).build(window, cx)
                    })
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.jump_to_shown_pinned(cx)))
                    .child(icons::icon(icons::PIN).size_4().text_color(accent))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(theme::text_caption())
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(accent)
                                    .child(i18n.tr("chat-pinned-title")),
                            )
                            .child(div().truncate().text_size(theme::text_body()).child(preview)),
                    ),
            )
            .when(panel.items.len() > 1, |d| {
                d.child(icon_button(
                    "chat-pinned-list",
                    icons::LIST,
                    i18n.tr("chat-pinned-list"),
                    theme::muted_text(cx),
                    HEADER_BUTTON,
                    true,
                    cx.listener(|this, _: &ClickEvent, window, cx| this.open_pinned_list(window, cx)),
                    cx,
                ))
            })
    }

    // MARK: Полосы над историей

    fn render_banners(&self, i18n: &I18n, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let model = self.host.read(cx).model();
        let Banners {
            missing_permissions,
            startup,
            chat_storage_issue,
            settings_storage_issue,
            error,
            typing,
        } = model.banners();
        let mut column = div().flex_none().w_full().flex().flex_col();

        if let Some(state) = missing_permissions {
            let host = self.host.clone();
            let host_settings = self.host.clone();
            let mut lines = div().flex().flex_col().gap(px(2.0));
            if !state.accessibility {
                lines = lines.child(i18n.tr("chat-permission-accessibility"));
            }
            if !state.input_monitoring {
                lines = lines.child(i18n.tr("chat-permission-input-monitoring"));
            }
            column = column.child(
                theme::banner(Tone::Warning, cx)
                    .flex()
                    .items_start()
                    .gap(px(10.0))
                    .child(icons::icon(icons::SHIELD).size_6().text_color(theme::warning(cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme::text(cx))
                                    .child(i18n.tr("chat-permissions-title")),
                            )
                            .child(
                                div()
                                    .text_size(theme::text_caption())
                                    .text_color(theme::muted_text(cx))
                                    .child(lines),
                            ),
                    )
                    .child(text_button(
                        "chat-permissions-request",
                        i18n.tr("chat-permissions-request"),
                        move |_, _, cx| host.update(cx, |h, cx| h.act(cx, |m| m.request_permissions())),
                        cx,
                    ))
                    .child(text_button(
                        "chat-permissions-open",
                        i18n.tr("chat-permissions-open"),
                        move |_, _, cx| host_settings.update(cx, |h, cx| h.act(cx, |m| m.open_permission_settings())),
                        cx,
                    )),
            );
        }

        let mut problems: Vec<String> = startup.iter().map(|i| localize::startup_issue(i18n, i)).collect();
        problems.extend(chat_storage_issue);
        problems.extend(settings_storage_issue);
        for (n, text) in problems.into_iter().enumerate() {
            column = column.child(Self::error_banner(
                ElementId::from(("chat-problem", n)),
                text,
                None,
                i18n,
                cx,
            ));
        }
        if let Some(error) = error {
            let host = self.host.clone();
            let dismiss: Rc<dyn Fn(&mut App)> =
                Rc::new(move |cx| host.update(cx, |h, cx| h.act(cx, |m| m.dismiss_error())));
            column = column.child(Self::error_banner(
                ElementId::from("chat-error"),
                localize::model_error(i18n, &error),
                Some(dismiss),
                i18n,
                cx,
            ));
        }

        if let Some(typing) = typing {
            let host = self.host.clone();
            let (progress, label) = match typing {
                TypingBanner::Focusing => (None, i18n.tr("chat-focusing")),
                TypingBanner::Progress(p) => (
                    Some(if p.total == 0 {
                        0.0
                    } else {
                        (p.typed as f32 / p.total as f32).clamp(0.0, 1.0)
                    }),
                    i18n.tr_with(
                        "chat-typing-progress",
                        [
                            ("typed", texts::number(i18n, p.typed).into()),
                            ("total", texts::number(i18n, p.total).into()),
                        ],
                    ),
                ),
            };
            column = column.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(theme::space_md())
                    .py(theme::space_sm())
                    .border_b_1()
                    .border_color(theme::border(cx))
                    .when_some(progress, |d, fraction| {
                        d.child(
                            div()
                                .flex_1()
                                .h(px(6.0))
                                .rounded_full()
                                .bg(theme::border(cx))
                                .overflow_hidden()
                                .child(div().h_full().w(relative(fraction)).bg(theme::accent(cx))),
                        )
                    })
                    .child(
                        div()
                            .when(progress.is_none(), |d| d.flex_1())
                            .text_size(theme::text_body())
                            .text_color(theme::muted_text(cx))
                            .child(label),
                    )
                    .child(text_button(
                        "chat-stop",
                        i18n.tr("chat-stop"),
                        move |_, _, cx| host.update(cx, |h, cx| h.act(cx, |m| m.stop())),
                        cx,
                    )),
            );
        }
        column
    }

    fn error_banner(
        id: ElementId,
        text: String,
        dismiss: Option<Rc<dyn Fn(&mut App)>>,
        i18n: &I18n,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let color = theme::danger(cx);
        theme::banner(Tone::Danger, cx)
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(icons::icon(icons::ALERT).size_4().flex_none().text_color(color))
            .child(div().flex_1().min_w_0().text_color(theme::text(cx)).child(text))
            .when_some(dismiss, |d, dismiss| {
                d.child(icon_button(
                    ElementId::from((id.clone(), "dismiss")),
                    icons::CLOSE,
                    i18n.tr("chat-dismiss"),
                    theme::muted_text(cx),
                    ACTION_BUTTON,
                    true,
                    move |_, _, cx| dismiss(cx),
                    cx,
                ))
            })
    }
}

impl ChatView {
    // MARK: История

    fn render_empty_history(i18n: &I18n, cx: &App) -> impl IntoElement + use<> {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .px(theme::space_xl())
            .child(
                div()
                    .text_size(theme::text_title())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme::muted_text(cx))
                    .child(i18n.tr("chat-empty-title")),
            )
            .child(
                div()
                    .max_w(px(360.0))
                    .text_center()
                    .text_size(theme::text_body())
                    .text_color(theme::muted_text(cx))
                    .child(i18n.tr("chat-empty-description")),
            )
    }

    fn render_history(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(
                list(
                    self.list.clone(),
                    cx.processor(|this: &mut Self, ix: usize, _window, cx| this.render_item(ix, cx)),
                )
                .size_full(),
            )
            .child(Scrollbar::vertical(&self.list))
    }

    /// Строка списка: плашка дня (если день начинается здесь), пузырь и кнопки под ним.
    fn render_item(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(view) = &self.history else {
            return div().into_any_element();
        };
        let Some(item) = view.items.get(ix).cloned() else {
            return div().into_any_element();
        };
        let last = ix + 1 == view.items.len();
        let i18n = self.host.read(cx).i18n().clone();
        let offset = self.offset;
        let message_id = item.message.id;
        let expanded = self.expanded.contains(&message_id);
        let copied = self.copied == Some(message_id);

        let view_handle = cx.weak_entity();
        let menu_items = MenuSpec::new(&item, &i18n);
        let menu_i18n = i18n.clone();
        div()
            .id(ElementId::from(message_id))
            .w_full()
            .flex()
            .flex_col()
            .gap(theme::space_md())
            .px(theme::space_lg())
            .when(ix == 0, |d| d.pt(theme::space_lg()))
            .pb(if last { theme::space_lg() } else { theme::space_md() })
            .when(item.starts_day, |d| {
                d.child(
                    div().w_full().flex().justify_center().child(
                        div()
                            .px(px(11.0))
                            .py(px(4.0))
                            .rounded_full()
                            .bg(cx.theme().muted)
                            .text_size(theme::text_caption())
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(theme::muted_text(cx))
                            .child(texts::message_date(&i18n, &item.message.date, offset)),
                    ),
                )
            })
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(4.0))
                    .child(
                        div()
                            .max_w_full()
                            .flex()
                            .justify_end()
                            .pl(px(BUBBLE_GAP))
                            .child(self.render_bubble(&item, expanded, &i18n, offset, cx)),
                    )
                    .child(self.render_actions(&item, copied, &i18n, cx))
                    .context_menu(move |menu, _window, _cx| {
                        menu_items.build(menu, &menu_i18n, &view_handle, message_id)
                    }),
            )
            .into_any_element()
    }

    fn render_bubble(
        &self,
        item: &HistoryItem,
        expanded: bool,
        i18n: &I18n,
        offset: FixedOffset,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let message = &item.message;
        let muted = theme::muted_text(cx);
        let message_id = message.id;
        let radius = px(12.0);
        let mut bubble = div()
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .px(px(12.0))
            .pt(px(8.0))
            .pb(px(6.0))
            .bg(theme::bubble_background(cx))
            .text_size(theme::text_body());
        {
            // Правый нижний угол прямой, как в Swift (`UnevenRoundedRectangle`).
            let radii = &mut gpui::Styled::style(&mut bubble).corner_radii;
            radii.top_left = Some(radius.into());
            radii.top_right = Some(radius.into());
            radii.bottom_left = Some(radius.into());
            radii.bottom_right = Some(px(0.0).into());
        }
        let content = match &message.text {
            Some(text) => div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .when(!expanded, |d| d.line_clamp(COLLAPSED_LINES))
                        .child(SharedString::from(text.clone())),
                )
                .when(item.is_long, |d| {
                    d.child(
                        div()
                            .id(ElementId::from((ElementId::from(message_id), "expand")))
                            .text_size(theme::text_caption())
                            .text_color(theme::accent(cx))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.toggle_expanded(message_id, cx);
                            }))
                            .child(i18n.tr(if expanded { "chat-collapse" } else { "chat-expand" })),
                    )
                }),
            None => div().text_color(muted).child(texts::secret(i18n, message.length)),
        };
        let meta = div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(5.0))
            .text_size(px(11.0))
            .text_color(muted)
            .when(item.from_clipboard, |d| {
                d.child(icons::icon(icons::CLIPBOARD).size_3().text_color(muted))
            })
            .when(item.shows_send_count, |d| {
                d.child(format!("×{}", texts::number(i18n, message.send_count() as usize)))
            })
            .child(texts::message_time(&message.date, offset));
        bubble.child(content).child(meta)
    }

    fn render_actions(
        &self,
        item: &HistoryItem,
        copied: bool,
        i18n: &I18n,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let message = &item.message;
        let message_id = message.id;
        let muted = theme::muted_text(cx);
        let pinned = message.is_pinned();
        let can_send = item.actions.can_send;
        let button = |id: &'static str, svg: &'static str, tip: &str, color, enabled, action: MessageAction| {
            icon_button(
                ElementId::from((ElementId::from(message_id), id)),
                svg,
                tip.to_owned(),
                color,
                ACTION_BUTTON,
                enabled,
                cx.listener(move |this, _: &ClickEvent, window, cx| this.perform(action, message_id, window, cx)),
                cx,
            )
        };
        let status = match &message.result {
            DeliveryResult::Finished => None,
            DeliveryResult::Stopped { typed, reason } => {
                let args = [
                    ("typed", texts::number(i18n, *typed).into()),
                    ("total", texts::number(i18n, message.stopped_length()).into()),
                    ("reason", reason.as_str().into()),
                ];
                let text = i18n.tr_with(
                    if reason.is_empty() {
                        "chat-stopped"
                    } else {
                        "chat-stopped-reason"
                    },
                    args,
                );
                Some((icons::STOP, theme::warning(cx), text))
            }
            DeliveryResult::Failed(reason) => Some((
                icons::ALERT,
                theme::danger(cx),
                i18n.tr_with("chat-failed", [("reason", reason.as_str().into())]),
            )),
        };
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(8.0))
            .when_some(status, |d, (svg, color, text)| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .min_w_0()
                        .text_size(theme::text_caption())
                        .text_color(color)
                        .child(icons::icon(svg).size_4().flex_none().text_color(color))
                        .child(div().min_w_0().truncate().child(text)),
                )
            })
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .when(item.actions.reusable, |d| {
                        d.when(item.actions.resumable, |d| {
                            d.child(button(
                                "chat-act-resume",
                                icons::PLAY,
                                &i18n.tr("chat-action-resume"),
                                muted,
                                can_send,
                                MessageAction::Resume,
                            ))
                        })
                        .child(button(
                            "chat-act-resend",
                            icons::RESEND,
                            &i18n.tr("chat-action-resend"),
                            muted,
                            can_send,
                            MessageAction::Resend,
                        ))
                        .child(button(
                            "chat-act-copy",
                            if copied { icons::CHECK } else { icons::COPY },
                            &i18n.tr("chat-action-copy"),
                            muted,
                            true,
                            MessageAction::Copy,
                        ))
                        .child(button(
                            "chat-act-insert",
                            icons::INSERT,
                            &i18n.tr("chat-action-insert"),
                            muted,
                            true,
                            MessageAction::Insert,
                        ))
                    })
                    .child(button(
                        "chat-act-pin",
                        icons::PIN,
                        &i18n.tr(if pinned { "chat-action-unpin" } else { "chat-action-pin" }),
                        if pinned { theme::accent(cx) } else { muted },
                        true,
                        MessageAction::TogglePin { pin: !pinned },
                    ))
                    .child(button(
                        "chat-act-delete",
                        icons::TRASH,
                        &i18n.tr("chat-action-delete"),
                        muted,
                        true,
                        MessageAction::Delete,
                    )),
            )
    }

    // MARK: Поле ввода

    fn render_input(&self, input: &InputView, i18n: &I18n, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let muted = theme::muted_text(cx);
        let chat_id = self.chat_id;
        let indent_tip = i18n.tr(if input.indent_enabled {
            "chat-indent-on"
        } else {
            "chat-indent-off"
        });
        let hint = if let Some(reason) = input.block {
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(icons::icon(icons::INFO).size_3p5().text_color(muted))
                .child(localize::block_reason(i18n, reason))
        } else {
            let (shift, secret) = if cfg!(target_os = "macos") {
                ("⇧Enter", "⌥⌘Enter")
            } else {
                ("Shift+Enter", "Ctrl+Alt+Enter")
            };
            div().child(i18n.tr_with("chat-hint", [("shift", shift.into()), ("secret", secret.into())]))
        };
        let send_enabled = !input.sending_locked;
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .px(px(14.0))
            .pt(px(10.0))
            .pb(px(8.0))
            .border_t_1()
            .border_color(theme::border(cx))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(theme::text_body())
                            // ⌥⌘Enter поле не знает: ловим до него.
                            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _window, cx| {
                                if event.keystroke.key == "enter" && is_secret_chord(event.keystroke.modifiers) {
                                    this.send(true, cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(Textarea::new(&self.input).appearance(false).bordered(false)),
                    )
                    .child(div().h(px(SEND_BUTTON)).flex().items_center().child(icon_button(
                        "chat-indent",
                        icons::INDENT,
                        indent_tip,
                        if input.indent_enabled { theme::accent(cx) } else { muted },
                        HEADER_BUTTON,
                        chat_id.is_some(),
                        {
                            let host = self.host.clone();
                            move |_, _, cx| {
                                if let Some(id) = chat_id {
                                    host.update(cx, |h, cx| h.act(cx, |m| m.toggle_indent(id)));
                                }
                            }
                        },
                        cx,
                    )))
                    .child(self.render_send_button(send_enabled, i18n, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .text_size(theme::text_caption())
                    .text_color(muted)
                    .child(div().min_w_0().truncate().child(hint))
                    .when(input.characters > 0, |d| {
                        d.child(div().flex_none().child(i18n.chars_count(input.characters as u64)))
                    }),
            )
    }

    fn render_send_button(&self, enabled: bool, i18n: &I18n, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tip = SharedString::from(i18n.tr("chat-send"));
        div()
            .id("chat-send")
            .flex_none()
            .size(px(SEND_BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            // Системный синий, как в Swift: акцент темы gpui-component в тёмной теме белый.
            .bg(gpui::rgb(0x0A_84FF))
            .when(enabled, |d| d.cursor_pointer())
            .when(!enabled, |d| d.opacity(0.5))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                if enabled {
                    this.send(false, cx);
                }
            }))
            .child(icons::icon(icons::SEND).size_4().text_color(gpui::white()))
    }
}

/// Пункты контекстного меню сообщения: доступность считается при отрисовке
/// строки, меню собирается при открытии.
#[derive(Clone)]
struct MenuSpec {
    reusable: bool,
    resumable: bool,
    can_send: bool,
    pinned: bool,
}

impl MenuSpec {
    fn new(item: &HistoryItem, _i18n: &I18n) -> Self {
        Self {
            reusable: item.actions.reusable,
            resumable: item.actions.resumable,
            can_send: item.actions.can_send,
            pinned: item.message.is_pinned(),
        }
    }

    fn build(&self, menu: PopupMenu, i18n: &I18n, view: &gpui::WeakEntity<ChatView>, message_id: Uuid) -> PopupMenu {
        let entry = |key: &str, action: MessageAction, enabled: bool, danger: bool| {
            let view = view.clone();
            let mut item = PopupMenuItem::new(i18n.tr(key)).disabled(!enabled);
            if danger {
                item = item.danger();
            }
            item.on_click(move |_, window, cx| {
                view.update(cx, |this, cx| this.perform(action, message_id, window, cx))
                    .ok();
            })
        };
        let mut menu = menu;
        if self.reusable {
            if self.resumable {
                menu = menu.item(entry("chat-menu-resume", MessageAction::Resume, self.can_send, false));
            }
            menu = menu
                .item(entry("chat-menu-resend", MessageAction::Resend, self.can_send, false))
                .item(entry("chat-menu-copy", MessageAction::Copy, true, false))
                .item(entry("chat-menu-insert", MessageAction::Insert, true, false))
                .separator();
        }
        menu.item(entry(
            if self.pinned {
                "chat-menu-unpin"
            } else {
                "chat-menu-pin"
            },
            MessageAction::TogglePin { pin: !self.pinned },
            true,
            false,
        ))
        .item(entry("chat-menu-delete", MessageAction::Delete, true, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_chord_needs_alt_and_the_platform_modifier() {
        let chord = |platform, control, alt, shift| Modifiers {
            platform,
            control,
            alt,
            shift,
            ..Modifiers::default()
        };
        if cfg!(target_os = "macos") {
            assert!(is_secret_chord(chord(true, false, true, false)));
            assert!(!is_secret_chord(chord(false, true, true, false)));
        } else {
            assert!(is_secret_chord(chord(false, true, true, false)));
            assert!(!is_secret_chord(chord(true, false, true, false)));
        }
        assert!(!is_secret_chord(Modifiers::default()));
        assert!(!is_secret_chord(chord(true, true, true, true)));
    }

    #[test]
    fn pinned_preview_texts_follow_the_language() {
        use crate::i18n::Lang;
        let ru = I18n::new(Lang::Ru);
        assert_eq!(pinned_preview_text(&ru, &PinnedPreview::Text("Get".into())), "Get");
        assert_eq!(
            pinned_preview_text(&ru, &PinnedPreview::Secret { length: 24 }),
            "••• 24 символа"
        );
        assert_eq!(
            pinned_preview_text(&ru, &PinnedPreview::Blank { length: 3 }),
            "3 символа"
        );
    }
}
