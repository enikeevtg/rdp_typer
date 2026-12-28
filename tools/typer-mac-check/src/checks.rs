//! Проверки бэкенда. Каждая печатает ход и возвращает `Verdict`.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use typer_core::{ChatSettings, Newline, WINDOWS_APP_CLIENT_ID};
use typer_platform::{
    AuthOutcome, Backend, CredentialSession, HotKeyAction, HotKeyBindings, KeyboardModeKind, Platform, RdpClient,
    SecretKeyStore, StatusLabels, StopReason, TypingOutcome, TypingRequest, WindowRef,
};
use typer_store::{CredentialStore, KeyError, StoreError};

use crate::args::{Command, TypeOpts};
use crate::io::{
    Verdict, ask_yes_no, bad, countdown, flush, info, ok, prompt, report, sleep_secs, wait_enter, wait_for,
};

/// Контрольная строка: копия `CONTROL_TEXT` из `typer-spike`.
const CONTROL_TEXT: &str = "\
1 Latin: The quick brown fox jumps over the lazy dog 0123456789
2 ASCII: !@#$%^&*()_+-=[]{};':\",./<>?\\|`~
3 Кириллица: Съешь же ещё этих мягких французских булок, ЁЛКА
4 Типографика: «ёлки» — „палки“ … №5 ±10 °C € ½ ≠ →
5 Эмодзи: 👍🏽 🇷🇺 😀
\t6 Таб в начале строки
    7 Четыре пробела в начале
8 Конец";

const LONG_WAIT: Duration = Duration::from_secs(600);

/// Выполняет команду; `true` — проверка пройдена.
pub fn run(backend: &Backend, command: &Command) -> bool {
    let (name, verdict) = match command {
        Command::Permissions { request } => ("permissions", permissions(backend, *request)),
        Command::Windows { seconds } => ("windows", windows(backend, *seconds)),
        Command::Mode => ("mode", mode(backend)),
        Command::Raise { title } => ("raise", raise(backend, title)),
        Command::Type(opts) => ("type", type_check(backend, opts, true)),
        Command::StopTest { title } => ("stop-test", stop_test(backend, title.as_deref())),
        Command::Hotkeys { seconds } => ("hotkeys", hotkeys(backend, *seconds)),
        Command::Clipboard => ("clipboard", clipboard(backend)),
        Command::Status { seconds } => ("status", status(backend, *seconds)),
        Command::Keychain => ("keychain", keychain()),
        Command::Auth => ("auth", auth(backend)),
        Command::LaunchDevice { name } => ("launch-device", launch_device(backend, name)),
        Command::LaunchFile { path } => ("launch-file", launch_file(backend, path)),
        Command::All => return all(backend),
    };
    !report(name, verdict).is_fail()
}

fn client() -> RdpClient {
    RdpClient::windows_app()
}

/// Клиенты по умолчанию для macOS; задаются службе окон перед любым поиском.
fn configure(backend: &Backend) {
    backend.windows.configure(RdpClient::defaults_for(Platform::MacOs));
}

// ---------------------------------------------------------------- разрешения

fn permissions(backend: &Backend, request: bool) -> Verdict {
    let show = |label: &str| {
        let state = backend.permissions.state();
        let mark = |granted: bool| if granted { "выдано" } else { "НЕ выдано" };
        info(format!("{label}: Универсальный доступ — {}", mark(state.accessibility)));
        info(format!("{label}: Мониторинг ввода — {}", mark(state.input_monitoring)));
        state
    };
    let state = show("сейчас");
    if state.all_granted() {
        return Verdict::Pass;
    }
    if request {
        info("показываю системный запрос и открываю настройки; выдайте права терминалу и перезапустите его");
        backend.permissions.request();
        backend.permissions.open_system_settings();
        sleep_secs(3);
        show("после запроса");
    } else {
        info("запустите с --request, чтобы открыть системный запрос");
    }
    Verdict::Fail("не все разрешения выданы (права нужны приложению терминала)".into())
}

// ---------------------------------------------------------------------- окна

