import Foundation
import Testing

@testable import TyperKit

@MainActor
struct ChatSyncTests {
    let store = ChatStore(fileURL: nil)

    @Test func newSessionCreatesChat() {
        store.sync(sessions: [session("Сервер 1", 1)], settings: defaults, now: t())
        #expect(store.rows.count == 1)
        let row = store.rows[0]
        #expect(row.chat.title == "Сервер 1")
        #expect(row.chat.clientBundleID == appA)
        #expect(row.chat.lastSeenAt == t())
        #expect(row.isActive && row.canSend && !row.needsVisit)
        #expect(row.chat.settings == defaults.defaultChatSettings)
    }

    @Test func sameWindowKeepsChatAndFollowsTitle() {
        store.sync(sessions: [session("Вкладка 1", 1)], settings: defaults, now: t(0))
        let id = store.rows[0].id
        store.sync(sessions: [session("Вкладка 2", 1)], settings: defaults, now: t(10))
        #expect(store.rows.count == 1)
        #expect(store.rows[0].id == id)
        #expect(store.rows[0].chat.title == "Вкладка 2")
        #expect(store.rows[0].session?.title == "Вкладка 2")
        #expect(store.rows[0].chat.lastSeenAt == t(10))
    }

    @Test func titleChangeDoesNotStealOtherChat() {
        store.sync(sessions: [session("A", 1), session("B", 2)], settings: defaults, now: t(0))
        let idA = store.rows.first { $0.chat.title == "A" }!.id
        let idB = store.rows.first { $0.chat.title == "B" }!.id
        // Окно 1 переименовано в «B»: чат по-прежнему его, а не чат окна 2.
        store.sync(sessions: [session("B", 1), session("C", 2)], settings: defaults, now: t(5))
        let byID = Dictionary(uniqueKeysWithValues: store.rows.map { ($0.id, $0.chat.title) })
        #expect(byID[idA] == "B")
        #expect(byID[idB] == "C")
        #expect(byID.count == 2)
    }

    @Test func reconnectMatchesByClientAndTitle() {
        store.sync(sessions: [session("Сервер", 1)], settings: defaults, now: t(0))
        let id = store.rows[0].id
        store.append(message(at: t(1)), to: id, limit: 11, now: t(1))
        // Окно закрыто: чат неактивен, но с историей остаётся.
        store.sync(sessions: [], settings: defaults, now: t(60))
        #expect(store.rows.count == 1)
        #expect(!store.rows[0].isActive)
        // То же приложение и заголовок, новое окно.
        store.sync(sessions: [session("Сервер", 7)], settings: defaults, now: t(120))
        #expect(store.rows.count == 1)
        #expect(store.rows[0].id == id)
        #expect(store.rows[0].isActive)
        #expect(store.rows[0].chat.messages.count == 1)
        // Теперь чат привязан к окну 7: смена заголовка его не теряет.
        store.sync(sessions: [session("Другой", 7)], settings: defaults, now: t(180))
        #expect(store.rows.count == 1)
        #expect(store.rows[0].id == id)
        #expect(store.rows[0].chat.title == "Другой")
    }

    @Test func differentClientSameTitleIsOtherChat() {
        store.sync(sessions: [session("X", 1, client: appA), session("X", 2, client: appB)], settings: defaults, now: t())
        #expect(store.rows.count == 2)
    }

    @Test func newChatInheritsSettingsOfLatestChatOfSameClient() {
        let custom = ChatSettings(newline: .shiftEnter, stripIndent: true, delayMs: 5, holdMs: 3)
        let other = ChatSettings(newline: .enter, stripIndent: false, delayMs: 20, holdMs: 10)
        store.sync(sessions: [session("Старый", 1), session("Новый", 2), session("Чужой", 3, client: appB)],
                   settings: defaults, now: t(0))
        let id = { (title: String) in self.store.rows.first { $0.chat.title == title }!.id }
        store.updateSettings(custom, chatID: id("Новый"))
        store.updateSettings(other, chatID: id("Чужой"))
        store.sync(
            sessions: [session("Старый", 1), session("Новый", 2), session("Чужой", 3, client: appB)],
            settings: defaults, now: t(10))
        store.sync(
            sessions: [
                session("Старый", 1), session("Новый", 2), session("Чужой", 3, client: appB),
                session("Третий", 4),
            ], settings: defaults, now: t(20))
        let third = store.rows.first { $0.chat.title == "Третий" }!.chat
        // Активные чаты виделись одновременно — при равенстве берётся созданный позже («Новый»), не чужого клиента.
        #expect(third.settings == custom)
    }

    @Test func inheritancePrefersLatestSend() {
        let custom = ChatSettings(newline: .shiftEnter, stripIndent: true, delayMs: 5, holdMs: 3)
        store.sync(sessions: [session("A", 1), session("B", 2)], settings: defaults, now: t(0))
        let a = store.rows.first { $0.chat.title == "A" }!.id
        store.updateSettings(custom, chatID: a)
        store.append(message(at: t(500)), to: a, limit: 11, now: t(500))
        store.sync(sessions: [session("A", 1), session("B", 2), session("C", 3)], settings: defaults, now: t(1000))
        // lastSentAt у A (500) меньше lastSeenAt (500 — now отправки), у B — 0; A новее.
        #expect(store.rows.first { $0.chat.title == "C" }!.chat.settings == custom)
    }

