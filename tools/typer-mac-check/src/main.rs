//! Пошаговая проверка бэкенда macOS (`typer-macos`) на живом Windows App.
//! Запускает автор на своём Mac, результат присылает копией вывода.

#[cfg(target_os = "macos")]
mod args;
#[cfg(target_os = "macos")]
mod checks;
#[cfg(target_os = "macos")]
mod io;

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("typer-mac-check: только macOS");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
fn main() {
    use dispatch2::DispatchQueue;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};

    let raw: Vec<String> = std::env::args().skip(1).collect();
    let command = match args::parse(&raw) {
        Ok(args::Parsed::Help) => {
            print!("{}", args::USAGE);
            return;
        }
        Ok(args::Parsed::Run(command)) => command,
        Err(message) => {
            eprintln!("✗ {message}\n\n{}", args::USAGE);
            std::process::exit(2);
        }
    };

    let mtm = MainThreadMarker::new().expect("main выполняется на главном потоке");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    std::thread::spawn(move || {
        // Бэкенд создаётся на главной очереди, когда цикл уже крутится:
        // MacWindows и MacStatus рассчитывают на запущенное приложение.
        let (tx, rx) = std::sync::mpsc::channel();
        DispatchQueue::main().exec_async(move || {
            let _ = tx.send(typer_macos::backend());
        });
        let code = if let Ok(backend) = rx.recv() {
            i32::from(!checks::run(&backend, &command))
        } else {
            eprintln!("✗ не удалось создать бэкенд");
            1
        };
        io::flush();
        // Бэкенд держит потоки и наблюдатели; выходим сразу с главной очереди.
        DispatchQueue::main().exec_async(move || std::process::exit(code));
    });

    app.run();
}
