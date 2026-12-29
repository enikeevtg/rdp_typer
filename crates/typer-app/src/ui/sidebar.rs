//! Боковая колонка: список сессий, фильтр, сворачивание, меню строки (владелец: U1a).
//!
//! Порт `Sidebar` и `ChatListView` из `MainWindowView.swift`. Свёрнутая колонка
//! не скрывается, а сужается до кнопок: вверху «развернуть», внизу настройки.
//! Выбор — один щелчок, двойной щелчок открывает окно сессии или запускает
//! подключение. Опасные действия меню спрашивают подтверждение.

mod icons;

use std::collections::HashMap;

use gpui::{
    App, AppContext as _, ClickEvent, Context, ElementId, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, px,
};
use gpui_component::button::ButtonVariant;
use gpui_component::dialog::AlertDialog;
use gpui_component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_component::tooltip::Tooltip;
use gpui_component::{Icon, StyledExt as _, WindowExt as _};
use typer_core::CredentialSession;
use typer_model::{SidebarEmpty, SidebarFilter, SidebarRow, SidebarView, WindowStatus};
use uuid::Uuid;

use crate::host::{KeyPlace, ModelHost};
use crate::ui::credentials::CredentialKey;
use crate::ui::{settings, theme};

/// Высота кнопки-значка.
const ICON_BUTTON: f32 = 26.0;

/// Что подтверждает диалог.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Destructive {
    History,
    Credentials,
    Chat,
}

pub struct Sidebar {
    host: Entity<ModelHost>,
    focus: FocusHandle,
    /// Кнопки с ключом по чатам: меню хранит свои состояния в сущностях.
    keys: HashMap<Uuid, Entity<CredentialKey>>,
}

impl Sidebar {
    pub fn new(host: Entity<ModelHost>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Как `reconcileSelection` в Swift: выбранная строка, ушедшая из списка
        // (фильтр, закрытие окна), заменяется первой видимой.
        cx.observe(&host, |this, _, cx| {
            this.reconcile_selection(cx);
            cx.notify();
        })
        .detach();
        Self {
            host,
            focus: cx.focus_handle(),
            keys: HashMap::new(),
        }
    }

    /// Кнопка с ключом строки; создаётся при первом показе.
    fn key(&mut self, chat_id: Uuid, cx: &mut Context<Self>) -> Entity<CredentialKey> {
        let host = self.host.clone();
        self.keys
            .entry(chat_id)
            .or_insert_with(|| cx.new(|cx| CredentialKey::new(host, chat_id, KeyPlace::Sidebar, ICON_BUTTON, cx)))
            .clone()
    }

    fn reconcile_selection(&mut self, cx: &mut Context<Self>) {
        let view = self.host.read(cx).model().sidebar();
        let selected_visible = view.rows.iter().any(|r| r.selected);
        let selected = self.host.read(cx).model().selected_chat_id();
        if selected.is_some() && !selected_visible {
            let first = view.rows.first().map(|r| r.chat_id);
            self.host.update(cx, |h, cx| h.act(cx, |m| m.select(first)));
        }
    }

    fn set_collapsed(&self, collapsed: bool, cx: &mut App) {
        self.host
            .update(cx, |h, cx| h.act(cx, |m| m.set_sidebar_collapsed(collapsed)));
    }

    fn set_filter(&self, filter: SidebarFilter, cx: &mut App) {
        self.host.update(cx, |h, cx| {
            h.act(cx, |m| {
                m.set_filter(filter);
                // Как в Swift: при смене фильтра без выбора выбирается первая строка.
                if m.selected_chat_id().is_none() {
                    let first = m.sidebar().rows.first().map(|r| r.chat_id);
                    m.select(first);
                }
            });
        });
    }

