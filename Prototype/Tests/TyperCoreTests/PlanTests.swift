import Testing
@testable import TyperCore

private func scancode(_ start: RemoteLayout = .en) -> PlanSettings {
    var s = PlanSettings()
    s.method = .scancode
    s.startLayout = start
    return s
}

@Test func латиницаБезПереключений() {
    let plan = makePlan("Hi!", scancode())
    #expect(plan.steps == [
        .key(Key(code: 4, shift: true)),
        .key(Key(code: 34)),
        .key(Key(code: 18, shift: true)),
    ])
    #expect(plan.layoutSwitches == 0)
}

@Test func кириллицаПереключаетРаскладку() {
    let plan = makePlan("aя", scancode())
    #expect(plan.steps == [
        .key(Key(code: 0)),
        .switchLayout(to: .ru),
        .key(Key(code: 6)),
    ])
}

@Test func общиеСимволыНеПереключают() {
    // Цифры и пробел есть в обеих раскладках: остаёмся в русской.
    let plan = makePlan("я 1", scancode(.ru))
    #expect(plan.layoutSwitches == 0)
}

@Test func номерИТочкаВРусской() {
    let plan = makePlan("№.", scancode(.ru))
    #expect(plan.steps == [
        .key(Key(code: 20, shift: true)),
        .key(Key(code: 44)),
    ])
}

@Test func тиреAltКодомИлиЗаменой() {
    var s = scancode()
    #expect(makePlan("—", s).steps == [.altCode("0151")])
    s.useAltCodes = false
    let plan = makePlan("—", s)
    #expect(plan.steps == [.key(Key(code: 27))])
    #expect(plan.unusual.first?.1 == .replaced("-"))
}

@Test func emojiПропускается() {
    let plan = makePlan("😀", scancode())
    #expect(plan.steps.isEmpty)
    #expect(plan.unusual.first?.1 == .skipped)
}

@Test func ёНаВыбраннойКлавише() {
    var s = scancode(.ru)
    s.graveCode = KeyCode.isoSection
    #expect(makePlan("ё", s).steps == [.key(Key(code: KeyCode.isoSection))])
}

@Test func переводыСтрокИОтступы() {
    var s = PlanSettings()
    s.newline = .shiftEnter
    s.stripIndent = true
    let plan = makePlan("a\r\n    b", s)
    #expect(plan.steps == [
        .unicode("a"),
        .key(Key(code: KeyCode.returnKey, shift: true)),
        .unicode("b"),
    ])
}

@Test func unicodeЦеликомГрафемой() {
    let plan = makePlan("👍🏽", PlanSettings())
    #expect(plan.steps == [.unicode("👍🏽")])
}
