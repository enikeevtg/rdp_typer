import AppKit
import Carbon.HIToolbox
import Observation
import TyperCore

let sampleText = """
Hello, World! @#$%^&*()_+{}|:"<>?~`[]\\;',./
Привет, мир! Ёжик, ёлка, № 5; "кавычки" и точка.
Тире — «ёлочки» … © 2026, неразрывный\u{00A0}пробел.
\tотступ табом
    отступ пробелами
"""

@MainActor
@Observable
final class AppModel {
    var text = sampleText
    var method: TypingMethod = .unicode
    var startLayout: RemoteLayout = .en
    var layoutSwitch: LayoutSwitch = .altShift
    var newline: Newline = .enter
    var stripIndent = false
    var useAltCodes = true
    /// Слать ё/`` ` `` кодом § (ISO) вместо `` ` ``.
    var graveISO = false
    /// Перед набором включать в Windows App режим под способ набора, после —
    /// возвращать исходный, прочитанный из меню клиента.
    var autoMode = true
    var sourceState: SourceState = .privateState
    var delayMs = 0
    var holdMs = 1
    var switchPauseMs = 60
    /// Пауза после активации окна-цели перед набором.
    var activatePauseMs = 400

    /// Окно, которое было активно до нашего: цель кнопки «Набрать».
    private(set) var target: NSRunningApplication?
    private(set) var typing = false
    private(set) var typed = 0
    private(set) var total = 0
    private(set) var log: [String] = []
    private(set) var hotKeyStatus: [String] = []
    private(set) var permissions = Permissions.current()

    private var stopFlag: StopFlag?
    private let watcher = StopWatcher()
    private let statusBar = StatusBar()

    var settings: PlanSettings {
        var s = PlanSettings()
        s.method = method
        s.startLayout = startLayout
        s.newline = newline
        s.stripIndent = stripIndent
        s.useAltCodes = useAltCodes
        s.graveCode = graveISO ? KeyCode.isoSection : KeyCode.grave
        return s
    }

    var preview: Plan { makePlan(text, settings) }

