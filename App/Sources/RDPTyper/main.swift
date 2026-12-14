// Точка входа. Приложение открывается и из Dock, и из значка в строке меню:
// окна — свои NSWindow с SwiftUI внутри, чтобы открывать их в любой момент;
// службы создаются после запуска NSApplication (значок строки меню иначе не
// появится).

import AppKit
import Carbon.HIToolbox
import CoreServices
import SwiftUI
import TyperKit
import TyperSystem
import TyperUI

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private var model: AppModel?
    private var mainWindow: NSWindow?
    private var settingsWindow: NSWindow?
    private var credentialWindow: NSWindow?
    private var escapeMonitor: Any?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let launchEvent = NSAppleEventManager.shared().currentAppleEvent
        let launchedAtLogin = launchEvent?.eventID == kAEOpenApplication
            && launchEvent?.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem
        NSApp.mainMenu = makeMainMenu()
        // RDP_TYPER_DATA_DIR — своя папка данных, чтобы проверять сборку, не
        // трогая настоящие чаты.
        let directory = ProcessInfo.processInfo.environment["RDP_TYPER_DATA_DIR"]
            .map { URL(fileURLWithPath: $0, isDirectory: true) }
            ?? StoragePaths.defaultDirectory()
        let keychain = CredentialKeychain(directory: directory)
        let credentials = CredentialAccess(
            store: CredentialStore(
                fileURL: directory.appendingPathComponent(StoragePaths.credentialsFileName), keyProvider: keychain.key
            ),
            authenticator: MacCredentialAuthentication()
        )
        let model = AppModel(
            chats: ChatStore(fileURL: StoragePaths.chatsFile(in: directory)),
            settings: SettingsStore(fileURL: StoragePaths.settingsFile(in: directory)),
            windows: AXWindowService(),
            typing: UnicodeTypist(),
            hotKeys: CarbonHotKeyService(),
            permissions: SystemPermissions(),
            statusBar: MenuBarStatus(),
            loginItem: LoginItem(),
            clipboard: PasteboardClipboard(),
            credentials: credentials
        )
        model.onOpenMainWindow = { [weak self] in self?.showMainWindow() }
        model.onOpenSettings = { [weak self] in self?.showSettings() }
        model.onOpenCredentialSettings = { [weak self] editor in self?.showCredentialSettings(editor) }
        model.onCloseCredentialSettings = { [weak self] in self?.credentialWindow?.close() }
        model.onLockCredentialAccess = { [weak self] in self?.credentialWindow?.undoManager?.removeAllActions() }
        self.model = model
        // У блокировки экрана и смены активного пользователя разные уведомления.
        DistributedNotificationCenter.default().addObserver(
            self, selector: #selector(lockCredentials), name: Notification.Name("com.apple.screenIsLocked"), object: nil
        )
        NSWorkspace.shared.notificationCenter.addObserver(
            self, selector: #selector(lockCredentials), name: NSWorkspace.sessionDidResignActiveNotification, object: nil
        )
        escapeMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            let handled = MainActor.assumeIsolated {
                self?.handleEscape(event) ?? false
            }
            return handled ? nil : event
        }
        model.start()
        // При входе в систему показываем окно, только если нужно выдать разрешения.
        if !launchedAtLogin || !model.permissions.allGranted { showMainWindow() }
    }

    /// Клик по значку в Dock, повторный запуск из Finder или Spotlight.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        showMainWindow()
        return true
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    func applicationWillTerminate(_ notification: Notification) {
        if let escapeMonitor { NSEvent.removeMonitor(escapeMonitor) }
    }

    private func handleEscape(_ event: NSEvent) -> Bool {
        let modifiers: NSEvent.ModifierFlags = [.shift, .control, .option, .command]
        guard event.keyCode == UInt16(kVK_Escape), event.modifierFlags.intersection(modifiers).isEmpty,
              model?.credentials?.isAuthenticating != true,
              let window = event.window ?? NSApp.keyWindow, window.isKeyWindow, window.attachedSheet == nil,
              window === mainWindow || window === credentialWindow || window === settingsWindow
        else { return false }
        if window === settingsWindow, model?.isRecordingHotKey == true { return false }
        if !event.isARepeat {
            if window === mainWindow {
                model?.clearChatSelection()
            } else {
                window.performClose(nil)
            }
        }
        return true
    }

    private func showMainWindow() {
        guard let model else { return }
        let window = mainWindow ?? makeWindow(
            title: "RDP Typer", size: NSSize(width: 820, height: 560), autosave: "main",
            content: MainWindowView(model: model)
        )
        mainWindow = window
        window.delegate = self
        present(window)
    }

    @objc func showSettings() {
        guard let model else { return }
        let window = settingsWindow ?? makeWindow(
            title: "Настройки RDP Typer", size: NSSize(width: 620, height: 640), autosave: "settings",
            content: GlobalSettingsView(model: model)
        )
        settingsWindow = window
        window.delegate = self
        present(window)
    }

    private func showCredentialSettings(_ editor: CredentialEditor) {
        guard let model else { return }
        let window = credentialWindow ?? makeWindow(
            title: "Учётные данные — \(editor.session.title)", size: NSSize(width: 720, height: 480),
            autosave: "credentials",
            content: CredentialSettingsView(model: model, editor: editor)
        )
        credentialWindow = window
        window.delegate = self
        present(window)
    }

    @objc private func lockCredentials(_ notification: Notification) {
        model?.lockCredentials()
    }

    func windowWillClose(_ notification: Notification) {
        guard let window = notification.object as? NSWindow else { return }
        if window === mainWindow {
            model?.lockCredentials(after: .applicationOpen)
            credentialWindow?.close()
        } else if window === credentialWindow {
            credentialWindow = nil
            model?.closeCredentialSettings()
        } else if window === settingsWindow {
            settingsWindow = nil
        }
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if sender === settingsWindow { sender.makeFirstResponder(nil) }
        return true
    }

    private func present(_ window: NSWindow) {
        NSApp.activate()
        window.makeKeyAndOrderFront(nil)
    }

    @objc private func showAbout() {
        NSApp.orderFrontStandardAboutPanel(options: [
            .credits: NSAttributedString(string: "Набор текста в RDP без общего буфера обмена")
        ])
    }

    private func makeWindow(title: String, size: NSSize, autosave: String, content: some View) -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered, defer: false
        )
        window.title = title
        let controller = NSHostingController(rootView: content)
        // Только наименьший размер: окно свободно меняет размер мышью.
        controller.sizingOptions = [.minSize]
        window.contentViewController = controller
        window.isReleasedWhenClosed = false
        window.setContentSize(size)
        window.center()
        window.setFrameAutosaveName(autosave)
        return window
    }

    /// Меню приложения вверху экрана. Без меню «Правка» не работают
    /// ⌘C/⌘V/⌘A в полях ввода, без ⌘W/⌘Q — закрытие и выход.
    private func makeMainMenu() -> NSMenu {
        let main = NSMenu()

        let app = NSMenu()
        let about = NSMenuItem(title: "О RDP Typer", action: #selector(showAbout), keyEquivalent: "")
        about.target = self
        app.addItem(about)
        app.addItem(.separator())
        let settings = NSMenuItem(title: "Настройки…", action: #selector(showSettings), keyEquivalent: ",")
        settings.target = self
        app.addItem(settings)
        app.addItem(.separator())
        app.addItem(NSMenuItem(title: "Выйти", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
        main.addItem(submenu(app, title: "RDP Typer"))

        let edit = NSMenu(title: "Правка")
        edit.addItem(NSMenuItem(title: "Отменить", action: Selector(("undo:")), keyEquivalent: "z"))
        let redo = NSMenuItem(title: "Повторить", action: Selector(("redo:")), keyEquivalent: "z")
        redo.keyEquivalentModifierMask = [.command, .shift]
        edit.addItem(redo)
        edit.addItem(.separator())
        edit.addItem(NSMenuItem(title: "Вырезать", action: #selector(NSText.cut(_:)), keyEquivalent: "x"))
        edit.addItem(NSMenuItem(title: "Скопировать", action: #selector(NSText.copy(_:)), keyEquivalent: "c"))
        edit.addItem(NSMenuItem(title: "Вставить", action: #selector(NSText.paste(_:)), keyEquivalent: "v"))
        edit.addItem(NSMenuItem(title: "Выбрать все", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a"))
        main.addItem(submenu(edit, title: "Правка"))

        let window = NSMenu(title: "Окно")
        window.addItem(NSMenuItem(title: "Закрыть", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w"))
        window.addItem(NSMenuItem(title: "Свернуть", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m"))
        main.addItem(submenu(window, title: "Окно"))
        return main
    }

    private func submenu(_ menu: NSMenu, title: String) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: nil, keyEquivalent: "")
        item.submenu = menu
        return item
    }
}

// Код верхнего уровня выполняется на главном потоке, но компилятор этого не
// знает.
MainActor.assumeIsolated {
    let app = NSApplication.shared
    let delegate = AppDelegate()
    app.delegate = delegate
    app.setActivationPolicy(.regular)
    app.run()
}
