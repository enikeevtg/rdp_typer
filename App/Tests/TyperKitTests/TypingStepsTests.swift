import Testing

@testable import TyperKit

struct TypingStepsTests {
    @Test func newlineEnter() {
        let steps = TypingSteps.make("a\nb", ChatSettings(newline: .enter))
        #expect(steps == [.text("a"), .returnKey(shift: false), .text("b")])
    }

    @Test func newlineShiftEnter() {
        let steps = TypingSteps.make("a\nb", ChatSettings(newline: .shiftEnter))
        #expect(steps == [.text("a"), .returnKey(shift: true), .text("b")])
    }

    @Test func crlfAndCrBecomeOneNewline() {
        let settings = ChatSettings()
        #expect(TypingSteps.make("a\r\nb", settings) == [.text("a"), .returnKey(shift: false), .text("b")])
        #expect(TypingSteps.make("a\rb", settings) == [.text("a"), .returnKey(shift: false), .text("b")])
        #expect(TypingSteps.make("a\r\n\r\nb", settings).filter { $0 == .returnKey(shift: false) }.count == 2)
        #expect(TypingSteps.prepare("a\r\nb\rc", settings) == "a\nb\nc")
    }

    @Test func tabIsKey() {
        #expect(TypingSteps.make("a\tb", ChatSettings()) == [.text("a"), .tab, .text("b")])
    }

    @Test func stripIndentRemovesLeadingSpacesAndTabs() {
        let settings = ChatSettings(stripIndent: true)
        #expect(TypingSteps.prepare("  a\n\t\tb\n \t c  ", settings) == "a\nb\nc  ")
        #expect(TypingSteps.make("\tx", settings) == [.text("x")])
        #expect(TypingSteps.make("  a\r\n    b", settings) == [.text("a"), .returnKey(shift: false), .text("b")])
    }

    @Test func indentKeptByDefault() {
        let steps = TypingSteps.make("  a", ChatSettings(stripIndent: false))
        #expect(steps == [.text(" "), .text(" "), .text("a")])
        #expect(TypingSteps.make("\ta", ChatSettings()) == [.tab, .text("a")])
    }

    @Test func emptyLinesSurviveStripIndent() {
        let steps = TypingSteps.make("a\n\n  b", ChatSettings(stripIndent: true))
        #expect(steps == [.text("a"), .returnKey(shift: false), .returnKey(shift: false), .text("b")])
    }

    @Test func graphemeClustersStayWhole() {
        let family = "👨‍👩‍👧"
        let flag = "🇷🇺"
        let combined = "е\u{0301}"
        let steps = TypingSteps.make("\(family)\(flag)\(combined)я", ChatSettings())
        #expect(steps == [.text(family), .text(flag), .text(combined), .text("я")])
    }

    @Test func emptyText() {
        #expect(TypingSteps.make("", ChatSettings()).isEmpty)
    }

    @Test func estimatedTime() {
        let fast = ChatSettings(delayMs: 0, holdMs: 1)
        #expect(abs(TypingSteps.estimatedSeconds(characters: 173, settings: fast) - 0.2076) < 0.0001)
        let slow = ChatSettings(delayMs: 5, holdMs: 5)
        #expect(abs(TypingSteps.estimatedSeconds(characters: 1000, settings: slow) - 10.2) < 0.0001)
        #expect(TypingSteps.estimatedSeconds(characters: 0, settings: slow) == 0)
    }
}
