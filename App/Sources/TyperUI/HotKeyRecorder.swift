// Запись глобального сочетания и его отображение («⌃⌥⌘V»).

import AppKit
import Carbon.HIToolbox
import SwiftUI
import TyperKit

public enum HotKeyFormatter {
    /// Модификаторы в порядке macOS и имя клавиши.
    public static func string(_ hotKey: HotKey) -> String {
        var result = ""
        if hotKey.modifiers & HotKey.control != 0 { result += "⌃" }
        if hotKey.modifiers & HotKey.option != 0 { result += "⌥" }
        if hotKey.modifiers & HotKey.shift != 0 { result += "⇧" }
        if hotKey.modifiers & HotKey.command != 0 { result += "⌘" }
        return result + keyName(hotKey.keyCode)
    }

    /// Модификаторы NSEvent → константы HotKey (Carbon).
    public static func modifiers(_ flags: NSEvent.ModifierFlags) -> UInt32 {
        var result: UInt32 = 0
        if flags.contains(.command) { result |= HotKey.command }
        if flags.contains(.shift) { result |= HotKey.shift }
        if flags.contains(.option) { result |= HotKey.option }
        if flags.contains(.control) { result |= HotKey.control }
        return result
    }

    public static func keyName(_ keyCode: UInt32) -> String {
        if let name = specialKeys[Int(keyCode)] { return name }
        return translate(keyCode) ?? "#\(keyCode)"
    }

    private static let specialKeys: [Int: String] = [
        kVK_Return: "↩", kVK_ANSI_KeypadEnter: "⌤", kVK_Tab: "⇥", kVK_Space: "Пробел",
        kVK_Delete: "⌫", kVK_ForwardDelete: "⌦", kVK_Escape: "⎋", kVK_ANSI_KeypadClear: "⌧",
        kVK_LeftArrow: "←", kVK_RightArrow: "→", kVK_UpArrow: "↑", kVK_DownArrow: "↓",
        kVK_Home: "↖", kVK_End: "↘", kVK_PageUp: "⇞", kVK_PageDown: "⇟", kVK_Help: "Help",
        kVK_F1: "F1", kVK_F2: "F2", kVK_F3: "F3", kVK_F4: "F4", kVK_F5: "F5",
        kVK_F6: "F6", kVK_F7: "F7", kVK_F8: "F8", kVK_F9: "F9", kVK_F10: "F10",
        kVK_F11: "F11", kVK_F12: "F12", kVK_F13: "F13", kVK_F14: "F14", kVK_F15: "F15",
        kVK_F16: "F16", kVK_F17: "F17", kVK_F18: "F18", kVK_F19: "F19", kVK_F20: "F20",
    ]

    /// Символ клавиши в текущей латинской раскладке: при русской раскладке
    /// сочетание всё равно показывается латиницей, как в меню macOS.
    private static func translate(_ keyCode: UInt32) -> String? {
        guard let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource()?.takeRetainedValue(),
              let property = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
        else { return nil }
        let data = Unmanaged<CFData>.fromOpaque(property).takeUnretainedValue()
        guard let bytes = CFDataGetBytePtr(data) else { return nil }
        let layout = UnsafeRawPointer(bytes).assumingMemoryBound(to: UCKeyboardLayout.self)
        var deadKeys: UInt32 = 0
        var chars = [UniChar](repeating: 0, count: 4)
        var length = 0
        let status = UCKeyTranslate(
            layout, UInt16(keyCode), UInt16(kUCKeyActionDisplay), 0, UInt32(LMGetKbdType()),
            OptionBits(kUCKeyTranslateNoDeadKeysBit), &deadKeys, chars.count, &length, &chars
        )
        guard status == noErr, length > 0 else { return nil }
        let text = String(utf16CodeUnits: chars, count: length).trimmingCharacters(in: .whitespacesAndNewlines)
        return text.isEmpty ? nil : text.uppercased()
    }
}

/// Кнопка записи сочетания: по нажатию ловит следующее сочетание с ⌘, ⌃ или
/// ⌥; Esc — отмена.
struct HotKeyRecorder: View {
    @Binding var hotKey: HotKey
    /// Запись началась/закончилась — на это время глобальные сочетания не
    /// срабатывают.
    var onRecordingChange: (Bool) -> Void = { _ in }

    @State private var recording = false
    @State private var monitor: Any?
    @State private var hint: String?

    var body: some View {
        HStack(spacing: 8) {
            if let hint {
                Text(hint)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Button {
                recording ? stopRecording() : startRecording()
            } label: {
                Text(recording ? "Нажмите сочетание…" : HotKeyFormatter.string(hotKey))
                    .monospacedDigit()
                    .frame(minWidth: 120)
            }
            .help(recording ? "Esc — отмена" : "Нажмите, чтобы записать новое сочетание")
        }
        .onDisappear { stopRecording() }
    }

    private func startRecording() {
        guard monitor == nil else { return }
        recording = true
        hint = "Esc — отмена"
        onRecordingChange(true)
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            MainActor.assumeIsolated { handle(event) }
            return nil
        }
    }

    private func handle(_ event: NSEvent) {
        if Int(event.keyCode) == kVK_Escape {
            stopRecording()
            return
        }
        let modifiers = HotKeyFormatter.modifiers(event.modifierFlags.intersection(.deviceIndependentFlagsMask))
        guard modifiers & (HotKey.command | HotKey.control | HotKey.option) != 0 else {
            hint = "Нужен ⌘, ⌃ или ⌥"
            NSSound.beep()
            return
        }
        hotKey = HotKey(keyCode: UInt32(event.keyCode), modifiers: modifiers)
        stopRecording()
    }

    private func stopRecording() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        hint = nil
        if recording {
            recording = false
            onRecordingChange(false)
        }
    }
}
