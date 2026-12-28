//! Набор на macOS: синтетические CGEvent с Unicode-строкой (как `UnicodeTypist.swift`).

use std::thread::sleep;
use std::time::Duration;

use objc2_app_kit::NSWorkspace;
use objc2_application_services::AXIsProcessTrusted;
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventType,
};

use crate::{Options, Step};

/// Способы набора; первый — по умолчанию.
pub const METHODS: &[&str] = &["unicode"];

/// Метка своих событий (`eventSourceUserData`), "RDPT".
const EVENT_MARKER: i64 = 0x5244_5054;
const KEY_RETURN: u16 = 36;
const KEY_TAB: u16 = 48;
const KEY_SHIFT: u16 = 56;
/// Shift с битом левой клавиши (NX_DEVICELSHIFTKEYMASK), как у физической клавиатуры.
const SHIFT_FLAGS: u64 = CGEventFlags::MaskShift.0 | 0x02;
/// Не больше 20 единиц UTF-16 за событие.
const MAX_UNITS: usize = 20;

pub fn type_steps(steps: &[Step], options: &Options) -> Result<(), String> {
    // SAFETY: простой вызов C-функции без аргументов.
    if !unsafe { AXIsProcessTrusted() } {
        return Err("нет доступа к Универсальному доступу. Откройте «Системные настройки → \
             Конфиденциальность и безопасность → Универсальный доступ», включите терминал, \
             из которого запущена программа, и запустите её снова"
            .into());
    }
    print_frontmost();

    let source =
        CGEventSource::new(CGEventSourceStateID::Private).ok_or("не удалось создать источник событий клавиатуры")?;
    CGEventSource::set_user_data(Some(&source), EVENT_MARKER);
    let poster = Poster { source: &source };

    for step in steps {
        match step {
            Step::Text(text) => poster.unicode(text, options.hold)?,
            Step::Return { shift: false } => poster.tap(KEY_RETURN, 0, options.hold)?,
            Step::Return { shift: true } => {
                // Shift отдельными событиями flagsChanged вокруг Return.
                poster.modifier(KEY_SHIFT, true, SHIFT_FLAGS)?;
                poster.tap(KEY_RETURN, SHIFT_FLAGS, options.hold)?;
                poster.modifier(KEY_SHIFT, false, 0)?;
            }
            Step::Tab => poster.tap(KEY_TAB, 0, options.hold)?,
        }
        pause(options.delay);
    }
    Ok(())
}

fn pause(d: Duration) {
    if !d.is_zero() {
        sleep(d);
    }
}

fn print_frontmost() {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication();
    match app {
        Some(app) => {
            let name = app.localizedName().map(|s| s.to_string());
            let bundle = app.bundleIdentifier().map(|s| s.to_string());
            println!(
                "Активное приложение: {} ({})",
                name.as_deref().unwrap_or("?"),
                bundle.as_deref().unwrap_or("?")
            );
        }
        None => println!("Активное приложение: не определено"),
    }
}

struct Poster<'a> {
    source: &'a CGEventSource,
}

impl Poster<'_> {
    fn event(&self, key: u16, down: bool) -> Result<objc2_core_foundation::CFRetained<CGEvent>, String> {
        CGEvent::new_keyboard_event(Some(self.source), key, down)
            .ok_or_else(|| "не удалось создать событие клавиатуры".to_owned())
    }

    fn post(event: &CGEvent) {
        // Метка и в самом событии: источник её не всегда переносит.
        CGEvent::set_integer_value_field(Some(event), CGEventField::EventSourceUserData, EVENT_MARKER);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(event));
    }

    fn key(&self, key: u16, down: bool, flags: u64) -> Result<(), String> {
        let event = self.event(key, down)?;
        CGEvent::set_flags(Some(&event), CGEventFlags(flags));
        Self::post(&event);
        Ok(())
    }

    /// Модификатор — событием flagsChanged, как от клавиатуры.
    fn modifier(&self, key: u16, down: bool, flags: u64) -> Result<(), String> {
        let event = self.event(key, down)?;
        CGEvent::set_type(Some(&event), CGEventType::FlagsChanged);
        CGEvent::set_flags(Some(&event), CGEventFlags(flags));
        Self::post(&event);
        Ok(())
    }

    fn tap(&self, key: u16, flags: u64, hold: Duration) -> Result<(), String> {
        self.key(key, true, flags)?;
        pause(hold);
        self.key(key, false, flags)
    }

    /// Unicode-строка в событии с кодом клавиши 0; длинную графему режем.
    fn unicode(&self, text: &str, hold: Duration) -> Result<(), String> {
        let units: Vec<u16> = text.encode_utf16().collect();
        for chunk in units.chunks(MAX_UNITS) {
            for down in [true, false] {
                let event = self.event(0, down)?;
                CGEvent::set_flags(Some(&event), CGEventFlags(0));
                // SAFETY: указатель и длина берутся из одного живого среза.
                unsafe {
                    CGEvent::keyboard_set_unicode_string(Some(&event), chunk.len() as _, chunk.as_ptr());
                }
                Self::post(&event);
                if down {
                    pause(hold);
                }
            }
        }
        Ok(())
    }
}