fn windows(backend: &Backend, seconds: u64) -> Verdict {
    configure(backend);
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&changes);
    backend.windows.set_on_change(Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
        println!("  ⟳ уведомление: список сессий изменился");
    }));
    info(format!(
        "{seconds} с наблюдаю за окнами; переключайтесь между окнами RDP, чтобы они запомнились"
    ));
    let mut max_sessions = 0;
    let mut max_remembered = 0;
    for second in 1..=seconds {
        let sessions = backend.windows.sessions();
        println!("[{second:>3} с] сессий: {}", sessions.len());
        for session in &sessions {
            match session.window {
                Some(window) => {
                    let process = backend.windows.process_of(window);
                    info(format!(
                        "· «{}»: окно запомнено (#{}), процесс {}",
                        session.title,
                        window.0,
                        process.map_or_else(|| "неизвестен".to_owned(), |p| p.to_string())
                    ));
                }
                None => info(format!("· «{}»: окно не запомнено", session.title)),
            }
        }
        match backend.windows.frontmost_session() {
            Some(front) => info(format!("впереди: «{}» ({})", front.title, front.client_id)),
            None => info("впереди: не окно сессии"),
        }
        max_sessions = max_sessions.max(sessions.len());
        max_remembered = max_remembered.max(sessions.iter().filter(|s| s.window.is_some()).count());
        flush();
        sleep_secs(1);
    }
    info(format!(
        "итого: сессий не более {max_sessions}, запомнено не более {max_remembered}, уведомлений {}",
        changes.load(Ordering::SeqCst)
    ));
    if max_sessions == 0 {
        Verdict::Fail("сессий Windows App не найдено (подключение открыто? есть Универсальный доступ?)".into())
    } else if max_remembered == 0 {
        Verdict::Fail("ни одно окно не запомнено: переключитесь между окнами RDP во время проверки".into())
    } else {
        Verdict::Pass
    }
}

fn mode(backend: &Backend) -> Verdict {
    info("выведите окно Windows App вперёд: режим читается у окна впереди");
    countdown(3, "читаю режим");
    match backend.keyboard_mode.current(&client()) {
        Some(KeyboardModeKind::Unicode) => {
            ok("режим клавиатуры: Unicode");
            Verdict::Pass
        }
        Some(KeyboardModeKind::Scancode) => {
            ok("режим клавиатуры: Scancode");
            Verdict::Pass
        }
        None => Verdict::Fail("режим не прочитался (окно Windows App впереди? меню Keyboard Mode есть?)".into()),
    }
}

// ----------------------------------------------------------------- подъём окна

/// Окно целевой сессии: поднимает его и возвращает ссылку.
fn raise_title(backend: &Backend, title: &str) -> Result<WindowRef, String> {
    configure(backend);
    let known = backend.windows.sessions().into_iter().find(|s| s.title == title);
    let result = if let Some(session) = known {
        info(format!("окно «{title}» уже в списке, поднимаю по ссылке"));
        wait_for(
            |done| backend.windows.raise_session(&session, done),
            Duration::from_secs(30),
        )
    } else {
        info(format!("окна «{title}» нет в списке, ищу по заголовку"));
        wait_for(
            |done| backend.windows.raise_window_titled(title, WINDOWS_APP_CLIENT_ID, done),
            Duration::from_secs(30),
        )
    };
    match result {
        Some(Ok(window)) => {
            ok(format!("окно поднято (#{})", window.0));
            Ok(window)
        }
        Some(Err(error)) => Err(format!("подъём окна не удался: {error}")),
        None => Err("подъём окна не завершился за 30 с".into()),
    }
}

fn raise(backend: &Backend, title: &str) -> Verdict {
    let window = match raise_title(backend, title) {
        Ok(window) => window,
        Err(why) => return Verdict::Fail(why),
    };
    sleep_secs(1);
    match backend.windows.frontmost_session() {
        Some(front) => {
            info(format!("впереди: «{}»", front.title));
            if front.title == title && front.window == Some(window) {
                Verdict::Pass
            } else {
                Verdict::Fail("впереди не то окно, которое поднимали".into())
            }
        }
        None => Verdict::Fail("после подъёма впереди не окно сессии".into()),
    }
}

// ----------------------------------------------------------------------- набор

/// Цель набора.
struct Target {
    window: Option<WindowRef>,
    session: Option<CredentialSession>,
    process: Option<u32>,
}

