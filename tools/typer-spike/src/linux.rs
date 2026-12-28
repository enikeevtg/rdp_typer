//! Набор на linux через X11: XTest + временная подмена раскладки.
//!
//! Только X11 (в том числе окна XWayland, если мы сами в той же сессии XWayland
//! и окно RDP-клиента — X11-окно). Wayland-композитор не даст
//! нам ввод в чужие окна — в 0.2.0 это не поддерживается.
//!
//! Способ `remap`: для каждой кодовой точки берём свободный кейкод (все
//! keysym = NoSymbol), назначаем ему keysym символа через ChangeKeyboardMapping
//! и нажимаем его через XTest. Так клиент видит «настоящую» клавишу с нужным
//! символом, а FreeRDP/Remmina сами решают, как отправить её на сервер.
//!
//! ГОНКА: клиент переводит кейкод в keysym в момент обработки события, по
//! тогдашней раскладке. Если сразу же переназначить тот же кейкод, клиент мог
//! ещё не обработать предыдущее нажатие и увидит уже новый символ. Поэтому
//! используем пул из нескольких свободных кейкодов по кругу: кейкод
//! переназначается, только когда до него дошла очередь снова, плюс после каждой
//! подмены делаем круговой запрос к серверу (GetInputFocus). `remap-slow`
//! дополнительно спит после каждой подмены — для диагностики гонки.

use std::fmt::Display;
use std::thread::sleep;
use std::time::Duration;

use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, Keycode, Window};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

use crate::{Options, Step};

/// Способы набора; первый — по умолчанию.
pub const METHODS: &[&str] = &["remap", "remap-slow"];

/// Размер пула свободных кейкодов.
const POOL: usize = 8;
/// Пауза после подмены в `remap-slow`.
const SLOW_PAUSE: Duration = Duration::from_millis(20);

const XK_RETURN: u32 = 0xff0d;
const XK_TAB: u32 = 0xff09;
const XK_SHIFT_L: u32 = 0xffe1;

fn err<E: Display>(e: E) -> String {
    e.to_string()
}

/// Keysym для кодовой точки: Latin-1 как есть, остальное — Unicode-keysym.
fn keysym_for(c: char) -> u32 {
    let cp = u32::from(c);
    match cp {
        0x20..=0x7e | 0xa0..=0xff => cp,
        _ => 0x0100_0000 + cp,
    }
}

pub fn type_steps(steps: &[Step], options: &Options) -> Result<(), String> {
    let slow = match options.method.as_deref() {
        None | Some("remap") => false,
        Some("remap-slow") => true,
        Some(other) => return Err(format!("неизвестный способ «{other}»")),
    };
    if std::env::var_os("DISPLAY").is_none() {
        return Err(wayland_hint("переменная DISPLAY не задана"));
    }
    let (conn, screen_num) =
        RustConnection::connect(None).map_err(|e| wayland_hint(&format!("нет связи с X11: {e}")))?;
    let root = conn.setup().roots[screen_num].root;
    report_active_window(&conn, root)?;

    let mut kb = Keyboard::load(&conn, slow)?;
    let result = run(&mut kb, root, steps, options);
    // kb восстанавливает раскладку в Drop, в том числе при ошибке.
    drop(kb);
    result
}

fn wayland_hint(reason: &str) -> String {
    format!(
        "{reason}. Wayland в версии 0.2.0 не поддерживается: окна других приложений \
         через XWayland недоступны. Запустите сеанс X11 (Xorg) и RDP-клиент в нём."
    )
}

/// Печатает активное окно и подсказки для известных клиентов.
fn report_active_window(conn: &RustConnection, root: Window) -> Result<(), String> {
    let net_active = atom(conn, b"_NET_ACTIVE_WINDOW")?;
    let reply = conn
        .get_property(false, root, net_active, AtomEnum::WINDOW, 0, 1)
        .map_err(err)?
        .reply()
        .map_err(err)?;
    let win = reply.value32().and_then(|mut v| v.next()).unwrap_or(0);
    if win == 0 {
        let reason = "активное X11-окно не найдено (_NET_ACTIVE_WINDOW пуст)";
        return Err(if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            wayland_hint(reason)
        } else {
            reason.to_owned()
        });
    }
    let class = conn
        .get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
        .map_err(err)?
        .reply()
        .map_err(err)?
        .value;
    let class = String::from_utf8_lossy(&class).replace('\0', " ").trim().to_owned();
    let utf8 = atom(conn, b"UTF8_STRING")?;
    let net_name = atom(conn, b"_NET_WM_NAME")?;
    let mut name = conn
        .get_property(false, win, net_name, utf8, 0, 256)
        .map_err(err)?
        .reply()
        .map_err(err)?
        .value;
    if name.is_empty() {
        name = conn
            .get_property(false, win, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 256)
            .map_err(err)?
            .reply()
            .map_err(err)?
            .value;
    }
    println!(
        "Активное окно: 0x{win:x}\n  WM_CLASS: {class}\n  Заголовок: {}",
        String::from_utf8_lossy(&name)
    );
    let lower = class.to_lowercase();
    if lower.contains("freerdp") {
        println!(
            "Подсказка (FreeRDP): если текст искажён, запустите клиент с \
             /kbd:unicode:on (FreeRDP 3; проверено по cmdline.c master) \
             или /kbd-unicode (FreeRDP 2.x, не проверено)."
        );
    } else if lower.contains("remmina") {
        println!(
            "Подсказка (Remmina): в настройках подключения RDP, вкладка «Дополнительно», \
             попробуйте «Раскладка клавиатуры» (keymap) и флажок «Использовать клиентскую \
             раскладку» (Use client keyboard mapping) — названия по памяти, не проверено."
        );
    }
    Ok(())
}