    fn move_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        let view = self.host.read(cx).model().sidebar();
        if view.rows.is_empty() {
            return;
        }
        let current = view.rows.iter().position(|r| r.selected);
        let last = view.rows.len() - 1;
        let next = match current {
            None if step > 0 => 0,
            None => last,
            Some(i) => i.saturating_add_signed(step).min(last),
        };
        let id = view.rows[next].chat_id;
        self.host.update(cx, |h, cx| h.act(cx, |m| m.select(Some(id))));
    }

    fn on_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers.modified() {
            return;
        }
        match keys.key.as_str() {
            "up" => self.move_selection(-1, cx),
            "down" => self.move_selection(1, cx),
            "enter" => {
                if let Some(id) = self.host.read(cx).model().selected_chat_id() {
                    open_session(&self.host, id, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    // MARK: Шапка и подвал

    fn header(&self, collapsed: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let i18n = self.host.read(cx).i18n().clone();
        let tip = i18n.tr(if collapsed {
            "sidebar-expand"
        } else {
            "sidebar-collapse"
        });
        let mut row = div()
            .h(theme::header_height())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(9.0))
            .border_b_1()
            .border_color(theme::border(cx))
            .child(icon_button(
                "sidebar-toggle",
                icons::panel_left(),
                tip,
                theme::text(cx),
                cx.listener(move |this, _, _, cx| this.set_collapsed(!collapsed, cx)),
                cx,
            ));
        if !collapsed {
            row = row.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::text_title())
                    .font_semibold()
                    .child(i18n.tr("sidebar-title")),
            );
        }
        row
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let host = self.host.clone();
        let tip = self.host.read(cx).i18n().tr("sidebar-settings");
        div()
            .h(px(40.0))
            .flex_none()
            .flex()
            .items_center()
            .px(px(9.0))
            .border_t_1()
            .border_color(theme::border(cx))
            .child(icon_button(
                "sidebar-settings",
                icons::settings(),
                tip,
                theme::text(cx),
                move |_, _, cx| crate::windows::open_settings(&host, cx).detach(),
                cx,
            ))
    }

    // MARK: Фильтр и список

    fn filter_bar(&self, filter: SidebarFilter, cx: &mut Context<Self>) -> impl IntoElement {
        let i18n = self.host.read(cx).i18n().clone();
        let options = [
            (SidebarFilter::All, "sidebar-filter-all"),
            (SidebarFilter::Open, "sidebar-filter-open"),
            (SidebarFilter::Closed, "sidebar-filter-closed"),
        ];
        let this = cx.entity();
        // Три сегмента одной ширины; выбранный залит акцентом, как в Swift.
        div().flex_none().p(theme::space_sm()).child(
            div()
                .w_full()
                .flex()
                .rounded(theme::radius_sm())
                .bg(theme::border(cx))
                .p(px(2.0))
                .children(options.into_iter().map(|(value, key)| {
                    let this = this.clone();
                    let item = div()
                        .id(key)
                        .flex_1()
                        .flex_basis(px(0.0))
                        .min_w_0()
                        .py(px(3.0))
                        .flex()
                        .justify_center()
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .text_size(theme::text_body())
                        .child(i18n.tr(key))
                        .on_click(move |_, _, cx| this.update(cx, |this, cx| this.set_filter(value, cx)));
                    if value == filter {
                        item.bg(theme::accent(cx)).text_color(theme::on_accent(cx))
                    } else {
                        item.text_color(theme::text(cx))
                    }
                })),
        )
    }

    fn list(&mut self, view: &SidebarView, cx: &mut Context<Self>) -> impl IntoElement {
        // Ключ есть, только когда на этой ОС работают учётные данные.
        let available = self.host.read(cx).model().credentials_available();
        let rows: Vec<_> = view
            .rows
            .iter()
            .enumerate()
            .map(|(ix, row)| {
                let key = available.then(|| self.key(row.chat_id, cx));
                self.row(ix, row, key, cx).into_any_element()
            })
            .collect();
        div()
            .id("sidebar-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(theme::space_sm())
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(rows)
    }

    #[allow(clippy::too_many_lines)] // разметка строки целиком
    fn row(
        &self,
        ix: usize,
        row: &SidebarRow,
        key: Option<Entity<CredentialKey>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let i18n = self.host.read(cx).i18n().clone();
        let id = row.chat_id;
        let dimmed = !row.active;
        let title = if row.title.is_empty() {
            i18n.tr("sidebar-row-untitled")
        } else {
            row.title.clone()
        };
        let state_note = match row.status {
            WindowStatus::Connecting => Some(i18n.tr("sidebar-row-connecting")),
            _ if !row.active => Some(i18n.tr("sidebar-row-closed")),
            WindowStatus::NeedsVisit => Some(i18n.tr("sidebar-row-needs-visit")),
            _ => None,
        };
        let primary = theme::text(cx);
        let secondary = theme::muted_text(cx);
        let accent = theme::accent(cx);
        let pin_tip = i18n.tr(if row.pinned {
            "sidebar-row-unpin"
        } else {
            "sidebar-row-pin"
        });
        let pinned = row.pinned;

        let caption_text = match state_note {
            Some(note) => format!("{} {note}", row.client_name),
            None => row.client_name.clone(),
        };
        let caption = div()
            .truncate()
            .text_size(theme::text_caption())
            .text_color(secondary)
            .child(caption_text);

        let info = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .py(px(2.0))
            .text_color(if dimmed { secondary } else { primary })
            .when_dimmed(dimmed)
            .child(div().truncate().text_size(theme::text_body()).child(title))
            .child(caption);

        let host = self.host.clone();
        let focus = self.focus.clone();
        let mut container = div()
            .id(ElementId::from(("sidebar-row", ix)))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(4.0))
            .rounded(theme::radius_sm())
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover_background(cx)))
            .on_click(move |event: &ClickEvent, window, cx| {
                window.focus(&focus, cx);
                if event.click_count() >= 2 {
                    open_session(&host, id, cx);
                } else {
                    host.update(cx, |h, cx| h.act(cx, |m| m.select(Some(id))));
                }
            });
        if row.selected {
            container = container.bg(theme::selected_background(cx));
        }
        if let Some(key) = key {
            // Нажатие на ключ не выбирает строку и не открывает сессию.
            container = container.child(
                div()
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(key),
            );
        }
        let host = self.host.clone();
        let pin = icon_button_with_id(
            ElementId::from(("sidebar-pin", ix)),
            if pinned { icons::pin_filled() } else { icons::pin() },
            pin_tip,
            if pinned { accent } else { secondary },
            move |_, _, cx| {
                host.update(cx, |h, cx| h.act(cx, |m| m.set_pinned(!pinned, id)));
            },
            cx,
        );
        let host = self.host.clone();
        container
            .child(info)
            .child(pin)
            .context_menu(move |menu, _window, cx| row_menu(menu, &host, id, cx))
    }

    fn empty_state(&self, empty: &SidebarEmpty, cx: &mut Context<Self>) -> impl IntoElement {
        let i18n = self.host.read(cx).i18n().clone();
        let (title, description) = match empty {
            SidebarEmpty::NoClosed => (i18n.tr("sidebar-empty-closed-title"), None),
            SidebarEmpty::NoOpen { client_names } => {
                let clients = if client_names.is_empty() {
                    i18n.tr("sidebar-empty-default-client")
                } else {
                    client_names.join(", ")
                };
                (
                    i18n.tr("sidebar-empty-open-title"),
                    Some(i18n.tr_with("sidebar-empty-open-description", [("clients", clients.as_str().into())])),
                )
            }
        };
        let mut column = div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(theme::space_sm())
            .px(theme::space_lg())
            .text_color(theme::muted_text(cx))
            .child(icons::monitor().size(px(30.0)))
            .child(div().font_semibold().text_size(theme::text_body()).child(title));
        if let Some(description) = description {
            column = column.child(div().text_size(theme::text_caption()).text_center().child(description));
        }
        column
    }
}