/// Поднимает окно по заголовку или даёт 3 с на переключение вручную.
fn prepare_target(backend: &Backend, title: Option<&str>) -> Result<Target, String> {
    let Some(title) = title else {
        info("заголовок не указан: набор в окно впереди, без проверки фокуса (как по сочетанию)");
        countdown(3, "переключитесь в окно RDP и щёлкните в поле ввода; набор начнётся");
        return Ok(Target {
            window: None,
            session: None,
            process: None,
        });
    };
    let window = raise_title(backend, title)?;
    // Даём окну и удалённому Windows принять фокус.
    sleep_secs(1);
    let process = backend.windows.process_of(window);
    info(format!(
        "процесс клиента: {}",
        process.map_or_else(
            || "неизвестен (набор пойдёт в общий поток)".to_owned(),
            |p| p.to_string()
        )
    ));
    Ok(Target {
        window: Some(window),
        session: Some(CredentialSession::new(WINDOWS_APP_CLIENT_ID, title)),
        process,
    })
}

/// Набирает текст и печатает прогресс и итог. `None` — набор не завершился за 10 минут.
fn type_text(
    backend: &Backend,
    text: &str,
    settings: ChatSettings,
    switch_mode: bool,
    target: &Target,
) -> Option<TypingOutcome> {
    let mut request = TypingRequest::new(text, settings, client());
    request.switch_keyboard_mode = switch_mode;
    request.target_process = target.process;
    if let (Some(window), Some(session)) = (target.window, target.session.clone()) {
        let windows = Arc::clone(&backend.windows);
        request.verify_focus = Some(Arc::new(move || windows.is_focused(window, &session)));
    }
    let last_decile = Arc::new(AtomicUsize::new(usize::MAX));
    let progress = Arc::new(move |p: typer_platform::TypingProgress| {
        let percent = (p.typed * 100).checked_div(p.total).unwrap_or(100);
        let decile = percent / 10;
        if last_decile.swap(decile, Ordering::SeqCst) != decile {
            println!("  набрано {percent}% ({} из {})", p.typed, p.total);
            flush();
        }
    });
    info("в любой момент можно нажать клавишу или кликнуть мышью: набор должен остановиться");
    let started = Instant::now();
    let outcome = wait_for(
        |done| {
            backend.typist.start(request, progress, done);
        },
        LONG_WAIT,
    )?;
    info(format!("итог: {outcome:?} за {:.1} с", started.elapsed().as_secs_f32()));
    Some(outcome)
}

fn type_check(backend: &Backend, opts: &TypeOpts, confirm: bool) -> Verdict {
    let target = match prepare_target(backend, opts.title.as_deref()) {
        Ok(target) => target,
        Err(why) => return Verdict::Fail(why),
    };
    let settings = ChatSettings {
        newline: if opts.shift_enter {
            Newline::ShiftEnter
        } else {
            Newline::Enter
        },
        strip_indent: false,
        delay_ms: opts.delay_ms,
        hold_ms: opts.hold_ms,
    };
    let text = opts.text.as_deref().unwrap_or(CONTROL_TEXT);
    let outcome = type_text(backend, text, settings, !opts.no_switch_mode, &target);
    match outcome {
        Some(TypingOutcome::Finished) => {
            if opts.text.is_none() && confirm {
                info("сверьте набранное в удалённой Windows с контрольной строкой построчно");
                match ask_yes_no("Набрано без потерь?") {
                    Some(true) => Verdict::Pass,
                    Some(false) => Verdict::Fail("пользователь нашёл расхождения с контрольной строкой".into()),
                    None => Verdict::Skip("набор завершён, сверка не подтверждена".into()),
                }
            } else {
                Verdict::Pass
            }
        }
        Some(TypingOutcome::Stopped { typed, reason }) => {
            Verdict::Fail(format!("набор остановлен после {typed} шагов: {reason:?}"))
        }
        Some(TypingOutcome::Failed(error)) => Verdict::Fail(format!("набор не удался: {error}")),
        None => Verdict::Fail("набор не завершился за 10 минут".into()),
    }
}