fn atom(conn: &RustConnection, name: &[u8]) -> Result<u32, String> {
    Ok(conn.intern_atom(false, name).map_err(err)?.reply().map_err(err)?.atom)
}

/// Раскладка с пулом свободных кейкодов; в Drop возвращает NoSymbol.
struct Keyboard<'a> {
    conn: &'a RustConnection,
    slow: bool,
    /// Столбцов keysym на кейкод.
    width: u8,
    pool: Vec<Keycode>,
    /// Что сейчас назначено кейкоду из пула.
    assigned: Vec<u32>,
    next: usize,
    ret: Keycode,
    tab: Keycode,
    shift: Keycode,
}

impl<'a> Keyboard<'a> {
    fn load(conn: &'a RustConnection, slow: bool) -> Result<Self, String> {
        let setup = conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let count = max - min + 1;
        let map = conn
            .get_keyboard_mapping(min, count)
            .map_err(err)?
            .reply()
            .map_err(err)?;
        let width = map.keysyms_per_keycode;
        let rows: Vec<&[u32]> = map.keysyms.chunks(usize::from(width)).collect();
        let find = |sym: u32, what: &str| -> Result<Keycode, String> {
            rows.iter()
                .position(|r| r.contains(&sym))
                .and_then(|i| u8::try_from(i).ok())
                .map(|i| min + i)
                .ok_or_else(|| format!("в раскладке нет клавиши {what}"))
        };
        let pool: Vec<Keycode> = rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.iter().all(|&s| s == 0))
            .filter_map(|(i, _)| u8::try_from(i).ok().map(|i| min + i))
            .take(POOL)
            .collect();
        if pool.is_empty() {
            return Err("нет свободных кейкодов для подмены раскладки".into());
        }
        println!("Свободные кейкоды: {pool:?}");
        Ok(Self {
            conn,
            slow,
            width,
            assigned: vec![0; pool.len()],
            pool,
            next: 0,
            ret: find(XK_RETURN, "Return")?,
            tab: find(XK_TAB, "Tab")?,
            shift: find(XK_SHIFT_L, "Shift_L")?,
        })
    }

    fn set_mapping(&self, keycode: Keycode, sym: u32) -> Result<(), String> {
        let syms = vec![sym; usize::from(self.width)];
        self.conn
            .change_keyboard_mapping(1, keycode, self.width, &syms)
            .map_err(err)?;
        Ok(())
    }

    /// Круговой запрос: сервер обработал всё, что мы отправили до него.
    fn sync(&self) -> Result<(), String> {
        self.conn.get_input_focus().map_err(err)?.reply().map_err(err)?;
        Ok(())
    }

    /// Берёт следующий кейкод пула и назначает ему keysym (если ещё не назначен).
    fn keycode_for(&mut self, sym: u32) -> Result<Keycode, String> {
        let i = self.next;
        self.next = (self.next + 1) % self.pool.len();
        let keycode = self.pool[i];
        if self.assigned[i] != sym {
            self.set_mapping(keycode, sym)?;
            self.assigned[i] = sym;
            self.sync()?;
            if self.slow {
                sleep(SLOW_PAUSE);
            }
        }
        Ok(keycode)
    }

    fn fake(&self, root: Window, kind: u8, keycode: Keycode) -> Result<(), String> {
        self.conn
            .xtest_fake_input(kind, keycode, 0, root, 0, 0, 0)
            .map_err(err)?;
        self.conn.flush().map_err(err)
    }

    fn tap(&self, root: Window, keycode: Keycode, hold: Duration) -> Result<(), String> {
        self.fake(root, KEY_PRESS_EVENT, keycode)?;
        sleep(hold);
        self.fake(root, KEY_RELEASE_EVENT, keycode)?;
        self.sync()
    }
}

impl Drop for Keyboard<'_> {
    fn drop(&mut self) {
        for &keycode in &self.pool {
            let _ = self.set_mapping(keycode, 0);
        }
        let _ = self.conn.flush();
        let _ = self.sync();
    }
}

fn run(kb: &mut Keyboard<'_>, root: Window, steps: &[Step], options: &Options) -> Result<(), String> {
    for step in steps {
        match step {
            Step::Text(text) => {
                // Графема — по одной кодовой точке.
                for c in text.chars() {
                    let keycode = kb.keycode_for(keysym_for(c))?;
                    kb.tap(root, keycode, options.hold)?;
                }
            }
            Step::Return { shift } => {
                if *shift {
                    kb.fake(root, KEY_PRESS_EVENT, kb.shift)?;
                }
                kb.tap(root, kb.ret, options.hold)?;
                if *shift {
                    kb.fake(root, KEY_RELEASE_EVENT, kb.shift)?;
                }
            }
            Step::Tab => kb.tap(root, kb.tab, options.hold)?,
        }
        if !options.delay.is_zero() {
            sleep(options.delay);
        }
    }
    kb.sync()
}