    init() {
        statusBar.onStop = { [weak self] in self?.stopFlag?.set("«Стоп» в строке меню") }
        statusBar.onShow = {
            NSApp.activate()
            NSApp.windows.first { $0.canBecomeMain }?.makeKeyAndOrderFront(nil)
        }
        trackTarget()
        trackWindows()
        registerHotKeys()
        Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.permissions = Permissions.current() }
        }
    }

    func requestPermissions() {
        Permissions.request()
        permissions = Permissions.current()
    }

    // MARK: Окно-цель

    private func trackTarget() {
        let me = ProcessInfo.processInfo.processIdentifier
        if let front = NSWorkspace.shared.frontmostApplication, front.processIdentifier != me {
            target = front
        }
        NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main
        ) { [weak self] note in
            let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication
            MainActor.assumeIsolated {
                if let app, app.processIdentifier != me { self?.target = app }
            }
        }
    }

    /// Отдаёт фокус цели и через паузу выполняет `then`.
    private func activateTarget(then: @escaping () -> Void) {
        guard let target else {
            append("Нет окна-цели: переключитесь в нужное приложение и вернитесь сюда.")
            return
        }
        NSApp.yieldActivation(to: target)
        target.activate()
        let pause = activatePauseMs
        Task {
            try? await Task.sleep(for: .milliseconds(pause))
            then()
        }
    }

    // MARK: Набор

    func typeFieldIntoTarget() {
        activateTarget { [self] in start(text, label: "кнопка, поле", waitModifiers: false) }
    }

    /// Пункты меню «Окно» цели: окна всех рабочих столов.
    private(set) var windowItems: [WindowMenu.Item] = []

    func readWindowMenu() {
        guard let target else { return }
        let (top, items) = WindowMenu.read(pid: target.processIdentifier)
        windowItems = items
        let name = target.localizedName ?? "?"
        guard !items.isEmpty else {
            append("Меню «Окно» у «\(name)» не найдено. Меню: \(top.joined(separator: ", "))")
            return
        }
        let lines = items.map { item in
            let title = item.title.isEmpty ? "— разделитель —" : "«\(item.title)»"
            return "\(item.id). \(title)\(item.marked ? " ✓" : "")\(item.enabled ? "" : " (недоступен)")"
        }
        append("Меню «Окно» у «\(name)»:\n" + lines.joined(separator: "\n"))
    }

    func rescueWindowsApp() {
        let apps = NSRunningApplication.runningApplications(withBundleIdentifier: "com.microsoft.rdc.macos")
        guard let app = apps.first else {
            append("Windows App не запущена")
            return
        }
        append("Закрытие меню Windows App:\n" + MenuRescue.cancel(pid: app.processIdentifier).joined(separator: "\n"))
    }

    /// Окна клиента, запомненные, пока пользователь в них работал.
    private let tracker = WindowTracker()
    private(set) var knownWindows: [WindowTracker.Known] = []

    /// Раз в секунду: если впереди окно-цель, запомнить его окна.
    private func trackWindows() {
        Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, let target = self.target,
                      NSWorkspace.shared.frontmostApplication?.processIdentifier == target.processIdentifier
                else { return }
                if self.tracker.remember(pid: target.processIdentifier) {
                    self.knownWindows = self.tracker.known
                }
            }
        }
    }

    /// Поднимает запомненное окно и активирует приложение — macOS
    /// переключается на рабочий стол окна. `then` — после паузы активации.
    func raise(_ window: WindowTracker.Known, then: (() -> Void)? = nil) {
        guard let target = NSRunningApplication(processIdentifier: window.pid) else {
            append("Приложение окна «\(window.title)» закрыто")
            return
        }
        let result = WindowTracker.raise(window)
        guard result == .success else {
            append("Окно «\(window.title)» не поднялось: код \(result.rawValue)")
            return
        }
        NSApp.yieldActivation(to: target)
        target.activate()
        let pause = activatePauseMs
        let pid = target.processIdentifier
        Task {
            try? await Task.sleep(for: .milliseconds(pause))
            let focused = WindowTracker.isFocused(window, pid: pid)
            append("Поднято «\(window.title)»: в фокусе \(focused ? "оно" : "другое окно")")
            if focused { then?() }
        }
    }

    func typeField(into window: WindowTracker.Known) {
        raise(window) { [self] in start(text, label: "окно «\(window.title)»", waitModifiers: false) }
    }

    /// Окна цели через Accessibility: как отличить окна сессий от прочих.
    func listWindows() {
        guard let target else { return }
        let name = target.localizedName ?? "?"
        let windows = WindowLister.windows(pid: target.processIdentifier)
        let lines = windows.map(\.description)
        let bundle = target.bundleIdentifier ?? "?"
        let error = WindowLister.windowsError(pid: target.processIdentifier)
        // Процессы того же производителя: окна сессий могут жить во
        // вспомогательном процессе.
        let prefix = bundle.split(separator: ".").prefix(3).joined(separator: ".")
        let related = NSWorkspace.shared.runningApplications.filter {
            $0.processIdentifier == target.processIdentifier
                || ($0.bundleIdentifier ?? "").hasPrefix(prefix)
        }
        let processes = related.map {
            "\($0.localizedName ?? "?") [\($0.bundleIdentifier ?? "?")] pid \($0.processIdentifier)"
        }
        let server = WindowLister.serverWindows(pids: Set(related.map(\.processIdentifier)))
        let capture = CGPreflightScreenCaptureAccess() ? "есть" : "нет"
        var report: [String] = []
        report.append("Окна «\(name)» [\(bundle)]: Accessibility \(windows.count), код \(error.rawValue)")
        report += lines
        report.append("Процессы:")
        report += processes
        report.append("WindowServer (\(server.count), «Запись экрана»: \(capture)):")
        report += server
        append(report.joined(separator: "\n"))
    }

    /// Проверка: читается ли режим клавиатуры из меню окна-цели.
    func readKeyboardMode() {
        guard let target else { return }
        let started = Date()
        let items = KeyboardModeReader.items(pid: target.processIdentifier)
        let ms = Int(Date().timeIntervalSince(started) * 1000)
        let name = target.localizedName ?? "?"
        guard !items.isEmpty else {
            append("Режим «\(name)»: пунктов Unicode/Scancode в меню не найдено (\(ms) мс)")
            return
        }
        let list = items.map { "\($0.title)\($0.marked ? " ✓" : "")" }.joined(separator: ", ")
        let mode = KeyboardModeReader.mode(items)?.title ?? "не определён"
        append("Режим «\(name)»: \(mode). Пункты: \(list) (\(ms) мс)")
    }

    func stop() { stopFlag?.set("кнопка «Стоп»") }

    private func start(_ text: String, label: String, waitModifiers: Bool) {
        guard !typing else { return }
        let settings = settings
        let plan = makePlan(text, settings)
        guard !plan.steps.isEmpty else {
            append("\(label): набирать нечего")
            return
        }
        let timing = Timing(delayMs: delayMs, holdMs: holdMs, switchPauseMs: switchPauseMs)
        let combo = layoutSwitch
        Poster.state = sourceState
        // Исходный режим — из меню клиента. Нет пунктов режима (не Windows
        // App) — не переключаем.
        let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier
        let original: TypingMethod? = autoMode
            ? pid.flatMap { KeyboardModeReader.mode(KeyboardModeReader.items(pid: $0)) }
            : nil
        let switchMode = original.map { $0 != settings.method } ?? false
        let auto = autoMode
        let flag = StopFlag()
        let app = NSWorkspace.shared.frontmostApplication?.localizedName ?? "?"
        stopFlag = flag
        typing = true
        typed = 0
        total = plan.charCount
        statusBar.show(progress: 0)

        DispatchQueue.global(qos: .userInitiated).async {
            if waitModifiers { Typist.waitModifiersReleased() }
            if switchMode {
                // Без паузы: ⌃⌘U и символы идут в одну очередь событий
                // клиента и обрабатываются по порядку.
                Typist.modeShortcut(settings.method)
            }
            DispatchQueue.main.sync {
                self.watcher.start { reason in flag.set(reason) }
            }
            var lastShown = -1
            let result = Typist.run(plan, settings: settings, combo: combo, timing: timing, stop: flag) { done in
                let percent = done * 100 / max(plan.charCount, 1)
                guard percent != lastShown else { return }
                lastShown = percent
                DispatchQueue.main.async {
                    self.typed = done
                    self.statusBar.show(progress: percent)
                }
            }
            if switchMode, let original {
                Typist.modeShortcut(original)
            }
            DispatchQueue.main.async {
                self.watcher.stop()
                self.typing = false
                self.typed = result.typedChars
                self.statusBar.idle()
                self.report(
                    label: label, app: app, plan: plan, settings: settings,
                    original: original, autoMode: auto, result: result
                )
            }
        }
    }

    private func report(
        label: String, app: String, plan: Plan, settings: PlanSettings,
        original: TypingMethod?, autoMode: Bool, result: RunResult
    ) {
        var line = "\(label) → \(app), \(settings.method.title): "
            + "\(result.typedChars)/\(result.totalChars) симв. за \(String(format: "%.1f", result.seconds)) с"
        if settings.method == .scancode {
            line += ", источник \(sourceState.title), переключений \(plan.layoutSwitches)"
            if result.switchedBack { line += ", раскладка возвращена" }
        }
        if autoMode {
            if let original {
                line += original == settings.method
                    ? ", режим уже \(original.title)"
                    : ", режим \(original.title) → \(settings.method.title) → \(original.title)"
            } else {
                line += ", режим не прочитан — не переключали"
            }
        }
        if let reason = result.stopReason { line += ". Остановлен: \(reason)" }
        append(line)
    }

    private func append(_ line: String) {
        let time = Date().formatted(date: .omitted, time: .standard)
        log.insert("\(time)  \(line)", at: 0)
    }

    // MARK: Сочетания

    private func registerHotKeys() {
        let mods = cmdKey | controlKey | optionKey
        let keys: [(UInt32, Int, String, () -> Void)] = [
            (1, kVK_ANSI_V, "⌃⌥⌘V — буфер обмена", { [weak self] in self?.typeClipboard() }),
            (2, kVK_ANSI_T, "⌃⌥⌘T — поле прототипа", { [weak self] in
                guard let self else { return }
                start(text, label: "⌃⌥⌘T, поле", waitModifiers: true)
            }),
        ]
        for (id, code, title, handler) in keys {
            let status = HotKeys.shared.register(id: id, keyCode: code, modifiers: mods, handler: handler)
            hotKeyStatus.append(status == noErr ? "\(title): зарегистрировано" : "\(title): ошибка \(status)")
        }
    }

    private func typeClipboard() {
        guard let clip = NSPasteboard.general.string(forType: .string), !clip.isEmpty else {
            append("⌃⌥⌘V: в буфере обмена нет текста")
            return
        }
        start(clip, label: "⌃⌥⌘V, буфер", waitModifiers: true)
    }
}

/// Иконка в строке меню: прогресс набора и «Стоп».
final class StatusBar: NSObject {
    var onStop: (() -> Void)?
    var onShow: (() -> Void)?

    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private let stopItem = NSMenuItem(title: "Стоп", action: #selector(stopClicked), keyEquivalent: "")

    override init() {
        super.init()
        let menu = NSMenu()
        stopItem.target = self
        stopItem.isEnabled = false
        menu.autoenablesItems = false
        menu.addItem(stopItem)
        let show = NSMenuItem(title: "Показать окно", action: #selector(showClicked), keyEquivalent: "")
        show.target = self
        menu.addItem(show)
        menu.addItem(.separator())
        menu.addItem(NSMenuItem(title: "Выйти", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
        item.menu = menu
        idle()
    }

    func show(progress: Int) {
        item.button?.title = "⌨︎ \(progress)%"
        stopItem.isEnabled = true
    }

    func idle() {
        item.button?.title = "⌨︎"
        stopItem.isEnabled = false
    }

    @objc private func stopClicked() { onStop?() }
    @objc private func showClicked() { onShow?() }
}
