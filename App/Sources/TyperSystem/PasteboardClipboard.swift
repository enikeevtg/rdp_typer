// Буфер обмена Mac: текст для набора по сочетанию.

import AppKit
import TyperKit

@MainActor
public final class PasteboardClipboard: ClipboardService {
    public init() {}

    public func readString() -> String? {
        NSPasteboard.general.string(forType: .string)
    }
}