fn stop_test(backend: &Backend, title: Option<&str>) -> Verdict {
    let target = match prepare_target(backend, title) {
        Ok(target) => target,
        Err(why) => return Verdict::Fail(why),
    };
    // Около 2000 символов: на 20 мс на символ это около 40 секунд.
    let mut text = String::new();
    for i in 1..=250 {
        let _ = write!(text, "word{i:04} ");
    }
    let settings = ChatSettings {
        delay_ms: 20,
        ..ChatSettings::default()
    };
    info("через пару секунд после начала НАЖМИТЕ любую клавишу (или кликните мышью)");
    match type_text(backend, &text, settings, false, &target) {
        Some(TypingOutcome::Stopped { typed, reason }) => match reason {
            StopReason::UserKey | StopReason::MouseClick => {
                ok(format!("остановка по вводу после {typed} шагов: {reason:?}"));
                Verdict::Pass
            }
            StopReason::UserModifier => {
                ok(format!("остановка по модификатору после {typed} шагов"));
                Verdict::Pass
            }
            other => Verdict::Fail(format!(
                "остановка по другой причине: {other:?} (ожидали UserKey или MouseClick)"
            )),
        },
        Some(TypingOutcome::Finished) => {
            Verdict::Fail("набор дошёл до конца: ввод не остановил его (или вы ничего не нажали)".into())
        }
        Some(TypingOutcome::Failed(error)) => Verdict::Fail(format!("набор не удался: {error}")),
        None => Verdict::Fail("набор не завершился за 10 минут".into()),
    }
}

// ------------------------------------------------------------- сочетания, буфер

fn hotkeys(backend: &Backend, seconds: u64) -> Verdict {
    let bindings = HotKeyBindings::defaults_for(Platform::MacOs);
    for action in HotKeyAction::ALL {
        let hot_key = bindings.get(action);
        info(format!("{action:?}: {} + {:?}", hot_key.key, hot_key.modifiers));
    }
    let fired = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&fired);
    let errors = backend.hotkeys.register(
        &bindings,
        Arc::new(move |action| {
            counter.fetch_add(1, Ordering::SeqCst);
            println!("  ⌨ сработало: {action:?}");
            flush();
        }),
    );
    for (action, error) in &errors {
        bad(format!("{action:?}: {error}"));
    }
    if !errors.is_empty() {
        return Verdict::Fail("сочетания зарегистрированы не все".into());
    }
    ok("оба сочетания зарегистрированы");
    info(format!("{seconds} с жду нажатий; нажмите оба сочетания"));
    sleep_secs(seconds);
    let count = fired.load(Ordering::SeqCst);
    info(format!("сработало раз: {count}"));
    if count == 0 {
        Verdict::Fail("сочетания зарегистрированы, но ни разу не сработали".into())
    } else {
        Verdict::Pass
    }
}

fn clipboard(backend: &Backend) -> Verdict {
    info("внимание: начало буфера обмена будет выведено на экран");
    match backend.clipboard.read_string() {
        Some(text) => {
            let head: String = text.chars().take(80).collect::<String>().replace('\n', "⏎");
            ok(format!("в буфере {} символов; начало: «{head}»", text.chars().count()));
            Verdict::Pass
        }
        None => Verdict::Fail("в буфере нет строки (скопируйте текст и повторите)".into()),
    }
}

// ----------------------------------------------------------------------- значок