/// Тонкий помощник: затемнение ряда неактивной сессии.
trait DimExt: gpui::Styled + Sized {
    fn when_dimmed(self, dimmed: bool) -> Self {
        if dimmed { self.opacity(0.7) } else { self }
    }
}
impl<T: gpui::Styled> DimExt for T {}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        let view = self.host.read(cx).model().sidebar();
        let mut root = div()
            .id("sidebar")
            .key_context("Sidebar")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .text_color(theme::text(cx))
            .child(self.header(view.collapsed, cx));
        root = if view.collapsed {
            root.child(div().flex_1())
        } else {
            let body = if let Some(empty) = &view.empty {
                self.empty_state(empty, cx).into_any_element()
            } else {
                self.list(&view, cx).into_any_element()
            };
            root.child(self.filter_bar(view.filter, cx)).child(body)
        };
        root.child(self.footer(cx))
    }
}

// MARK: Действия

/// Двойной щелчок и Enter: показать окно или подключиться.
fn open_session(host: &Entity<ModelHost>, id: Uuid, cx: &mut App) {
    host.update(cx, |h, cx| {
        h.act(cx, |m| {
            m.select(Some(id));
            if m.can_open_session(id) {
                m.open_session(id);
            }
        });
    });
}

fn icon_button(
    id: &'static str,
    icon: Icon,
    tip: String,
    color: gpui::Hsla,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    icon_button_with_id(ElementId::from(id), icon, tip, color, on_click, cx)
}

/// Кнопка-значок без рамки, с подсказкой. Щелчок не доходит до строки.
fn icon_button_with_id(
    id: ElementId,
    icon: Icon,
    tip: String,
    color: gpui::Hsla,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let tip = SharedString::from(tip);
    div()
        .id(id)
        .flex_none()
        .size(px(ICON_BUTTON))
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::radius_sm())
        .cursor_pointer()
        .hover(|s| s.bg(theme::hover_background(cx)))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            on_click(event, window, cx);
        })
        .child(icon.size_4().text_color(color))
}

