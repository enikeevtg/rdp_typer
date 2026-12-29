//! Кнопка с ключом и меню записей (порт `CredentialMenu` из `CredentialViews.swift`).
//!
//! Нажатие просит доступ: `unlock_credentials`. Если подтверждение не нужно,
//! меню открывается сразу; если нужно, кнопка запоминает, что ждёт ответа, и
//! меню откроется, когда модель выдаст `CredentialAccessGranted`. Любая потеря
//! доступа (блокировка экрана, простой, закрытие окна) закрывает меню.
//!
//! Кнопка одна на чат и место (строка колонки, шапка чата): состояние меню
//! хранит её сущность, а чат можно сменить через [`CredentialKey::set_chat`].

use gpui::{
    Anchor, App, Context, ElementId, Entity, Focusable as _, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Window, div, px,
};
use gpui_component::Selectable;
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use gpui_component::popover::Popover;
use gpui_component::tooltip::Tooltip;
use typer_core::CredentialSession;
use typer_model::{CredentialAccessState, UnlockStart};
use uuid::Uuid;

use super::icons;
use crate::host::{KeyPlace, KeySlot, ModelHost};
use crate::ui::theme;

/// Ширина меню записей.
const MENU_MIN_WIDTH: f32 = 220.0;

pub struct CredentialKey {
    host: Entity<ModelHost>,
    chat_id: Uuid,
    place: KeyPlace,
    /// Сторона кнопки.
    size: f32,
    /// Меню открыто, пока оно есть.
    menu: Option<Entity<PopupMenu>>,
    /// Доступ открыт и нужно построить меню (на следующей отрисовке, где есть окно).
    want_open: bool,
    menu_subscription: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl CredentialKey {
    pub fn new(host: Entity<ModelHost>, chat_id: Uuid, place: KeyPlace, size: f32, cx: &mut Context<Self>) -> Self {
        // Ответ на запрос подтверждения приходит сменой модели.
        let observed = cx.observe(&host, |this, host, cx| {
            let slot = this.slot();
            if host.update(cx, |host, _| host.take_menu_grant(slot)) {
                this.want_open = true;
            }
            cx.notify();
        });
        Self {
            host,
            chat_id,
            place,
            size,
            menu: None,
            want_open: false,
            menu_subscription: None,
            _subscriptions: vec![observed],
        }
    }

    /// Кнопка теперь относится к другому чату: меню прежнего закрывается.
    pub fn set_chat(&mut self, chat_id: Uuid, cx: &mut Context<Self>) {
        if self.chat_id != chat_id {
            self.chat_id = chat_id;
            self.close(cx);
        }
    }

    fn slot(&self) -> KeySlot {
        KeySlot {
            chat_id: self.chat_id,
            place: self.place,
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.want_open = false;
        self.menu = None;
        self.menu_subscription = None;
        cx.notify();
    }

    /// Нажатие на ключ: открыть доступ и, если он открыт, показать меню.
    fn pressed(&mut self, cx: &mut Context<Self>) {
        let slot = self.slot();
        let start = self.host.update(cx, |host, cx| {
            let start = host.act(cx, typer_model::AppModel::unlock_credentials);
            if start == UnlockStart::Prompting {
                host.wait_for_menu(slot);
            }
            start
        });
        if start == UnlockStart::Unlocked {
            self.want_open = true;
        }
        cx.notify();
    }

    /// Строит меню записей сессии. `None` — записей не получить (ошибка уже в полосе).
    fn build_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chat_id = self.chat_id;
        let (session, i18n, can_send) = {
            let host = self.host.read(cx);
            let Some(row) = host.model().row(chat_id) else { return };
            (
                CredentialSession::of_chat(&row.chat),
                host.i18n().clone(),
                host.model().can_send(chat_id),
            )
        };
        let choices = self
            .host
            .update(cx, |host, cx| host.act(cx, |m| m.credential_choices(&session)));
        let Some(choices) = choices else { return };
        let host = self.host.clone();
        let settings_label = i18n.tr("credentials-menu-settings");
        let session_for_menu = session.clone();
        let menu = PopupMenu::build(window, cx, move |mut menu, _, _| {
            menu = menu.min_w(px(MENU_MIN_WIDTH));
            for choice in &choices {
                let (host, session, id) = (host.clone(), session_for_menu.clone(), choice.id);
                menu = menu.item(PopupMenuItem::new(choice.name.clone()).disabled(!can_send).on_click(
                    move |_, _, cx| {
                        host.update(cx, |h, cx| h.act(cx, |m| m.send_credential(id, chat_id, &session)));
                    },
                ));
            }
            if !choices.is_empty() {
                menu = menu.separator();
            }
            let (host, session) = (host.clone(), session_for_menu.clone());
            menu.item(
                PopupMenuItem::new(settings_label.clone())
                    .icon(icons::sliders())
                    .on_click(move |_, _, cx| {
                        host.update(cx, |h, cx| h.act(cx, |m| m.open_credential_editor(&session)));
                    }),
            )
        });
        self.menu_subscription =
            Some(cx.subscribe_in(&menu, window, |this, _, _: &gpui::DismissEvent, _, cx| this.close(cx)));
        menu.focus_handle(cx).focus(window, cx);
        self.menu = Some(menu);
    }
}

/// Сама кнопка: значок в квадрате с подсказкой.
#[derive(IntoElement)]
struct KeyTrigger {
    id: ElementId,
    size: f32,
    color: Hsla,
    hover: Hsla,
    enabled: bool,
    tip: SharedString,
    open: bool,
}

impl Selectable for KeyTrigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for KeyTrigger {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let hover = self.hover;
        let tip = self.tip;
        let mut button = div()
            .id(self.id)
            .flex_none()
            .size(px(self.size))
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::radius_sm())
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .child(icons::key().size_4().text_color(self.color));
        if self.open {
            button = button.bg(hover);
        }
        if self.enabled {
            button.cursor_pointer().hover(move |s| s.bg(hover))
        } else {
            button.opacity(0.4)
        }
    }
}

impl Render for CredentialKey {
    #[allow(clippy::cast_possible_truncation)] // идентификатор элемента: потеря старших бит не важна
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (access, i18n) = {
            let host = self.host.read(cx);
            (host.model().credential_access(), host.i18n().clone())
        };
        // Доступ потерян: меню, открытое с прежним доступом, закрывается.
        if access == CredentialAccessState::Unlocked {
            if self.want_open && self.menu.is_none() {
                self.want_open = false;
                self.build_menu(window, cx);
            }
        } else if self.menu.is_some() || self.want_open {
            self.close(cx);
        }

        let this = cx.entity();
        let menu = self.menu.clone();
        let trigger = KeyTrigger {
            id: ElementId::from(("credential-key-button", self.chat_id.as_u128() as usize)),
            size: self.size,
            color: theme::muted_text(cx),
            hover: theme::hover_background(cx),
            enabled: access != CredentialAccessState::Authenticating,
            tip: SharedString::from(i18n.tr("credentials-key")),
            open: false,
        };
        Popover::new(ElementId::from((
            "credential-key",
            (self.chat_id.as_u128() as usize) ^ (self.place as usize),
        )))
        .appearance(false)
        .overlay_closable(false)
        .anchor(Anchor::TopLeft)
        .trigger(trigger)
        .open(menu.is_some())
        .on_open_change(move |open, _window, cx| {
            if *open {
                this.update(cx, Self::pressed);
            } else {
                this.update(cx, Self::close);
            }
        })
        .content(move |_, _, _| match &menu {
            Some(menu) => menu.clone().into_any_element(),
            None => div().into_any_element(),
        })
    }
}
