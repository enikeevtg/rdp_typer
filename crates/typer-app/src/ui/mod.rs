//! Экраны приложения. У каждого файла свой владелец; общее — только `theme`.
//!
//! Каждый экран — структура GPUI `Render` с конструктором
//! `new(host: Entity<ModelHost>, window: &mut Window, cx: &mut Context<Self>)`.

use gpui::{Context, Entity};

use crate::host::ModelHost;

pub mod chat;
pub mod credentials;
pub mod dialogs;
pub mod main_window;
pub mod settings;
pub mod sidebar;
pub mod theme;

/// Подписывает экран на изменения модели: после любого действия, события
/// бэкенда или такта экран перерисуется. Звать в конструкторе экрана.
pub fn observe_host<V: 'static>(host: &Entity<ModelHost>, cx: &mut Context<V>) {
    cx.observe(host, |_, _, cx| cx.notify()).detach();
}