fn status(backend: &Backend, seconds: u64) -> Verdict {
    let status = &backend.status;
    status.set_labels(StatusLabels {
        open_window: "Открыть окно".into(),
        open_settings: "Настройки".into(),
        stop: "Остановить набор".into(),
        quit: "Выйти".into(),
    });
    let click = |name: &'static str| -> typer_platform::Notify {
        Arc::new(move || {
            println!("  ▸ выбран пункт: {name}");
            flush();
        })
    };
    status.set_on_open_window(click("Открыть окно"));
    status.set_on_open_settings(click("Настройки"));
    status.set_on_stop(click("Остановить набор"));
    info(format!(
        "значок в строке меню: {seconds} с проценты идут 0→100, можно открыть меню и выбрать пункты"
    ));
    let total_ms = seconds.max(1) * 1000;
    let started = Instant::now();
    loop {
        let elapsed = u64::try_from(started.elapsed().as_millis())
            .unwrap_or(u64::MAX)
            .min(total_ms);
        let typed = usize::try_from(elapsed * 100 / total_ms).unwrap_or(100);
        status.show_progress(typed, 100);
        if elapsed >= total_ms {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    sleep_secs(1);
    status.show_idle();
    info("значок вернулся в простой вид (без процентов)");
    match ask_yes_no("Значок, проценты и пункты меню выглядели правильно?") {
        Some(true) => Verdict::Pass,
        Some(false) => Verdict::Fail("пользователь заметил проблемы со значком".into()),
        None => Verdict::Skip("визуальная оценка не получена".into()),
    }
}

// --------------------------------------------------------------- Связка ключей

/// Каталог данных без побочных эффектов (`default_directory` создаёт его).
fn data_directory() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let base = PathBuf::from(home).join("Library").join("Application Support");
    Some(typer_store::paths::app_directory_in(&base, Platform::MacOs))
}

/// Короткое описание ошибки хранилища без данных из файла.
fn store_error_kind(error: &StoreError) -> &'static str {
    match error {
        StoreError::Io { .. } => "ошибка чтения файла",
        StoreError::Json { .. } => "расшифрованное не разобрано",
        StoreError::ReadBlocked(_) => "файл не прочитан при открытии",
        StoreError::InvalidIndex => "файл повреждён",
        StoreError::Crypto => "не расшифровывается этим ключом",
        StoreError::Validation(_) => "записи не прошли проверку",
        StoreError::Key(_) => "ключ недоступен",
    }
}

fn keychain() -> Verdict {
    let Some(directory) = data_directory() else {
        return Verdict::Fail("не определён домашний каталог".into());
    };
    info("только чтение: ничего не создаётся и не меняется; ключ и данные не выводятся");
    let keys = typer_macos::secrets::KeychainSecretKeys::for_directory(&directory);
    let length = match keys.key(false) {
        Ok(key) => key.len(),
        Err(typer_platform::SecretKeyError::NotFound) => {
            return Verdict::Skip("ключа в Связке ключей нет (приложение ещё не сохраняло учётные данные)".into());
        }
        Err(error) => return Verdict::Fail(format!("ключ не прочитан: {error}")),
    };
    ok(format!("ключ найден, длина {length} байт"));

    let file = typer_store::paths::credentials_file(&directory);
    if !file.exists() {
        info("credentials.json нет: расшифровывать нечего");
        return Verdict::Pass;
    }
    // Всегда `create: false`: хранилище не должно породить ключ.
    let provider = move |_create: bool| -> Result<[u8; 32], KeyError> { keys.key(false).map_err(Into::into) };
    let mut store = CredentialStore::open(file, provider);
    let mut sessions: Vec<CredentialSession> = store.sessions().into_iter().collect();
    sessions.sort();
    info(format!("сессий с учётными данными: {}", sessions.len()));
    let mut failed = 0;
    for session in &sessions {
        let count = store.count(session);
        match store.records(session) {
            Ok(records) => ok(format!(
                "{} · «{}»: записей {count}, расшифровано {}",
                session.client_id,
                session.title,
                records.len()
            )),
            Err(error) => {
                failed += 1;
                bad(format!(
                    "{} · «{}»: записей {count}, {}",
                    session.client_id,
                    session.title,
                    store_error_kind(&error)
                ));
            }
        }
    }
    if failed == 0 {
        Verdict::Pass
    } else {
        Verdict::Fail(format!("не расшифровано сессий: {failed}"))
    }
}

// ------------------------------------------------------------- вход, запуск

fn auth(backend: &Backend) -> Verdict {
    info("сейчас появится запрос Touch ID или пароля");
    let result = wait_for(
        |done| {
            backend
                .user_auth
                .authenticate("typer-mac-check: подтвердите доступ к учётным данным", done);
        },
        Duration::from_secs(120),
    );
    match result {
        Some(Ok(AuthOutcome::Granted)) => Verdict::Pass,
        Some(Ok(AuthOutcome::Cancelled)) => Verdict::Skip("подтверждение отменено пользователем".into()),
        Some(Err(error)) => Verdict::Fail(format!("ошибка подтверждения: {error}")),
        None => {
            backend.user_auth.cancel();
            Verdict::Fail("ответа нет за 120 с".into())
        }
    }
}

