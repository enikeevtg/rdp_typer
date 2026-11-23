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
    /// возвращать `defaultMode`.
    var autoMode = true
    var defaultMode: TypingMethod = .unicode
    var sourceState: SourceState = .privateState
    /// Обходы потери первого символа (Scancode) и журнал первых событий.
    var warmShift = false
    var firstPauseMs = 0
    var firstHoldMs = 0
    var traceEvents = true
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

    func stop() { stopFlag?.set("кнопка «Стоп»") }

    private func start(_ text: String, label: String, waitModifiers: Bool) {
        guard !typing else { return }
        let settings = settings
        let plan = makePlan(text, settings)
        guard !plan.steps.isEmpty else {
            append("\(label): набирать нечего")
            return
        }
        var timing = Timing(delayMs: delayMs, holdMs: holdMs, switchPauseMs: switchPauseMs)
        if settings.method == .scancode {
            timing.warmShift = warmShift
            timing.firstPauseMs = firstPauseMs
            timing.firstHoldMs = firstHoldMs
        }
        let tracing = traceEvents
        let combo = layoutSwitch
        Poster.state = sourceState
        let mode = autoMode ? defaultMode : nil
        let flag = StopFlag()
        let app = NSWorkspace.shared.frontmostApplication?.localizedName ?? "?"
        stopFlag = flag
        typing = true
        typed = 0
        total = plan.charCount
        statusBar.show(progress: 0)

        DispatchQueue.global(qos: .userInitiated).async {
            if waitModifiers { Typist.waitModifiersReleased() }
            if mode != nil {
                // Без паузы: ⌃⌘U и символы идут в одну очередь событий
                // клиента и обрабатываются по порядку.
                Typist.modeShortcut(settings.method)
            }
            DispatchQueue.main.sync {
                self.watcher.start { reason in flag.set(reason) }
            }
            var lastShown = -1
            if tracing { Poster.startTrace() }
            let result = Typist.run(plan, settings: settings, combo: combo, timing: timing, stop: flag) { done in
                let percent = done * 100 / max(plan.charCount, 1)
                guard percent != lastShown else { return }
                lastShown = percent
                DispatchQueue.main.async {
                    self.typed = done
                    self.statusBar.show(progress: percent)
                }
            }
            if let mode, mode != settings.method {
                Typist.modeShortcut(mode)
            }
            DispatchQueue.main.async {
                self.watcher.stop()
                self.typing = false
                self.typed = result.typedChars
                self.statusBar.idle()
                let trace = Poster.finishTrace()
                if !trace.isEmpty { self.append("Первые события:\n" + trace.joined(separator: "\n")) }
                self.report(
                    timing: timing,
                    label: label, app: app, plan: plan, settings: settings,
                    mode: mode, result: result
                )
            }
        }
    }

    private func report(
        timing: Timing, label: String, app: String, plan: Plan, settings: PlanSettings,
        mode: TypingMethod?, result: RunResult
    ) {
        var line = "\(label) → \(app), \(settings.method.title): "
            + "\(result.typedChars)/\(result.totalChars) симв. за \(String(format: "%.1f", result.seconds)) с"
        if settings.method == .scancode {
            line += ", источник \(sourceState.title), переключений \(plan.layoutSwitches)"
            if result.switchedBack { line += ", раскладка возвращена" }
        }
        if let mode {
            line += ", режим \(settings.method.title)"
            if mode != settings.method { line += " → \(mode.title)" }
        }
        if settings.method == .scancode, timing.warmShift || timing.firstPauseMs > 0 || timing.firstHoldMs > 0 {
            var tricks: [String] = []
            if timing.warmShift { tricks.append("пустой Shift") }
            if timing.firstPauseMs > 0 { tricks.append("пауза \(timing.firstPauseMs) мс") }
            if timing.firstHoldMs > 0 { tricks.append("удержание первой \(timing.firstHoldMs) мс") }
            line += ", обход: " + tricks.joined(separator: ", ")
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
