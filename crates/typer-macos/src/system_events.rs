//! Блокировка экрана и смена пользователя (перенос наблюдателей из `main.swift`).
//!
//! У блокировки экрана и смены активного пользователя разные уведомления:
//! `com.apple.screenIsLocked` приходит от распределённого центра, а
//! `sessionDidResignActive` — от центра `NSWorkspace`. Наблюдатели ставятся
//! на главном потоке один раз; обработчик можно заменить в любой момент.

use std::ptr::NonNull;
use std::sync::{Arc, Mutex, MutexGuard, Once};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{NSWorkspace, NSWorkspaceSessionDidResignActiveNotification};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSObjectProtocol, NSString,
};
use typer_platform::{Notify, SystemEvents};

/// Токен наблюдателя: снимается при разрушении центра, то есть с процессом.
struct Observer(#[allow(dead_code)] Retained<ProtocolObject<dyn NSObjectProtocol>>);

// SAFETY: токен потокобезопасен, как и `NSNotificationCenter`.
unsafe impl Send for Observer {}
// SAFETY: см. выше.
unsafe impl Sync for Observer {}

#[derive(Default)]
struct Shared {
    handler: Mutex<Option<Notify>>,
}

impl Shared {
    fn handler(&self) -> MutexGuard<'_, Option<Notify>> {
        self.handler.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn fire(&self) {
        let handler = self.handler().clone();
        if let Some(handler) = handler {
            handler();
        }
    }
}

/// Ставит оба наблюдателя; только на главном потоке.
fn install(shared: &Arc<Shared>) -> Vec<Observer> {
    let observe = |center: &NSNotificationCenter, name: &NSString| {
        let shared = Arc::clone(shared);
        let block = RcBlock::new(move |_: NonNull<NSNotification>| shared.fire());
        // SAFETY: блок не захватывает объектов Objective-C; очередь не задана,
        // поэтому вызов идёт на потоке отправителя.
        Observer(unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block) })
    };
    let distributed = NSDistributedNotificationCenter::defaultCenter();
    let locked = NSString::from_str("com.apple.screenIsLocked");
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: статическое имя уведомления из AppKit.
    let resigned = unsafe { NSWorkspaceSessionDidResignActiveNotification };
    vec![observe(&distributed, &locked), observe(&workspace, resigned)]
}

#[derive(Default)]
pub struct MacSystemEvents {
    shared: Arc<Shared>,
    install: Once,
    observers: Mutex<Vec<Observer>>,
}

impl MacSystemEvents {
    pub fn new() -> Self {
        Self::default()
    }
}

impl SystemEvents for MacSystemEvents {
    fn set_on_session_lock(&self, handler: Notify) {
        *self.shared.handler() = Some(handler);
        self.install.call_once(|| {
            let made = if objc2::MainThreadMarker::new().is_some() {
                install(&self.shared)
            } else {
                // Уведомления доставляются циклом событий главного потока.
                let shared = Arc::clone(&self.shared);
                let out = Arc::new(Mutex::new(Vec::new()));
                let slot = Arc::clone(&out);
                dispatch2::DispatchQueue::main().exec_sync(move || {
                    *slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = install(&shared);
                });
                std::mem::take(&mut *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
            };
            *self.observers.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = made;
        });
    }
}