fn launch_verdict(result: Option<Result<(), typer_platform::LaunchError>>) -> Verdict {
    match result {
        Some(Ok(())) => {
            info("запуск передан клиенту: проверьте, что подключение открылось");
            Verdict::Pass
        }
        Some(Err(error)) => Verdict::Fail(format!("запуск не удался: {error}")),
        None => Verdict::Fail("ответа нет за 60 с".into()),
    }
}

fn launch_device(backend: &Backend, name: &str) -> Verdict {
    launch_verdict(wait_for(
        |done| backend.launcher.launch_saved_device(name, done),
        Duration::from_secs(60),
    ))
}

fn launch_file(backend: &Backend, path: &str) -> Verdict {
    let path = std::path::Path::new(path);
    launch_verdict(wait_for(
        |done| backend.launcher.launch_file(path, WINDOWS_APP_CLIENT_ID, done),
        Duration::from_secs(60),
    ))
}

// -------------------------------------------------------------------------- all

type Results = Vec<(&'static str, Verdict)>;

fn step(results: &mut Results, name: &'static str, intro: &str, check: &mut dyn FnMut() -> Verdict) {
    println!("\n══ {name} ══");
    wait_enter(intro);
    let verdict = report(name, check());
    results.push((name, verdict));
}

fn all(backend: &Backend) -> bool {
    let mut results: Results = Vec::new();

    step(
        &mut results,
        "permissions",
        "Шаг 1: разрешения.",
        &mut || permissions(backend, false),
    );
    step(
        &mut results,
        "windows",
        "Шаг 2: окна. Откройте 2–3 RDP-сессии и во время проверки переключайтесь между ними.",
        &mut || windows(backend, 10),
    );
    step(
        &mut results,
        "mode",
        "Шаг 3: режим клавиатуры. Окно Windows App должно быть впереди.",
        &mut || mode(backend),
    );

    println!();
    let title =
        prompt("Заголовок сессии для набора (как в меню «Окно»; пусто — пропустить набор):").unwrap_or_default();
    let title = title.trim().to_owned();
    if title.is_empty() {
        for name in ["raise", "type", "stop-test"] {
            results.push((name, Verdict::Skip("заголовок не указан".into())));
        }
    } else {
        step(
            &mut results,
            "raise",
            "Шаг 4: подъём окна. Переключитесь на другое приложение.",
            &mut || raise(backend, &title),
        );
        let opts = TypeOpts {
            title: Some(title.clone()),
            delay_ms: 0,
            hold_ms: 1,
            shift_enter: false,
            no_switch_mode: false,
            text: None,
        };
        step(
            &mut results,
            "type",
            "Шаг 5: набор контрольной строки. В удалённой Windows откройте Блокнот и щёлкните в нём.",
            &mut || type_check(backend, &opts, true),
        );
        step(
            &mut results,
            "stop-test",
            "Шаг 6: остановка по вводу. Блокнот в удалённой Windows снова в фокусе.",
            &mut || stop_test(backend, Some(&title)),
        );
    }
    step(
        &mut results,
        "hotkeys",
        "Шаг 7: сочетания. Во время проверки нажмите оба.",
        &mut || hotkeys(backend, 15),
    );
    step(
        &mut results,
        "status",
        "Шаг 8: значок в строке меню.",
        &mut || status(backend, 5),
    );
    step(
        &mut results,
        "keychain",
        "Шаг 9: Связка ключей (только чтение).",
        &mut keychain,
    );

    println!("\n══ Итог ══");
    let mut failed = 0;
    for (name, verdict) in &results {
        let (mark, note) = match verdict {
            Verdict::Pass => ("✓ пройдено   ", String::new()),
            Verdict::Fail(why) => {
                failed += 1;
                ("✗ НЕ ПРОЙДЕНО", format!(" — {why}"))
            }
            Verdict::Skip(why) => ("– пропущено  ", format!(" — {why}")),
        };
        println!("{mark} {name:<12}{note}");
    }
    println!("\nПроваленных проверок: {failed}. Скопируйте весь вывод и пришлите автору.");
    failed == 0
}
