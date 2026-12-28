//! Общие отступы, размеры и цвета поверх темы `gpui-component`, чтобы все
//! экраны выглядели одинаково (образец — docs/screenshots/main-window.png).
//! Цвета берутся из активной темы, светлой или тёмной.

use std::rc::Rc;

use gpui::{App, Div, Global, Hsla, Pixels, Styled as _, Window, div, px};
use gpui_component::{ActiveTheme as _, Theme, ThemeConfig, ThemeConfigColors, ThemeMode};

/// Акцент и выделение для одной темы: системный синий macOS.
struct Palette {
    accent: &'static str,
    selection: &'static str,
    list_active: &'static str,
}

const LIGHT: Palette = Palette {
    accent: "#007AFF",
    selection: "#007AFF40",
    list_active: "#00000014",
};
const DARK: Palette = Palette {
    accent: "#0A84FF",
    selection: "#0A84FF59",
    list_active: "#FFFFFF1F",
};

/// Принудительный вид (только демо: `RDP_TYPER_APPEARANCE`), иначе системный.
struct ForcedMode(ThemeMode);

impl Global for ForcedMode {}

/// Разбор `light` или `dark`.
pub fn parse_mode(text: &str) -> Option<ThemeMode> {
    match text.trim().to_lowercase().as_str() {
        "light" => Some(ThemeMode::Light),
        "dark" => Some(ThemeMode::Dark),
        _ => None,
    }
}

/// Запоминает принудительный вид для всех окон.
pub fn force_mode(mode: ThemeMode, cx: &mut App) {
    cx.set_global(ForcedMode(mode));
}

/// Применяет вид: принудительный или системный.
pub fn sync_appearance(window: Option<&mut Window>, cx: &mut App) {
    match cx.try_global::<ForcedMode>().map(|forced| forced.0) {
        Some(mode) => Theme::change(mode, window, cx),
        None => Theme::sync_system_appearance(window, cx),
    }
}

fn tinted(config: &ThemeConfig, palette: &Palette) -> ThemeConfig {
    let mut config = config.clone();
    let colors: &mut ThemeConfigColors = &mut config.colors;
    colors.primary = Some(palette.accent.into());
    colors.primary_foreground = Some("#FFFFFF".into());
    colors.ring = Some(palette.accent.into());
    colors.selection = Some(palette.selection.into());
    colors.list_active = Some(palette.list_active.into());
    config
}

/// Подменяет акцент светлой и тёмной тем `gpui-component` (в тёмной он почти
/// белый, а выделение тёмно-синее). Звать после `gpui_component::init` и до
/// выбора режима: смена режима подхватывает эти настройки.
pub fn install(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.light_theme = Rc::new(tinted(&theme.light_theme, &LIGHT));
        theme.dark_theme = Rc::new(tinted(&theme.dark_theme, &DARK));
    });
}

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
/// Текст и значки поверх акцента.
pub fn on_accent(cx: &App) -> Hsla {
    cx.theme().primary_foreground
}
/// Фон полей, кнопок и закрытых пузырей: нейтральная заливка темы.
pub fn muted_background(cx: &App) -> Hsla {
    cx.theme().muted
}
/// Фон карточек настроек.
pub fn card_background(cx: &App) -> Hsla {
    cx.theme().secondary.opacity(0.55)
}
/// Заливка элементов управления (поле записи сочетания).
pub fn control_background(cx: &App) -> Hsla {
    cx.theme().secondary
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
    Warning,
    Danger,
}

/// Цвет текста и фон полосы по виду.
pub fn tone_colors(tone: Tone, cx: &App) -> (Hsla, Hsla) {
    let base = match tone {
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
