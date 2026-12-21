import CryptoKit
import Foundation
import Testing
import TyperKit
@testable import TyperUI

@MainActor
private final class StubAuthentication: CredentialAuthenticating {
    var accepts = true
    private(set) var requests = 0

    func authenticate() async throws -> Bool {
        requests += 1
        return accepts
    }

    func cancel() {}
}

@MainActor
struct CredentialFlowTests {
    @Test func clearingHistoryAndDeletingCredentialsAreIndependent() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let key = SymmetricKey(size: .bits256)
        let store = CredentialStore(fileURL: directory.appendingPathComponent("credentials.json")) { _ in key }
        let access = CredentialAccess(store: store, authenticator: StubAuthentication())
        let h = Harness(credentials: access)
        let id = h.chatID
        let scope = CredentialSession(try #require(h.model.row(id)).chat)
        var record = Credential()
        record.name = "Запись"
        record.password = "sample"
        record.typesLogin = false
        try store.replace([record], for: scope)
        h.model.setPinned(true, chatID: id)
        let custom = ChatSettings(stripIndent: true)
        h.model.updateChatSettings(custom, chatID: id)
        h.model.setDraft("текст", for: id)
        h.model.send(chatID: id, secret: false)
        h.typing.finish()
        h.model.setMessagePinned(true, messageID: h.messages[0].id, chatID: id)
        h.model.setDraft("черновик", for: id)

        h.model.clearHistory(id, expectedSession: scope)
        #expect(h.messages.isEmpty)
        #expect(store.count(for: scope) == 1)
        #expect(h.model.row(id)?.chat.pinned == true)
        #expect(h.model.row(id)?.chat.settings == custom)
        #expect(h.model.draft(for: id) == "черновик")

        h.model.send(chatID: id, secret: false)
        h.typing.finish()
        let history = h.messages
        h.model.deleteCredentials(id, expectedSession: scope, expectedCount: 1)
        #expect(store.count(for: scope) == 0)
        #expect(h.messages == history)
        #expect(h.model.row(id)?.chat.settings == custom)
    }

    @Test func credentialActivityResetsTheTimeoutAndAnExpiredEditorRequiresAuthentication() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let key = SymmetricKey(size: .bits256)
        let store = CredentialStore(fileURL: directory.appendingPathComponent("credentials.json")) { _ in key }
        let authenticator = StubAuthentication()
        let access = CredentialAccess(store: store, authenticator: authenticator)
        var settings = GlobalSettings()
        settings.credentialAuthentication.afterOpening = false
        settings.credentialAuthentication.afterSystemUnlock = false
        settings.credentialAuthentication.afterInactivity = true
        let h = Harness(settings: settings, credentials: access)
        var instant = ContinuousClock.now
        h.model.credentialNow = { instant }

        #expect(await h.model.unlockCredentials())
        #expect(authenticator.requests == 0)
        let scope = CredentialSession(try #require(h.model.selectedRow).chat)
        let editor = try access.openEditor(for: scope)
        editor.startAdding()
        editor.showsPassword = true
        let draftID = try #require(editor.selectedID)

        let idleTime = Duration.seconds(CredentialAuthenticationSettings.inactivityMinutes * 60)
        instant += idleTime - .seconds(1)
        #expect(h.model.noteCredentialActivity())
        #expect(editor.showsPassword)

        instant += idleTime
        #expect(!h.model.noteCredentialActivity())
        #expect(!access.isUnlocked)
        #expect(!editor.showsPassword)
        #expect(editor.selectedID == draftID)
        #expect(authenticator.requests == 0)

        authenticator.accepts = false
        #expect(!(await h.model.unlockCredentials()))
        #expect(!access.isUnlocked)
        authenticator.accepts = true
        #expect(await h.model.unlockCredentials())
        #expect(authenticator.requests == 2)
        #expect(try access.openEditor(for: scope) === editor)
    }

    @Test func neverModeOverridesInactivityWithoutDiscardingTheSetting() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let key = SymmetricKey(size: .bits256)
        let store = CredentialStore(fileURL: directory.appendingPathComponent("credentials.json")) { _ in key }
        let authenticator = StubAuthentication()
        let access = CredentialAccess(store: store, authenticator: authenticator)
        var settings = GlobalSettings()
        settings.credentialAuthentication.afterOpening = false
        settings.credentialAuthentication.afterSystemUnlock = false
        settings.credentialAuthentication.afterInactivity = true
        settings.credentialAuthentication.mode = .never
        let h = Harness(settings: settings, credentials: access)
        var instant = ContinuousClock.now
        h.model.credentialNow = { instant }

        #expect(await h.model.unlockCredentials())
        instant += .seconds(CredentialAuthenticationSettings.inactivityMinutes * 60)
        #expect(h.model.noteCredentialActivity())
        #expect(authenticator.requests == 0)

