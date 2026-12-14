import Foundation
import Testing

@testable import TyperKit

@MainActor
struct ChatOrderAndHistoryTests {
    let store = ChatStore(fileURL: nil)

    func id(_ title: String) -> UUID { store.rows.first { $0.chat.title == title }!.id }
    var titles: [String] { store.rows.map(\.chat.title) }

    @Test func orderPinnedThenActiveThenLastSentThenTitle() {
        let all = ["Б", "А", "В", "Г", "Д", "Е"].enumerated().map { session($1, $0 + 1) }
        store.sync(sessions: all, settings: defaults, now: t(0))
        store.append(message(at: t(10)), to: id("В"), limit: 11, now: t(10))
        store.append(message(at: t(20)), to: id("Г"), limit: 11, now: t(20))
        store.append(message(at: t(5)), to: id("Д"), limit: 11, now: t(5))
        // Без отправок — по заголовку: А, Б, Е; с отправками новые выше: Г, В, Д.
        #expect(titles == ["Г", "В", "Д", "А", "Б", "Е"])
        // Закреплённый — вверху, внутри группы тот же порядок.
        store.setPinned(true, chatID: id("Е"))
        store.setPinned(true, chatID: id("В"))
        #expect(titles == ["В", "Е", "Г", "Д", "А", "Б"])
    }

    @Test func inactiveAfterActiveInsideEachGroup() {
        store.sync(sessions: [session("А", 1), session("Б", 2), session("В", 3), session("Г", 4)], settings: defaults, now: t(0))
        for title in ["А", "Б", "В", "Г"] { store.append(message(at: t(1)), to: id(title), limit: 11, now: t(1)) }
        store.append(message(at: t(100)), to: id("А"), limit: 11, now: t(100))  // самая свежая отправка
        store.setPinned(true, chatID: id("А"))
        store.setPinned(true, chatID: id("Б"))
        // А и Б закреплены; А неактивен (окно закрыто) и свежее, но активный Б выше.
        store.sync(sessions: [session("Б", 2), session("В", 3)], settings: defaults, now: t(200))
        #expect(titles == ["Б", "А", "В", "Г"])
    }

    @Test func titlesSortedNaturally() {
        store.sync(sessions: [session("Сервер 10", 1), session("Сервер 2", 2), session("Сервер 1", 3)],
                   settings: defaults, now: t())
        #expect(titles == ["Сервер 1", "Сервер 2", "Сервер 10"])
    }

    @Test func appendKeepsLastLimitAndSetsLastSent() {
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(0))
        let chat = store.rows[0].id
        for i in 1...5 { store.append(message("m\(i)", at: t(Double(i))), to: chat, limit: 3, now: t(Double(i))) }
        let chatNow = store.rows[0].chat
        #expect(chatNow.messages.map(\.text) == ["m3", "m4", "m5"])
        #expect(chatNow.lastSentAt == t(5))
    }

    @Test func trimmingPreservesMultiplePinsInHistoryOrder() {
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(0))
        let chat = id("A")
        let messages = (1...6).map { message("m\($0)", at: t(Double($0))) }
        for (index, message) in messages.enumerated() {
            store.append(message, to: chat, limit: 2, now: message.date)
            if index == 0 || index == 2 {
                store.setMessagePinnedAt(message.date, messageID: message.id, chatID: chat, limit: 2)
            }
        }
        #expect(store.rows[0].chat.messages.map(\.id) == [0, 2, 4, 5].map { messages[$0].id })
        #expect(store.rows[0].chat.messages.filter(\.isPinned).map(\.id) == [messages[0].id, messages[2].id])
        #expect(store.rows[0].chat.lastSentAt == messages[5].date)
    }

    @Test func deleteMessageChatPinAndSettings() {
        store.sync(sessions: [session("A", 1), session("B", 2)], settings: defaults, now: t(0))
        let a = id("A")
        let m1 = message("1"), m2 = message("2")
        store.append(m1, to: a, limit: 11, now: t())
        store.append(m2, to: a, limit: 11, now: t())
        store.deleteMessage(m1.id, in: a)
        #expect(store.rows.first { $0.id == a }!.chat.messages == [m2])
        let s = ChatSettings(newline: .shiftEnter, stripIndent: true, delayMs: 5, holdMs: 5)
        store.updateSettings(s, chatID: a)
        store.setPinned(true, chatID: a)
        #expect(store.rows.first { $0.id == a }!.chat.settings == s)
        #expect(store.rows[0].id == a && store.rows[0].chat.pinned)
        store.deleteChat(a)
        #expect(titles == ["B"])
    }

    @Test func unknownIDsAreIgnored() {
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t())
        let before = store.rows
        let ghost = UUID()
        store.append(message(), to: ghost, limit: 3, now: t())
        store.deleteMessage(UUID(), in: ghost)
        store.deleteMessage(UUID(), in: before[0].id)
        store.deleteChat(ghost)
        store.setPinned(true, chatID: ghost)
        store.updateSettings(ChatSettings(delayMs: 99), chatID: ghost)
        #expect(store.rows == before)
    }

    @Test func deletedChatOfOpenWindowReappearsOnNextSync() {
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(0))
        let old = store.rows[0].id
        store.deleteChat(old)
        #expect(store.rows.isEmpty)
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(1))
        #expect(store.rows.count == 1 && store.rows[0].id != old)
    }
}
