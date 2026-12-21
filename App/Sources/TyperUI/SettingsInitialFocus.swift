import AppKit
import SwiftUI

/// При открытии настроек AppKit автоматически выбирает первое текстовое поле.
/// Снимаем этот фокус один раз, когда окно уже стало активным.
struct SettingsInitialFocus: NSViewRepresentable {
    func makeNSView(context: Context) -> NSView { FocusView() }

    func updateNSView(_ view: NSView, context: Context) {}

    private final class FocusView: NSView {
        private var didSchedule = false

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            NotificationCenter.default.removeObserver(self, name: NSWindow.didBecomeKeyNotification, object: nil)
            guard !didSchedule, let window else { return }
            if window.isKeyWindow {
                clearInitialFocus(in: window)
            } else {
                NotificationCenter.default.addObserver(
                    self, selector: #selector(windowDidBecomeKey(_:)), name: NSWindow.didBecomeKeyNotification, object: window
                )
            }
        }

        @objc private func windowDidBecomeKey(_ notification: Notification) {
            guard let window, notification.object as? NSWindow === window else { return }
            clearInitialFocus(in: window)
        }

        private func clearInitialFocus(in window: NSWindow) {
            guard !didSchedule else { return }
            didSchedule = true
            NotificationCenter.default.removeObserver(self, name: NSWindow.didBecomeKeyNotification, object: window)
            DispatchQueue.main.async { [weak self, weak window] in
                guard let self, let window, self.window === window, window.isKeyWindow,
                      let editor = window.firstResponder as? NSTextView, editor.isFieldEditor else { return }
                window.makeFirstResponder(nil)
            }
        }
    }
}
