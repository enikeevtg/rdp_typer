//! Главное окно: боковая колонка и чат, диалоги поверх.
//!
//! Ширина колонки и «свёрнута» берутся из `UiPrefs` модели. Во время
//! перетаскивания границы ширина держится локально и записывается в модель
//! один раз при отпускании кнопки.

use gpui::{
    AppContext as _, Context, CursorStyle, DragMoveEvent, Empty, Entity, InteractiveElement as _, IntoElement,
    MouseButton, MouseUpEvent, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div,
    px,
};
use typer_model::UiPrefs;

use crate::host::ModelHost;
use crate::ui::chat::ChatView;
use crate::ui::dialogs::DialogsHost;
use crate::ui::sidebar::Sidebar;
use crate::ui::{observe_host, theme};

/// Ширина полосы, за которую тянут границу колонки.
const HANDLE_WIDTH: f32 = 5.0;

/// Метка перетаскивания границы.
#[derive(Clone)]
struct SidebarDrag;

impl Render for SidebarDrag {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub struct MainWindow {
    host: Entity<ModelHost>,
    sidebar: Entity<Sidebar>,
    chat: Entity<ChatView>,
    dialogs: Entity<DialogsHost>,
    /// Ширина колонки в ходе перетаскивания.
    dragging_width: Option<f64>,
}

impl MainWindow {
    pub fn new(host: Entity<ModelHost>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        observe_host(&host, cx);
        Self {
            sidebar: cx.new(|cx| Sidebar::new(host.clone(), window, cx)),
            chat: cx.new(|cx| ChatView::new(host.clone(), window, cx)),
            dialogs: cx.new(|cx| DialogsHost::new(host.clone(), window, cx)),
            host,
            dragging_width: None,
        }
    }

    fn finish_drag(&mut self, _: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(width) = self.dragging_width.take() {
            self.host
                .update(cx, |host, cx| host.act(cx, |m| m.set_sidebar_width(width)));
        }
    }
}

impl Render for MainWindow {
    #[allow(clippy::cast_possible_truncation)] // ширина в пикселях: потеря точности не важна
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let prefs = self.host.read(cx).model().ui_prefs();
        let width = if prefs.sidebar_collapsed {
            UiPrefs::SIDEBAR_COLLAPSED_WIDTH
        } else {
            self.dragging_width.unwrap_or(prefs.sidebar_width)
        };
        let range = UiPrefs::SIDEBAR_WIDTH_RANGE;
        let (min, max) = (*range.start(), *range.end());

        let mut root = div()
            .id("main-window")
            .size_full()
            .flex()
            .bg(theme::window_background(cx))
            .text_color(theme::text(cx))
            .child(
                div()
                    .w(px(width as f32))
                    .h_full()
                    .flex_none()
                    .bg(theme::sidebar_background(cx))
                    .child(self.sidebar.clone()),
            );
        if !prefs.sidebar_collapsed {
            root = root
                .child(
                    div()
                        .id("sidebar-resize")
                        .w(px(HANDLE_WIDTH))
                        .h_full()
                        .flex_none()
                        .cursor(CursorStyle::ResizeLeftRight)
                        .border_l_1()
                        .border_color(theme::border(cx))
                        .on_drag(SidebarDrag, |drag, _, _, cx| cx.new(|_| drag.clone())),
                )
                .on_drag_move(
                    cx.listener(move |this, event: &DragMoveEvent<SidebarDrag>, _window, cx| {
                        let x = f64::from(event.event.position.x - event.bounds.origin.x);
                        this.dragging_width = Some(x.clamp(min, max));
                        cx.notify();
                    }),
                )
                .on_mouse_up(MouseButton::Left, cx.listener(Self::finish_drag))
                .on_mouse_up_out(MouseButton::Left, cx.listener(Self::finish_drag));
        }
        root.child(div().flex_1().min_w_0().h_full().child(self.chat.clone()))
            .child(self.dialogs.clone())
    }
}
