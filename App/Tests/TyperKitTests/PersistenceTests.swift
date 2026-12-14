import Foundation
import Testing

@testable import TyperKit

@MainActor
struct PersistenceTests {
    @Test func chatsSurviveReload() throws {
        let url = tempFile()
        let first = ChatStore(fileURL: url)
        first.sync(sessions: [session("A", 1), session("B", 2)], settings: defaults, now: t(0))
        let a = first.rows.first { $0.chat.title == "A" }!.id
        let secret = message(nil, at: t(3))
        let pinned = message("привет 👨‍👩‍👧", at: t(2))
        first.append(pinned, to: a, limit: 1, now: t(2))
        first.setMessagePinnedAt(t(3), messageID: pinned.id, chatID: a, limit: 1)
        first.append(secret, to: a, limit: 1, now: t(3))
        first.recordResend(.finished, messageID: pinned.id, chatID: a, now: t(4))
        first.setPinned(true, chatID: a)
        first.updateSettings(ChatSettings(newline: .shiftEnter, stripIndent: true, delayMs: 5, holdMs: 2), chatID: a)

        let second = ChatStore(fileURL: url)
        #expect(second.chats == first.chats)
        // После перезапуска окна не привязаны: все чаты неактивны, привязка — по заголовку.
        #expect(second.rows.allSatisfy { !$0.isActive })
        second.sync(sessions: [session("A", 40)], settings: defaults, now: t(100))
        #expect(second.rows.first { $0.id == a }?.isActive == true)
        let restored = second.rows.first { $0.id == a }!.chat.messages
        #expect(restored.map(\.id) == [pinned.id, secret.id])
        #expect(restored.first?.pinnedAt == t(3))
        #expect(restored.first?.date == t(2))
        #expect(restored.first?.sendCount == 2)
        #expect(second.rows.first { $0.id == a }?.chat.lastSentAt == t(4))
    }

    @Test func fileUsesISO8601Dates() throws {
        let url = tempFile()
        let store = ChatStore(fileURL: url)
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(0))
        let text = try String(contentsOf: url, encoding: .utf8)
        #expect(text.contains("2023-11-14T22:13:20"))
    }

    @Test func everyChangeIsWritten() {
        let url = tempFile()
        let store = ChatStore(fileURL: url)
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(0))
        let id = store.rows[0].id
        func reloaded() -> Chat? { ChatStore(fileURL: url).chats.first }
        #expect(reloaded()?.pinned == false)
        store.setPinned(true, chatID: id)
        #expect(reloaded()?.pinned == true)
        let m = message()
        store.append(m, to: id, limit: 3, now: t(1))
        #expect(reloaded()?.messages == [m])
        store.deleteMessage(m.id, in: id)
        #expect(reloaded()?.messages.isEmpty == true)
        store.deleteChat(id)
        #expect(ChatStore(fileURL: url).chats.isEmpty)
    }

    @Test func failedHistoryWritesKeepExistingChat() throws {
        let url = tempFile()
        let store = ChatStore(fileURL: url)
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t())
        let id = try #require(store.rows.first?.id)
        let original = message("исходное")
        #expect(store.append(original, to: id, limit: 1, now: t()))
        let backup = url.deletingLastPathComponent().appendingPathComponent("saved-chats.json")
        try FileManager.default.moveItem(at: url, to: backup)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: false)

        #expect(!store.append(message("новое"), to: id, limit: 1, now: t()))
        #expect(!store.deleteChat(id))
        #expect(store.rows.first?.chat.messages == [original])
        #expect(store.rows.first?.isActive == true)
        #expect(store.storageIssue?.contains("chats.json") == true)

        try FileManager.default.removeItem(at: url)
        try FileManager.default.moveItem(at: backup, to: url)
        #expect(store.deleteChat(id))
        #expect(store.storageIssue == nil)
        #expect(ChatStore(fileURL: url).chats.isEmpty)
    }

    @Test func failedSyncSaveIsRetriedWithTheSameSnapshot() throws {
        let url = tempFile()
        let store = ChatStore(fileURL: url)
        let open = [session("A", 1)]
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: false)
        store.sync(sessions: open, settings: defaults, now: t())
        let id = try #require(store.rows.first?.id)
        #expect(store.storageIssue != nil)

        try FileManager.default.removeItem(at: url)
        store.sync(sessions: open, settings: defaults, now: t())
        #expect(store.storageIssue == nil)
        #expect(ChatStore(fileURL: url).chats.first?.id == id)
    }

    @Test func syncThatOnlyTouchesLastSeenIsThrottled() {
        let url = tempFile()
        let store = ChatStore(fileURL: url)
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(0))
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(5))
        #expect(ChatStore(fileURL: url).chats[0].lastSeenAt == t(0))
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t(61))
        #expect(ChatStore(fileURL: url).chats[0].lastSeenAt == t(61))
    }

    @Test func brokenChatsFileIsMovedAside() throws {
        let url = tempFile()
        try "{ это не json".write(to: url, atomically: true, encoding: .utf8)
        let store = ChatStore(fileURL: url)
        #expect(store.chats.isEmpty)
        let broken = url.deletingLastPathComponent().appendingPathComponent("chats.json.broken")
        #expect(FileManager.default.fileExists(atPath: broken.path))
        #expect(!FileManager.default.fileExists(atPath: url.path))
        #expect(try String(contentsOf: broken, encoding: .utf8) == "{ это не json")
        // Новый список пишется в чистый файл.
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t())
        #expect(ChatStore(fileURL: url).chats.count == 1)
    }

    @Test func missingFileGivesEmptyList() {
        #expect(ChatStore(fileURL: tempFile()).chats.isEmpty)
    }

    @Test func memoryOnlyStoreWritesNothing() {
        let store = ChatStore(fileURL: nil)
        store.sync(sessions: [session("A", 1)], settings: defaults, now: t())
        #expect(store.rows.count == 1)
    }

    @Test func chatDecodesWithMissingKeys() throws {
        let json = #"[{"clientBundleID":"app","title":"Старый"}]"#
        let chats = try JSONFile.makeDecoder().decode([Chat].self, from: Data(json.utf8))
        #expect(chats.count == 1)
        #expect(chats[0].title == "Старый")
        #expect(chats[0].settings == ChatSettings())
        #expect(chats[0].messages.isEmpty && !chats[0].pinned && chats[0].lastSentAt == nil)
    }

    @Test func messageDecodesWithMissingKeys() throws {
        let json = """
            {"id":"D5A3E6A3-15FA-4D88-BB16-6D7DB9DF2ADF","date":"2023-11-14T22:13:20Z",
             "text":"Старое сообщение","length":16,"source":"field","result":{"finished":{}}}
            """
        let message = try JSONFile.makeDecoder().decode(Message.self, from: Data(json.utf8))
        #expect(message.text == "Старое сообщение")
        #expect(!message.isPinned)
        #expect(message.sendCount == 1)
    }

    @Test func datesWithoutFractionDecode() throws {
        let json = #"[{"clientBundleID":"app","title":"A","lastSeenAt":"2023-11-14T22:13:20Z"}]"#
        let chats = try JSONFile.makeDecoder().decode([Chat].self, from: Data(json.utf8))
        #expect(chats[0].lastSeenAt == t(0))
    }
}
