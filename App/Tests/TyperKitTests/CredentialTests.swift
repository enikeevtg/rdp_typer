import CryptoKit
import Foundation
import Testing
@testable import TyperKit

@MainActor
struct CredentialTests {
    @Test func encryptsRecordsAndBindsThemToTheirSession() throws {
        let url = tempFile("credentials.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let key = SymmetricKey(size: .bits256)
        let first = CredentialStore(fileURL: url) { _ in key }
        let scope = CredentialSession(clientBundleID: appA, title: "Сервер A")
        let other = CredentialSession(clientBundleID: appB, title: scope.title)
        var record = Credential()
        record.name = "example-credential"
        record.login = "sample-login-value"
        record.password = "sample-password-value"
        try first.replace([record], for: scope)
        let bytes = try Data(contentsOf: url)
        let disk = String(decoding: bytes, as: UTF8.self)
        #expect(!disk.contains(record.login))
        #expect(!disk.contains(record.password))
        #expect(!disk.contains(record.name))

        let reopened = CredentialStore(fileURL: url) { create in
            #expect(!create)
            return key
        }
        #expect(reopened.sessions == [scope])
        #expect(try reopened.records(for: scope) == [record])
        #expect(try reopened.records(for: other).isEmpty)

        let tampered = disk.replacingOccurrences(of: appA, with: appB)
        try tampered.write(to: url, atomically: true, encoding: .utf8)
        let modified = CredentialStore(fileURL: url) { _ in key }
        #expect(throws: (any Error).self) { try modified.records(for: other) }
    }

    @Test func inaccessibleEncryptionKeyLeavesExistingFileInPlace() throws {
        enum MissingKey: Error { case unavailable }
        let url = tempFile("credentials.json")
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let scope = CredentialSession(clientBundleID: appA, title: "Сервер")
        let initial = CredentialStore(fileURL: url) { _ in SymmetricKey(size: .bits256) }
        var record = Credential()
        record.name = "Профиль"
        record.typesLogin = false
        record.password = "пример"
        try initial.replace([record], for: scope)
        let saved = try Data(contentsOf: url)
        let reopen = CredentialStore(fileURL: url) { create in
            #expect(!create)
            throw MissingKey.unavailable
        }
        #expect(throws: MissingKey.unavailable) { try reopen.replace([record], for: scope) }
        #expect(try Data(contentsOf: url) == saved)
    }

    @Test func credentialStepsUseLiteralSpacesAndSkipDisabledLoginTransition() throws {
        var record = Credential()
        record.name = "  Профиль "
        record.login = "x"
        record.password = " y "
        record.afterLogin = .enter
        record.afterPassword = .none
        #expect(try Credential.validated([record]).first?.name == "Профиль")
        #expect(record.typingSteps == [
            .text("x"), .returnKey(shift: false), .text(" "), .text("y"), .text(" "), .returnKey(shift: false),
        ])
        record.typesLogin = false
        for transition in CredentialTransition.allCases {
            record.afterLogin = transition
            #expect(record.typingSteps == [.text(" "), .text("y"), .text(" "), .returnKey(shift: false)])
        }
        record.afterPassword = .tab
        #expect(record.typingSteps == [.text(" "), .text("y"), .text(" "), .tab, .returnKey(shift: false)])
        record.afterLogin = .tab
        record.typesLogin = true
        #expect(record.typingSteps == [.text("x"), .tab, .text(" "), .text("y"), .text(" "), .tab, .returnKey(shift: false)])
        var duplicate = record
        duplicate.name = "профиль"
        #expect(throws: CredentialValidationError.duplicateName) { try Credential.validated([record, duplicate]) }
    }

    @Test func credentialsRetainClosedChatsAndKeepTheOldTitleReachable() {
        let scope = CredentialSession(clientBundleID: appA, title: "A")
        let chats = ChatStore(fileURL: nil)
        chats.sync(sessions: [session("A", 1)], settings: defaults, now: t(), retaining: [scope])
        let liveID = chats.rows[0].id
        chats.sync(sessions: [session("B", 1)], settings: defaults, now: t(1), retaining: [scope])
        #expect(chats.rows.count == 2)
        #expect(chats.rows.first { $0.id == liveID }?.chat.title == "B")
        #expect(chats.rows.first { $0.chat.title == "A" }?.isActive == false)
        chats.sync(sessions: [], settings: defaults, now: t(day(90)), retaining: [scope])
        #expect(chats.rows.map(\.chat.title) == ["A"])
        chats.sync(sessions: [], settings: defaults, now: t(day(90)), retaining: [])
        #expect(chats.rows.isEmpty)
    }

    @Test func retentionPolicyStillRemovesOldHistoryFromCredentialChats() {
        let scope = CredentialSession(clientBundleID: appA, title: "Сервер")
        let chats = ChatStore(fileURL: nil)
        chats.sync(sessions: [session(scope.title, 1)], settings: defaults, now: t(), retaining: [scope])
        let id = chats.rows[0].id
        chats.append(message(), to: id, limit: 3, now: t())
        chats.sync(sessions: [], settings: defaults, now: t(day(90)), retaining: [scope])
        #expect(chats.rows.first?.id == id)
        #expect(chats.rows.first?.chat.messages.isEmpty == true)
        #expect(chats.rows.first?.chat.lastSentAt == nil)
    }
}
