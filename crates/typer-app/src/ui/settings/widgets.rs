//! Общие части формы настроек: секции-карточки, строки, переключатель-сегменты,
//! шаговые кнопки и поля настроек чата (их используют и глобальные настройки,
//! и окно настроек сессии).

use gpui::{
    AnyElement, App, ClickEvent, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_component::button::Button;
use gpui_component::switch::Switch;
use gpui_component::{Disableable as _, IconName, Sizable as _};
use typer_core::{ChatSettings, Newline};
use typer_model::{DELAY_LIMIT_MS, HOLD_LIMIT_MS, step_pause};

use crate::i18n::I18n;
use crate::ui::theme;

/// Заголовок секции над карточкой.
pub fn section_title(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .px(theme::space_md())
        .pt(theme::space_lg())
        .pb(theme::space_sm())
        .text_size(theme::text_body())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme::text(cx))
        .child(text_of(text))
}

fn text_of(text: impl Into<SharedString>) -> SharedString {
    text.into()
}

/// Карточка: строки одна под другой, между ними тонкие линии.
pub fn card(rows: Vec<AnyElement>, cx: &App) -> Div {
    let last = rows.len().saturating_sub(1);
    let border = theme::border(cx);
    div()
        .w_full()
        .flex()
        .flex_col()
        .rounded(theme::radius_md())
        .bg(theme::card_background(cx))
        .children(rows.into_iter().enumerate().map(move |(i, row)| {
            let mut wrapper = div().w_full().px(theme::space_lg()).py(theme::space_sm()).child(row);
            if i < last {
                wrapper = wrapper.border_b_1().border_color(border);
            }
            wrapper
        }))
}

/// Строка: подпись слева, элементы управления справа.
pub fn row() -> Div {
    div()
        .w_full()
        .min_h(px(32.0))
        .flex()
        .items_center()
        .gap(theme::space_md())
        .text_size(theme::text_body())
}

/// Строка «подпись слева, управление справа».
pub fn labeled(label: impl Into<SharedString>, control: impl IntoElement) -> Div {
    row()
        .child(div().flex_1().min_w_0().child(text_of(label)))
        .child(div().flex_none().child(control))
}

/// Подпись с пояснением под ней (для переключателей).
pub fn label_with_hint(label: impl Into<SharedString>, hint: impl Into<SharedString>, cx: &App) -> Div {
    div().flex().flex_col().child(div().child(text_of(label))).child(
        div()
            .text_size(theme::text_caption())
            .text_color(theme::muted_text(cx))
            .child(text_of(hint)),
    )
}

/// Пояснение мелким серым текстом под карточкой или внутри неё.
pub fn caption(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .w_full()
        .text_size(theme::text_caption())
        .text_color(theme::muted_text(cx))
        .child(text_of(text))
}

/// Пояснение под карточкой с отступом, как у подписей секций.
pub fn footer(text: impl Into<SharedString>, cx: &App) -> Div {
    caption(text, cx).px(theme::space_md()).pt(theme::space_sm())
}

/// Красная строка ошибки.
pub fn error_line(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .w_full()
        .text_size(theme::text_caption())
        .text_color(theme::danger(cx))
        .child(text_of(text))
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// Вариант переключателя-сегментов.
pub struct Segment {
    pub label: SharedString,
    pub selected: bool,
    pub on_click: ClickHandler,
}

/// Переключатель из нескольких вариантов (аналог `Picker` с `.segmented`).
pub fn segmented(id: &str, segments: Vec<Segment>, cx: &App) -> Div {
    let (fill, fill_text, plain_text) = (theme::accent(cx), theme::on_accent(cx), theme::text(cx));
    div()
        .flex()
        .rounded(theme::radius_sm())
        .bg(theme::border(cx))
        .p(px(2.0))
        .children(segments.into_iter().enumerate().map(|(i, segment)| {
            let item = div()
                .id(SharedString::from(format!("{id}-{i}")))
                .min_w(px(64.0))
                .px(theme::space_md())
                .py(px(3.0))
                .flex()
                .justify_center()
                .rounded(px(5.0))
                .cursor_pointer()
                .child(segment.label)
                .on_click(segment.on_click);
            if segment.selected {
                item.bg(fill).text_color(fill_text)
            } else {
                item.text_color(plain_text)
            }
        }))
}

/// Пара кнопок «−» и «+» (аналог `Stepper`).
pub fn stepper(
    id: &str,
    on_decrease: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    on_increase: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    can_decrease: bool,
    can_increase: bool,
) -> Div {
    div()
        .flex()
        .gap(theme::space_xs())
        .child(
            Button::new(SharedString::from(format!("{id}-dec")))
                .icon(IconName::Minus)
                .small()
                .outline()
                .disabled(!can_decrease)
                .on_click(on_decrease),
        )
        .child(
            Button::new(SharedString::from(format!("{id}-inc")))
                .icon(IconName::Plus)
                .small()
                .outline()
                .disabled(!can_increase)
                .on_click(on_increase),
        )
}

/// Строка «подпись, значение рядом, кнопки справа».
pub fn stepper_row(
    id: &str,
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    buttons: Div,
    cx: &App,
) -> Div {
    let _ = id;
    row()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .gap(theme::space_md())
                .child(text_of(label))
                .child(div().text_color(theme::muted_text(cx)).child(text_of(value))),
        )
        .child(buttons)
}

