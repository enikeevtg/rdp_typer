//! Общие отступы, размеры и цвета поверх темы `gpui-component`, чтобы все
//! экраны выглядели одинаково (образец — docs/screenshots/main-window.png).
//! Цвета берутся из активной темы, светлой или тёмной.

// Каркас: часть помощников понадобится экранам позже.
#![allow(dead_code)]

use gpui::{App, Div, Hsla, Pixels, Styled as _, div, px};
use gpui_component::ActiveTheme as _;

// Отступы.
pub fn space_xs() -> Pixels {
    px(4.0)
}
pub fn space_sm() -> Pixels {
    px(8.0)
}
pub fn space_md() -> Pixels {
    px(12.0)
}
pub fn space_lg() -> Pixels {
    px(16.0)
}
pub fn space_xl() -> Pixels {
    px(24.0)
}

// Скругления.
pub fn radius_sm() -> Pixels {
    px(6.0)
}
pub fn radius_md() -> Pixels {
    px(10.0)
}
/// Пузырь сообщения.
pub fn radius_bubble() -> Pixels {
    px(16.0)
}

// Размеры текста.
pub fn text_title() -> Pixels {
    px(17.0)
}
pub fn text_body() -> Pixels {
    px(14.0)
}
pub fn text_caption() -> Pixels {
    px(12.0)
}

/// Высота шапок боковой колонки и чата (они стоят на одной линии).
pub fn header_height() -> Pixels {
    px(52.0)
}

// Цвета.
pub fn window_background(cx: &App) -> Hsla {
    cx.theme().background
}
pub fn sidebar_background(cx: &App) -> Hsla {
    cx.theme().sidebar
}
pub fn border(cx: &App) -> Hsla {
    cx.theme().border
}
pub fn text(cx: &App) -> Hsla {
    cx.theme().foreground
}
pub fn muted_text(cx: &App) -> Hsla {
    cx.theme().muted_foreground
}
/// Акцентный синий: выбранный сегмент, закрепление, кнопка отправки.
pub fn accent(cx: &App) -> Hsla {
    cx.theme().primary
}
/// Фон выбранной строки списка.
pub fn selected_background(cx: &App) -> Hsla {
    cx.theme().list_active
}
pub fn hover_background(cx: &App) -> Hsla {
    cx.theme().list_hover
}
/// Фон пузыря отправленного сообщения.
pub fn bubble_background(cx: &App) -> Hsla {
    cx.theme().primary.opacity(0.16)
}
/// Окно сессии открыто.
pub fn status_open(cx: &App) -> Hsla {
    cx.theme().success
}
/// Набор остановлен, предупреждения.
pub fn warning(cx: &App) -> Hsla {
    cx.theme().warning
}
pub fn danger(cx: &App) -> Hsla {
    cx.theme().danger
}

/// Вид полосы над историей.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Info,
    Warning,
    Danger,
}

/// Цвет текста и фон полосы по виду.
pub fn tone_colors(tone: Tone, cx: &App) -> (Hsla, Hsla) {
    let base = match tone {
        Tone::Info => cx.theme().primary,
        Tone::Warning => cx.theme().warning,
        Tone::Danger => cx.theme().danger,
    };
    (base, base.opacity(0.10))
}

/// Шапка панели: единая высота, нижняя линия.
pub fn pane_header(cx: &App) -> Div {
    div()
        .h(header_height())
        .flex_none()
        .flex()
        .items_center()
        .px(space_lg())
        .border_b_1()
        .border_color(border(cx))
}

/// Горизонтальная полоса (баннер) на всю ширину.
pub fn banner(tone: Tone, cx: &App) -> Div {
    let (color, background) = tone_colors(tone, cx);
    div()
        .w_full()
        .flex_none()
        .px(space_lg())
        .py(space_sm())
        .bg(background)
        .text_color(color)
        .text_size(text_body())
        .border_b_1()
        .border_color(border(cx))
}
