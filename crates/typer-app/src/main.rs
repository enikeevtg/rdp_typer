//! RDP Typer: точка входа и главное окно.

mod i18n;

use std::process;
use std::time::Duration;

use gpui::{
    App, AppContext as _, Context, FontWeight, IntoElement, ParentElement as _, Render, Styled as _, Task,
    TitlebarOptions, Window, WindowHandle, WindowOptions, div, px,
};
use gpui_component::{ActiveTheme as _, Root, Theme, TitleBar};
use i18n::{I18n, Lang};

/// Сколько ждать первого кадра в `--smoke-test`, секунд.
const SMOKE_TIMEOUT_SECS: u64 = 15;
/// Число для примера склонения в главном окне.
const SAMPLE_COUNT: u64 = 15_230;

/// Содержимое главного окна.
struct MainView {
    i18n: I18n,
}

impl Render for MainView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .text_size(px(28.0))
                    .font_weight(FontWeight::BOLD)
                    .child(self.i18n.tr("app-heading")),
            )
            .child(div().child(self.i18n.tr("app-tagline")))
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.i18n.chars_count(SAMPLE_COUNT)),
            )
    }
}

fn main() {
    let smoke_test = std::env::args().skip(1).any(|arg| arg == "--smoke-test");
    let lang = Lang::detect();

    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        Theme::sync_system_appearance(None, cx);

        cx.spawn(async move |cx| {
            let opened = cx.update(|cx| open_main_window(lang, cx));
            let window = match opened.await {
                Ok(window) => window,
                Err(err) => {
                    eprintln!("не удалось открыть окно: {err:#}");
                    process::exit(1);
                }
            };
            cx.update(|cx| cx.activate(true));
            if smoke_test {
                // Ждём два кадра подряд: первый рисует окно, второй подтверждает, что отрисовка идёт.
                let _ = cx.update(|cx| {
                    window.update(cx, |_, window, _| {
                        window.on_next_frame(|window, _| {
                            window.on_next_frame(|_, cx| {
                                println!("smoke-test: ok");
                                cx.quit();
                            });
                        });
                    })
                });
                cx.background_executor()
                    .timer(Duration::from_secs(SMOKE_TIMEOUT_SECS))
                    .await;
                eprintln!("smoke-test: первый кадр не появился за {SMOKE_TIMEOUT_SECS} с");
                process::exit(1);
            }
        })
        .detach();
    });
}

/// Открывает главное окно.
fn open_main_window(lang: Lang, cx: &mut App) -> Task<gpui::Result<WindowHandle<Root>>> {
    let i18n = I18n::new(lang);
    let title = i18n.tr("app-title");
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            ..TitleBar::title_bar_options()
        }),
        ..WindowOptions::default()
    };
    cx.open_window(options, |window, cx| {
        Theme::sync_system_appearance(Some(window), cx);
        let view = cx.new(|_| MainView { i18n });
        cx.new(|cx| Root::new(view, window, cx))
    })
}