    @Test func firstChatOfClientUsesDefaults() {
        var global = GlobalSettings()
        global.defaultChatSettings = ChatSettings(newline: .shiftEnter, stripIndent: true, delayMs: 2, holdMs: 2)
        store.sync(sessions: [session("A", 1, client: appA)], settings: global, now: t(0))
        store.updateSettings(ChatSettings(newline: .enter, stripIndent: false, delayMs: 9, holdMs: 9),
                             chatID: store.rows[0].id)
        store.sync(sessions: [session("A", 1, client: appA), session("B", 2, client: appB)], settings: global, now: t(5))
        #expect(store.rows.first { $0.chat.title == "B" }!.chat.settings == global.defaultChatSettings)
    }

    @Test func emptyInactiveChatIsDeletedImmediately() {
        store.sync(sessions: [session("A", 1), session("B", 2)], settings: defaults, now: t(0))
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(1))
        #expect(store.rows.map(\.chat.title) == ["A"])
    }

    @Test func oldInactiveChatWithHistoryIsDeletedAfterDays() {
        var global = GlobalSettings()
        global.inactiveChatDays = 30
        store.sync(sessions: [session("A", 1)], settings: global, now: t(0))
        store.append(message(), to: store.rows[0].id, limit: 11, now: t(0))
        store.sync(sessions: [], settings: global, now: t(day(30)))
        #expect(store.rows.count == 1)  // ровно 30 дней — ещё не «больше»
        store.sync(sessions: [], settings: global, now: t(day(30) + 1))
        #expect(store.rows.isEmpty)
    }

    @Test func inactiveClockStartsFromLastSeen() {
        var global = GlobalSettings()
        global.inactiveChatDays = 10
        store.sync(sessions: [session("A", 1)], settings: global, now: t(0))
        store.append(message(), to: store.rows[0].id, limit: 11, now: t(0))
        store.sync(sessions: [session("A", 1)], settings: global, now: t(day(20)))  // активен — часы идут заново
        store.sync(sessions: [], settings: global, now: t(day(25)))
        #expect(store.rows.count == 1)
        store.sync(sessions: [], settings: global, now: t(day(31)))
        #expect(store.rows.isEmpty)
    }

    @Test func duplicateTitlesGiveSeparateChats() {
        store.sync(sessions: [session("Один", 1), session("Один", 2)], settings: defaults, now: t(0))
        #expect(store.rows.count == 2)
        let ids = Set(store.rows.map(\.id))
        // Повторный sync и смена порядка не плодят чатов и не путают привязки.
        store.sync(sessions: [session("Один", 2), session("Один", 1)], settings: defaults, now: t(1))
        #expect(Set(store.rows.map(\.id)) == ids)
        let chat1 = store.row(for: session("Один", 1))!.id
        let chat2 = store.row(for: session("Один", 2))!.id
        #expect(chat1 != chat2)
        // Одно окно закрылось — второй чат пуст и уходит, другой остаётся за своим окном.
        store.sync(sessions: [session("Один", 2)], settings: defaults, now: t(2))
        #expect(store.rows.map(\.id) == [chat2])
    }

    @Test func secondDuplicateWithoutWindowGetsOwnChat() {
        store.sync(sessions: [session("Один", 1)], settings: defaults, now: t(0))
        store.sync(sessions: [session("Один", 1), session("Один", nil)], settings: defaults, now: t(1))
        #expect(store.rows.count == 2)
        #expect(store.rows.filter(\.needsVisit).count == 1)
        // Порядок в списке сессий не меняет, кому достался чат.
        let withWindow = store.row(for: session("Один", 1))!.id
        store.sync(sessions: [session("Один", nil), session("Один", 1)], settings: defaults, now: t(2))
        #expect(store.row(for: session("Один", 1))!.id == withWindow)
        #expect(store.rows.count == 2)
    }

    @Test func sessionWithoutWindowIsActiveAndNeedsVisit() {
        store.sync(sessions: [session("A", nil)], settings: defaults, now: t())
        let row = store.rows[0]
        #expect(row.isActive && row.needsVisit && !row.canSend)
    }

    @Test func sessionWithoutWindowMatchesByTitleAndGetsBoundLater() {
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(0))
        let id = store.rows[0].id
        store.sync(sessions: [], settings: defaults, now: t(1))  // пустой чат удалён
        store.sync(sessions: [session("A", nil)], settings: defaults, now: t(2))
        let id2 = store.rows[0].id
        #expect(id2 != id)
        store.sync(sessions: [session("A", 5)], settings: defaults, now: t(3))
        #expect(store.rows.count == 1 && store.rows[0].id == id2)
        #expect(store.rows[0].canSend)
        // Привязка к окну 5 сработала: заголовок меняется без потери чата.
        store.sync(sessions: [session("B", 5)], settings: defaults, now: t(4))
        #expect(store.rows.count == 1 && store.rows[0].id == id2)
        #expect(store.rows[0].chat.title == "B")
    }

    @Test func unmatchedChatWithHistoryMatchedByTitleWithoutWindow() {
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(0))
        let id = store.rows[0].id
        store.append(message(), to: id, limit: 11, now: t(0))
        store.sync(sessions: [], settings: defaults, now: t(1))
        store.sync(sessions: [session("A", nil)], settings: defaults, now: t(2))
        #expect(store.rows.count == 1 && store.rows[0].id == id)
        #expect(store.rows[0].needsVisit)
    }

    @Test func rowForSession() {
        store.sync(sessions: [session("A", 1), session("B", nil)], settings: defaults, now: t())
        #expect(store.row(for: session("A", 1))?.chat.title == "A")
        #expect(store.row(for: session("B", nil))?.chat.title == "B")
        #expect(store.row(for: session("C", 3)) == nil)
        // Окно, которого чат не знает, не подхватывает чат другого окна.
        #expect(store.row(for: session("A", 9)) == nil)
    }
}