        settings.credentialAuthentication.mode = .events
        h.model.saveSettings(settings)
        h.model.lockCredentials()
        instant += .seconds(CredentialAuthenticationSettings.inactivityMinutes * 60)
        #expect(await h.model.unlockCredentials())
        #expect(authenticator.requests == 1)
        #expect(h.model.settings.credentialAuthentication.afterInactivity)
    }

    @Test func authenticationPromptsFollowEventsAndOverrides() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let key = SymmetricKey(size: .bits256)
        let store = CredentialStore(fileURL: directory.appendingPathComponent("credentials.json")) { _ in key }
        let authenticator = StubAuthentication()
        let access = CredentialAccess(store: store, authenticator: authenticator)
        var settings = GlobalSettings()
        settings.credentialAuthentication.afterOpening = false
        let h = Harness(settings: settings, credentials: access)

        #expect(await h.model.unlockCredentials())
        h.model.lockCredentials(after: .applicationOpen)
        #expect(await h.model.unlockCredentials())
        #expect(authenticator.requests == 0)

        h.model.lockCredentials()
        #expect(await h.model.unlockCredentials())
        #expect(await h.model.unlockCredentials())
        #expect(authenticator.requests == 1)

        settings.credentialAuthentication.mode = .always
        h.model.saveSettings(settings)
        #expect(await h.model.unlockCredentials())
        authenticator.accepts = false
        #expect(!(await h.model.unlockCredentials()))
        #expect(authenticator.requests == 3)

        settings.credentialAuthentication.mode = .never
        h.model.saveSettings(settings)
        h.model.lockCredentials()
        #expect(await h.model.unlockCredentials())
        #expect(authenticator.requests == 3)

        settings.credentialAuthentication.mode = .events
        h.model.saveSettings(settings)
        authenticator.accepts = true
        #expect(await h.model.unlockCredentials())
        #expect(authenticator.requests == 4)
        #expect(!h.model.settings.credentialAuthentication.afterOpening)
        #expect(h.model.settings.credentialAuthentication.afterSystemUnlock)
    }

    @Test func blockingAccessDuringWindowLookupCancelsCredentialInput() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let key = SymmetricKey(size: .bits256)
        let store = CredentialStore(fileURL: directory.appendingPathComponent("credentials.json")) { _ in key }
        let access = CredentialAccess(store: store, authenticator: StubAuthentication())
        var knownByTitle = Harness.session
        knownByTitle.window = nil
        let h = Harness(sessions: [knownByTitle], credentials: access)
        let scope = CredentialSession(try #require(h.model.selectedRow).chat)
        var record = Credential()
        record.name = "Учётная запись"
        record.typesLogin = false
        record.password = "sample-password"
        try store.replace([record], for: scope)
        #expect(await h.model.unlockCredentials())
        h.model.sendCredential(record.id, chatID: h.chatID, session: scope)
        #expect(h.model.isTyping)
        #expect(h.windows.titleRequests == [knownByTitle])
        h.model.lockCredentials()
        h.windows.open([Harness.session])
        h.windows.finishTitleLookup?(.success(Harness.window))
        #expect(!h.model.isTyping)
        #expect(h.typing.requests.isEmpty)
    }

    @Test func accessIsRequestedOnceAndLockConcealsFieldsWithoutDiscardingEdits() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let authenticator = StubAuthentication()
        let key = SymmetricKey(size: .bits256)
        let store = CredentialStore(fileURL: directory.appendingPathComponent("credentials.json")) { _ in key }
        let access = CredentialAccess(store: store, authenticator: authenticator)
        let harness = Harness(credentials: access)
        let model = harness.model
        let session = CredentialSession(try #require(model.selectedRow).chat)
        var record = Credential()
        record.name = "Учётная запись"
        record.login = "test-login"
        record.password = "test-password"
        try store.replace([record], for: session)
        #expect(throws: CredentialAccess.Failure.locked) { try access.records(for: session) }

        #expect(await model.unlockCredentials())
        #expect(await model.unlockCredentials())
        #expect(authenticator.requests == 1)
        let editor = try access.openEditor(for: session)
        #expect(!editor.showsLogin && !editor.showsPassword)
        editor.showsLogin = true
        #expect(!editor.showsPassword)
        editor.showsPassword = true
        var draft = try #require(editor.selectedRecord)
        draft.password = "edited-test-password"
        editor.updateSelection(draft)
        model.lockCredentials()
        #expect(!access.isUnlocked)
        #expect(!editor.showsLogin && !editor.showsPassword)
        #expect(await model.unlockCredentials())
        #expect(authenticator.requests == 2)
        #expect(try access.openEditor(for: session) === editor)
        #expect(editor.selectedRecord?.password == "edited-test-password")
        #expect(try access.records(for: session)[0].password == "test-password")
        model.closeCredentialSettings()
        #expect(try access.openEditor(for: session).savedRecords[0].password == "test-password")
    }

    @Test func editorSavesOneRecordAtATimeAndStaysOpen() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let key = SymmetricKey(size: .bits256)
        let store = CredentialStore(fileURL: directory.appendingPathComponent("credentials.json")) { _ in key }
        let access = CredentialAccess(store: store, authenticator: StubAuthentication())
        let h = Harness(credentials: access)
        let session = CredentialSession(try #require(h.model.selectedRow).chat)
        #expect(await h.model.unlockCredentials())
        let editor = try access.openEditor(for: session)
        #expect(editor.selectedRecord == nil)

        editor.startAdding()
        #expect(!editor.showsLogin && !editor.showsPassword)
        var first = try #require(editor.selectedRecord)
        first.name = "Первая запись"
        first.typesLogin = false
        first.password = "demo-one"
        editor.updateSelection(first)
        editor.showsPassword = true
        try h.model.saveCredentialSelection(in: editor)
        #expect(access.editor === editor)
        #expect(!editor.isCreating)
        #expect(!editor.showsPassword)
        #expect(try access.records(for: session) == [first])

        first.password = "edited-demo-one"
        editor.updateSelection(first)
        editor.showsLogin = true
        editor.startAdding()
        #expect(!editor.showsLogin)
        var second = try #require(editor.selectedRecord)
        second.name = "Вторая запись"
        second.typesLogin = false
        second.password = "demo-two"
        editor.updateSelection(second)
        try h.model.saveCredentialSelection(in: editor)
        #expect(try access.records(for: session).map(\.password) == ["demo-one", "demo-two"])

        editor.selectedID = first.id
        #expect(editor.selectedRecord == first)
        try h.model.saveCredentialSelection(in: editor)
        #expect(try access.records(for: session) == [first, second])

        try h.model.removeCredential(second.id, in: editor)
        #expect(try access.records(for: session) == [first])
        #expect(editor.selectedID == first.id)

        editor.startAdding()
        let unsavedID = try #require(editor.selectedID)
        try h.model.removeCredential(first.id, in: editor)
        #expect(try access.records(for: session).isEmpty)
        #expect(editor.selectedID == unsavedID)
        try h.model.removeCredential(unsavedID, in: editor)
        #expect(editor.choices.isEmpty)
        #expect(editor.selectedID == nil)
        #expect(access.editor === editor)
    }

    @Test func sendChecksTargetAndOnlySuccessfulOptedInSendsWriteHistory() async throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: directory) }
        let key = SymmetricKey(size: .bits256)
        let store = CredentialStore(fileURL: directory.appendingPathComponent("credentials.json")) { _ in key }
        let access = CredentialAccess(store: store, authenticator: StubAuthentication())
        let h = Harness(credentials: access)
        let scope = CredentialSession(try #require(h.model.selectedRow).chat)
        var record = Credential()
        record.name = "Демонстрационная запись"
        record.password = "x"
        record.typesLogin = false
        record.afterLogin = .tab
        record.afterPassword = .none
        try store.replace([record], for: scope)
        h.model.sendCredential(record.id, chatID: h.chatID, session: scope)
        #expect(h.typing.requests.isEmpty)
        #expect(await h.model.unlockCredentials())

        h.model.sendCredential(record.id, chatID: h.chatID, session: scope)
        let request = try #require(h.typing.requests.last)
        #expect(request.text.isEmpty)
        #expect(request.credentialSteps == [.text("x"), .returnKey(shift: false)])
        h.windows.frontmost = Harness.session
        #expect(request.verifyFocus?() == true)
        h.windows.frontmost = SessionWindow(clientBundleID: Harness.client.bundleID, title: scope.title, window: nil)
        #expect(request.verifyFocus?() == false)
        h.typing.finish()
        #expect(h.messages.isEmpty)

        record.recordsHistory = true
        try store.replace([record], for: scope)
        h.model.sendCredential(record.id, chatID: h.chatID, session: scope)
        h.typing.finish(.stopped(typed: 1, reason: "окно RDP потеряло фокус"))
        #expect(h.messages.isEmpty)
        #expect(h.model.errorMessage?.contains("остановлен") == true)

        h.model.sendCredential(record.id, chatID: h.chatID, session: scope)
        h.typing.finish()
        let mark = try #require(h.messages.first)
        #expect(mark.text == "Введены учётные данные «Демонстрационная запись»")
        #expect(!mark.canReuseText)
        h.model.resend(messageID: mark.id, chatID: h.chatID)
        #expect(h.typing.requests.count == 3)

        let id = h.chatID
        h.windows.open([])
        #expect(h.model.row(id) != nil)
        h.model.deleteChat(id, expectedSession: scope, expectedCredentialCount: 1)
        #expect(h.model.row(id) == nil)
        #expect(store.count(for: scope) == 0)
    }
}
