//! RDP Typer: точка входа.
//!
//! Режимы: обычный (настоящий бэкенд, `RDP_TYPER_DATA_DIR` меняет папку данных),
//! `--demo` (фейки и временная папка с данными 0.1.0, настоящие данные не
//! трогаются) и `--smoke-test` (выйти после двух кадров главного окна).

mod demo;
mod host;
mod i18n;
mod launch;
mod ui;
mod windows;

use std::process;
use std::time::Duration;

use gpui::App;
use gpui_component::Theme;
use host::ModelHost;
use i18n::{I18n, Lang};
use launch::{Args, Launch};

/// Сколько ждать первого кадра в `--smoke-test`, секунд.
const SMOKE_TIMEOUT_SECS: u64 = 15;

fn main() {
    let args = Args::parse(std::env::args().skip(1));
    let mut launch = Launch::prepare(args);
    // Временная папка демо удаляется при выходе из приложения.
    let temp = launch.temp.take();
    let i18n = I18n::new(Lang::detect());

    let app = gpui_platform::application();
    windows::on_reopen(&app);
    app.run(move |cx: &mut App| {
        gpui_component::init(cx);
        Theme::sync_system_appearance(None, cx);
        let mut temp = temp;
        cx.on_app_quit(move |_| {
            drop(temp.take());
            async {}
        })
        .detach();

        let host = ModelHost::new(launch, i18n, cx);
        windows::init(&host, cx);
        let opened = windows::open_main(&host, cx);

        cx.spawn(async move |cx| {
            let Some(window) = opened.await else {
                process::exit(1);
            };
            if args.smoke_test {
                let chats = cx.update(|cx| host.read(cx).model().rows().len());
                // Ждём два кадра подряд: первый рисует окно, второй подтверждает, что отрисовка идёт.
                let _ = cx.update(|cx| {
                    window.update(cx, |_, window, _| {
                        window.on_next_frame(move |window, _| {
                            window.on_next_frame(move |_, cx| {
                                println!("smoke-test: ok, чатов: {chats}");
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