/// Переключатель с подписью слева.
pub fn switch_row<V: 'static>(
    id: &str,
    label: impl IntoElement,
    checked: bool,
    on_change: impl Fn(&mut V, bool, &mut Window, &mut Context<V>) + 'static + Copy,
    cx: &mut Context<V>,
) -> Div {
    switch_row_enabled(id, label, checked, true, on_change, cx)
}

/// Переключатель с подписью слева; `enabled == false` — выключен.
pub fn switch_row_enabled<V: 'static>(
    id: &str,
    label: impl IntoElement,
    checked: bool,
    enabled: bool,
    on_change: impl Fn(&mut V, bool, &mut Window, &mut Context<V>) + 'static + Copy,
    cx: &mut Context<V>,
) -> Div {
    row().child(div().flex_1().min_w_0().child(label)).child(
        Switch::new(SharedString::from(id.to_owned()))
            .checked(checked)
            .disabled(!enabled)
            .on_click(cx.listener(move |this, checked: &bool, window, cx| on_change(this, *checked, window, cx))),
    )
}

/// Поля настроек чата: перевод строки, отступы, паузы. Тот же набор — в настройках
/// новой сессии (с отступами) и в окне настроек сессии (без них).
/// Каждое изменение зовёт `set` с новыми настройками целиком.
pub fn chat_fields<V: 'static>(
    prefix: &str,
    settings: ChatSettings,
    show_indent: bool,
    i18n: &I18n,
    set: fn(&mut V, ChatSettings, &mut Window, &mut Context<V>),
    cx: &mut Context<V>,
) -> Vec<AnyElement> {
    let mut rows: Vec<AnyElement> = Vec::new();

    let newline_segment = |label: String, newline: Newline, cx: &mut Context<V>| Segment {
        label: label.into(),
        selected: settings.newline == newline,
        on_click: Box::new(cx.listener(move |this, _: &ClickEvent, window, cx| {
            set(this, ChatSettings { newline, ..settings }, window, cx);
        })),
    };
    let segments = vec![
        newline_segment(i18n.tr("settings-newline-enter"), Newline::Enter, cx),
        newline_segment(i18n.tr("settings-newline-shift-enter"), Newline::ShiftEnter, cx),
    ];
    rows.push(
        labeled(
            i18n.tr("settings-newline"),
            segmented(&format!("{prefix}-newline"), segments, cx),
        )
        .into_any_element(),
    );

    if show_indent {
        rows.push(
            switch_row(
                &format!("{prefix}-indent"),
                label_with_hint(
                    i18n.tr("settings-strip-indent"),
                    i18n.tr("settings-strip-indent-hint"),
                    cx,
                ),
                settings.strip_indent,
                move |this: &mut V, checked, window, cx| {
                    set(
                        this,
                        ChatSettings {
                            strip_indent: checked,
                            ..settings
                        },
                        window,
                        cx,
                    );
                },
                cx,
            )
            .into_any_element(),
        );
    }

    rows.push(pause_row(
        &format!("{prefix}-delay"),
        i18n.tr("settings-pause"),
        settings.delay_ms,
        DELAY_LIMIT_MS,
        move |s, value| ChatSettings { delay_ms: value, ..s },
        settings,
        i18n,
        set,
        cx,
    ));
    rows.push(pause_row(
        &format!("{prefix}-hold"),
        i18n.tr("settings-hold"),
        settings.hold_ms,
        HOLD_LIMIT_MS,
        move |s, value| ChatSettings { hold_ms: value, ..s },
        settings,
        i18n,
        set,
        cx,
    ));
    rows
}

/// Шаг паузы: до 5 мс по 1 мс, дальше по 5 мс.
#[allow(clippy::too_many_arguments)] // собирается из разных настроек в одном месте
fn pause_row<V: 'static>(
    id: &str,
    label: String,
    value: u32,
    limit: u32,
    with_value: fn(ChatSettings, u32) -> ChatSettings,
    settings: ChatSettings,
    i18n: &I18n,
    set: fn(&mut V, ChatSettings, &mut Window, &mut Context<V>),
    cx: &mut Context<V>,
) -> AnyElement {
    let (down, up) = (step_pause(value, false, limit), step_pause(value, true, limit));
    let buttons = stepper(
        id,
        cx.listener(move |this, _: &ClickEvent, window, cx| set(this, with_value(settings, down), window, cx)),
        cx.listener(move |this, _: &ClickEvent, window, cx| set(this, with_value(settings, up), window, cx)),
        value > 0,
        value < limit,
    );
    let shown = i18n.tr_with("settings-ms", [("value", u64::from(value).into())]);
    stepper_row(id, label, shown, buttons, cx).into_any_element()
}
