// Значок в строке меню: меню приложения, во время набора — процент и «Стоп».

import AppKit
import TyperKit

@MainActor
public final class MenuBarStatus: NSObject, StatusBarService {
    public var onOpenWindow: (() -> Void)?
    public var onOpenSettings: (() -> Void)?
    public var onStop: (() -> Void)?

    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private let stopItem = NSMenuItem(title: "Стоп", action: #selector(stopClicked), keyEquivalent: "")

    override public init() {
        super.init()
        if let button = item.button {
            let image = NSImage(systemSymbolName: "keyboard", accessibilityDescription: "RDP Typer")
            image?.isTemplate = true
            button.image = image
            button.imagePosition = .imageLeading
        }
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.addItem(menuItem("Открыть RDP Typer", #selector(openClicked)))
        menu.addItem(menuItem("Настройки…", #selector(settingsClicked), key: ","))
        stopItem.target = self
        menu.addItem(stopItem)
        menu.addItem(.separator())
        menu.addItem(NSMenuItem(title: "Выйти", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
        item.menu = menu
        showIdle()
    }

    public func showProgress(typed: Int, total: Int) {
        let percent = total > 0 ? min(typed * 100 / total, 100) : 0
        item.button?.title = " \(percent)%"
        stopItem.isEnabled = true
    }

    public func showIdle() {
        item.button?.title = ""
        stopItem.isEnabled = false
    }

    private func menuItem(_ title: String, _ action: Selector, key: String = "") -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: key)
        item.target = self
        return item
    }

    @objc private func openClicked() { onOpenWindow?() }
    @objc private func settingsClicked() { onOpenSettings?() }
    @objc private func stopClicked() { onStop?() }
}