/// Контекстное меню строки; доступность пунктов — из `AppModel::chat_menu`.
fn row_menu(
    menu: gpui_component::menu::PopupMenu,
    host: &Entity<ModelHost>,
    id: Uuid,
    cx: &mut App,
) -> gpui_component::menu::PopupMenu {
    let (info, i18n) = {
        let host = host.read(cx);
        (host.model().chat_menu(id), host.i18n().clone())
    };
    let Some(info) = info else { return menu };
    let item = |key: &str| PopupMenuItem::new(i18n.tr(key));

    let open_label = if info.active {
        "sidebar-menu-show-window"
    } else {
        "sidebar-menu-connect"
    };
    let open = item(open_label).disabled(!info.can_open_session).on_click({
        let host = host.clone();
        move |_, _, cx| open_session(&host, id, cx)
    });
    let pin = item(if info.pinned {
        "sidebar-menu-unpin"
    } else {
        "sidebar-menu-pin"
    })
    .on_click({
        let host = host.clone();
        let pinned = info.pinned;
        move |_, _, cx| {
            host.update(cx, |h, cx| h.act(cx, |m| m.set_pinned(!pinned, id)));
        }
    });
    let settings_item = item("sidebar-menu-settings").on_click({
        let host = host.clone();
        move |_, window, cx| settings::open_chat_settings(&host, id, window, cx)
    });
    let destructive = |key: &str, enabled: bool, kind: Destructive| {
        let host = host.clone();
        item(key).danger().disabled(!enabled).on_click(move |_, window, cx| {
            confirm_destructive(&host, id, kind, window, cx);
        })
    };
    let mut menu = menu.item(open).separator().item(pin).item(settings_item).separator();
    menu = menu.item(destructive(
        "sidebar-menu-clear-history",
        info.can_clear_history,
        Destructive::History,
    ));
    menu = menu.item(destructive(
        "sidebar-menu-delete-credentials",
        info.can_delete_credentials,
        Destructive::Credentials,
    ));
    menu.separator().item(destructive(
        "sidebar-menu-delete-chat",
        info.can_delete_chat,
        Destructive::Chat,
    ))
}

/// Диалог подтверждения очистки, удаления данных или сессии (как `confirmationDialog` в Swift).
fn confirm_destructive(host: &Entity<ModelHost>, id: Uuid, kind: Destructive, window: &mut Window, cx: &mut App) {
    let (session, count, title, i18n) = {
        let host = host.read(cx);
        let model = host.model();
        let Some(row) = model.row(id) else { return };
        let session = CredentialSession::of_chat(&row.chat);
        let count = model.credential_count(&session);
        let title = if row.chat.title.is_empty() {
            host.i18n().tr("sidebar-row-untitled")
        } else {
            row.chat.title.clone()
        };
        (session, count, title, host.i18n().clone())
    };
    let (action_key, title_key, message) = match kind {
        Destructive::History => (
            "sidebar-confirm-clear-history-action",
            "sidebar-confirm-clear-history-title",
            i18n.tr("sidebar-confirm-clear-history-message"),
        ),
        Destructive::Credentials => (
            "sidebar-confirm-delete-credentials-action",
            "sidebar-confirm-delete-credentials-title",
            i18n.tr_with(
                "sidebar-confirm-delete-credentials-message",
                [("count", (count as u64).into())],
            ),
        ),
        Destructive::Chat if count > 0 => (
            "sidebar-confirm-delete-chat-action",
            "sidebar-confirm-delete-chat-title",
            i18n.tr_with(
                "sidebar-confirm-delete-chat-message-with-credentials",
                [("count", (count as u64).into())],
            ),
        ),
        Destructive::Chat => (
            "sidebar-confirm-delete-chat-action",
            "sidebar-confirm-delete-chat-title",
            i18n.tr("sidebar-confirm-delete-chat-message"),
        ),
    };
    let heading = SharedString::from(i18n.tr_with(title_key, [("title", title.as_str().into())]));
    let message = SharedString::from(message);
    let action = SharedString::from(i18n.tr(action_key));
    let cancel = SharedString::from(i18n.tr("sidebar-confirm-cancel"));
    let host = host.clone();
    window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
        let host = host.clone();
        let session = session.clone();
        alert
            .confirm()
            .title(heading.clone())
            .description(message.clone())
            .ok_text(action.clone())
            .ok_variant(ButtonVariant::Danger)
            .cancel_text(cancel.clone())
            .on_ok(move |_, _, cx| {
                host.update(cx, |h, cx| {
                    h.act(cx, |m| match kind {
                        Destructive::History => m.clear_history(id, &session),
                        Destructive::Credentials => m.delete_credentials(id, &session, count),
                        Destructive::Chat => m.delete_chat(id, Some(&session), Some(count)),
                    });
                });
                true
            })
    });
}
