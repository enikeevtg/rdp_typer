// Поле ввода чата: NSTextView без рамки и фона. Enter — отправить, ⇧Enter и
// ⌥Enter — новая строка. Автозамены (кавычки, тире, орфография) выключены:
// текст уходит в сессию ровно таким, как набран.

import AppKit
import SwiftUI

struct InputTextView: NSViewRepresentable {
    @Binding var text: String
    var autosizes = true
    var onSubmit: (() -> Void)? = nil

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSScrollView {
        let textView = FieldTextView(frame: .zero)
        textView.delegate = context.coordinator
        textView.string = text
        textView.isRichText = false
        textView.importsGraphics = false
        textView.allowsUndo = true
        textView.font = .systemFont(ofSize: NSFont.systemFontSize)
        textView.textColor = .labelColor
        textView.drawsBackground = false
        textView.focusRingType = .none
        textView.textContainerInset = NSSize(width: 0, height: Self.verticalInset)
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticTextReplacementEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.isAutomaticLinkDetectionEnabled = false
        textView.isAutomaticDataDetectionEnabled = false
        textView.isContinuousSpellCheckingEnabled = false
        textView.isGrammarCheckingEnabled = false
        textView.smartInsertDeleteEnabled = false
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.autoresizingMask = [.width]
        textView.minSize = .zero
        textView.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: .greatestFiniteMagnitude)
        textView.textContainer?.widthTracksTextView = true
        textView.textContainer?.containerSize = NSSize(width: 0, height: CGFloat.greatestFiniteMagnitude)

        let scroll = NSScrollView()
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.focusRingType = .none
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.documentView = textView
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.parent = self
        guard let textView = scroll.documentView as? NSTextView,
              textView.string != text, !textView.hasMarkedText() else { return }
        // Замена через стандартный путь правки — её можно отменить ⌘Z.
        context.coordinator.isUpdating = true
        let all = NSRange(location: 0, length: (textView.string as NSString).length)
        if textView.shouldChangeText(in: all, replacementString: text) {
            textView.replaceCharacters(in: all, with: text)
            textView.didChangeText()
        }
        textView.setSelectedRange(NSRange(location: (text as NSString).length, length: 0))
        context.coordinator.isUpdating = false
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: NSScrollView, context: Context) -> CGSize? {
        guard autosizes, let width = proposal.width, width.isFinite, width > 0 else { return nil }
        return CGSize(width: width, height: Self.preferredHeight(text: text, width: width))
    }

    static func preferredHeight(text: String, width: CGFloat) -> CGFloat {
        let font = NSFont.systemFont(ofSize: NSFont.systemFontSize)
        let layout = NSLayoutManager()
        let lineHeight = ceil(layout.defaultLineHeight(for: font))
        let maxHeight = 8 * lineHeight
        let container = NSTextContainer(size: CGSize(width: width, height: maxHeight))
        let measuredText = text.last?.isNewline == true ? text + " " : text
        let storage = NSTextStorage(string: measuredText, attributes: [.font: font])
        storage.addLayoutManager(layout)
        layout.addTextContainer(container)
        layout.ensureLayout(for: container)
        let height = max(2 * lineHeight, min(maxHeight, ceil(layout.usedRect(for: container).height)))
        return height + 2 * Self.verticalInset
    }

    /// Отступ текста от верха поля — для подсказки поверх пустого поля.
    static let verticalInset: CGFloat = 4

    final class Coordinator: NSObject, NSTextViewDelegate {
        var parent: InputTextView
        var isUpdating = false

        init(_ parent: InputTextView) {
            self.parent = parent
        }

        func textDidChange(_ notification: Notification) {
            guard !isUpdating, let textView = notification.object as? NSTextView else { return }
            parent.text = textView.string
        }

        func textView(_ textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            guard selector == #selector(NSResponder.insertNewline(_:)), let onSubmit = parent.onSubmit else { return false }
            // ⇧Enter — обычный перевод строки.
            if NSApp.currentEvent?.modifierFlags.contains(.shift) == true { return false }
            onSubmit()
            return true
        }
    }
}

/// Берёт фокус, когда появляется в окне (открыт чат).
final class FieldTextView: NSTextView {
    private var focusOnAppear = true

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard focusOnAppear, let window else { return }
        focusOnAppear = false
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            window.makeFirstResponder(self)
        }
    }
}
