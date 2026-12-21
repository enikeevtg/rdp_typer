// Модель приложения со службами-заглушками: отправка, подтверждение,
// сочетания, история, обновление списка.

import Foundation
import Testing
@testable import TyperUI
import TyperKit

@MainActor
final class Harness {
    let chats = ChatStore(fileURL: nil)
    let settings: StubSettings
    let windows = StubWindows()
    let typing = StubTyping()
    let hotKeys = StubHotKeys()
    let permissions = StubPermissions()
    let statusBar = StubStatusBar()
    let loginItem = StubLoginItem()
    let clipboard = StubClipboard()
    let date = Date(timeIntervalSince1970: 1_800_000_000)
    let model: AppModel
    private(set) var openedMainWindow = 0

    nonisolated static let client = RDPClient.windowsApp
    nonisolated static let window = TyperKit.WindowRef(pid: 42, token: 7)
    nonisolated static let session = SessionWindow(clientBundleID: client.bundleID, title: "Сервер", window: window)

    init(
        settings: GlobalSettings = GlobalSettings(), sessions: [SessionWindow] = [Harness.session],
        credentials: CredentialAccess? = nil
    ) {
        self.settings = StubSettings(settings)
        windows.sessions = sessions
        let date = date
        model = AppModel(
            chats: chats, settings: self.settings, windows: windows, typing: typing, hotKeys: hotKeys,
            permissions: permissions, statusBar: statusBar, loginItem: loginItem, clipboard: clipboard,
            credentials: credentials,
            now: { date }
        )
        model.onOpenMainWindow = { [unowned self] in openedMainWindow += 1 }
        model.frontmostApplication = { FrontApplication(pid: 99, bundleID: "com.apple.TextEdit", name: "TextEdit") }
        model.start()
    }

    var chatID: UUID { model.rows[0].id }
    var messages: [Message] { model.row(chatID)?.chat.messages ?? [] }
}

@MainActor
struct AppModelTests {
    @Test func startConfiguresServices() {
        let h = Harness()
        #expect(h.windows.configured == [[Harness.client]])
        #expect(h.hotKeys.registered == [HotKeyBindings()])
        #expect(h.model.rows.count == 1)
        #expect(h.model.selectedChatID == h.chatID)
        // Автозапуск приведён к настройке.
        #expect(h.loginItem.isEnabled)
    }

    @Test func loginItemErrorIsShownNotThrown() {
        let loginFails = Harness(settings: GlobalSettings(launchAtLogin: false))
        #expect(loginFails.model.loginItemError == nil)
        loginFails.loginItem.fails = true
        var settings = loginFails.model.settings
        settings.launchAtLogin = true
        loginFails.model.saveSettings(settings)
        #expect(loginFails.model.loginItemError != nil)
    }

    @Test func failedSettingsSaveDoesNotChangeRunningConfiguration() {
        let h = Harness()
        h.settings.storageIssue = "Не удалось сохранить настройки"
        var settings = h.model.settings
        settings.launchAtLogin = false
        h.model.saveSettings(settings)
        #expect(h.model.settings.launchAtLogin)
        #expect(h.loginItem.isEnabled)
        #expect(h.model.settingsStorageIssue == h.settings.storageIssue)
    }

    @Test func sendFromChatRaisesTypesAndSaves() throws {
        let h = Harness()
        h.model.setDraft("привет", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)

        #expect(h.windows.raised == [Harness.window])
        let request = try #require(h.typing.requests.first)
        #expect(request.text == "привет")
        #expect(request.clientPID == 42)
        #expect(request.client == Harness.client)
        #expect(request.switchKeyboardMode)
        #expect(!request.waitForModifierRelease)
        h.windows.frontmost = Harness.session
        #expect(request.verifyFocus?() == true)
        h.windows.frontmost?.window = WindowRef(pid: Harness.window.pid, token: 8)
        #expect(request.verifyFocus?() == false)
        #expect(h.model.draft(for: h.chatID).isEmpty)
        #expect(h.model.isTyping)
        #expect(!h.model.canSend(chatID: h.chatID))

        h.typing.finish()
        #expect(!h.model.isTyping)
        #expect(h.messages.count == 1)
        #expect(h.messages[0].text == "привет")
        #expect(h.messages[0].length == 6)
        #expect(h.messages[0].source == .field)
        #expect(h.messages[0].result == .finished)
        #expect(h.statusBar.idleCount >= 2)
    }

    @Test func emptyDraftSendsNothing() {
        let h = Harness()
        h.model.send(chatID: h.chatID, secret: false)
        #expect(h.windows.raised.isEmpty)
        #expect(h.typing.requests.isEmpty)
    }

    @Test func secretSendKeepsOnlyMark() {
        let h = Harness()
        h.model.setDraft("пароль", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: true)
        h.typing.finish()
        #expect(h.messages[0].text == nil)
        #expect(h.messages[0].length == 6)
        #expect(Texts.secret(length: 6) == "••• 6 символов")
    }

    @Test func lockSendsWithoutSavingAndTurnsOff() {
        let h = Harness()
        h.model.setSecretLock(true, for: h.chatID)
        h.model.setDraft("токен", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        #expect(!h.model.isSecretLocked(h.chatID))
        h.typing.finish()
        #expect(h.messages[0].isSecret)
    }

    @Test func longTextNeedsConfirmation() throws {
        let h = Harness(settings: GlobalSettings(confirmThreshold: 5))
        h.model.setDraft("1234567890", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)

        let confirmation = try #require(h.model.pendingConfirmation)
        #expect(confirmation.characters == 10)
        #expect(confirmation.title == "Набрать 10 символов (~1 с)?")
        #expect(h.windows.raised.isEmpty)
        #expect(h.openedMainWindow == 0)

        h.model.confirm(confirmation)
        #expect(h.model.pendingConfirmation == nil)
        #expect(h.windows.raised == [Harness.window])
        #expect(h.typing.requests.map(\.text) == ["1234567890"])
        #expect(h.model.draft(for: h.chatID).isEmpty)

        h.typing.finish()
        h.model.confirm(confirmation)
        #expect(h.typing.requests.count == 1)
    }

    @Test func declinedLongTextKeepsDraft() throws {
        let h = Harness(settings: GlobalSettings(confirmThreshold: 5))
        h.model.setDraft("1234567890", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        let confirmation = try #require(h.model.pendingConfirmation)
        h.model.cancelPendingConfirmation(confirmation)
        h.model.confirm(confirmation)
        #expect(h.model.pendingConfirmation == nil)
        #expect(h.windows.raised.isEmpty)
        #expect(h.typing.requests.isEmpty)
        #expect(h.model.draft(for: h.chatID) == "1234567890")
    }

    @Test func staleActionsAndHotKeysDoNotChangeTheCurrentConfirmation() throws {
        let h = Harness(settings: GlobalSettings(confirmThreshold: 5))
        h.model.setDraft("первый текст", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        let first = try #require(h.model.pendingConfirmation)
        h.model.cancelPendingConfirmation(first)

        h.model.setDraft("второй текст", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        let second = try #require(h.model.pendingConfirmation)
        h.windows.frontmost = Harness.session
        h.clipboard.text = "текст из буфера"
        h.hotKeys.press(.typeClipboard)
        h.model.confirm(first)
        h.model.cancelPendingConfirmation(first)
        #expect(h.model.pendingConfirmation?.id == second.id)
        #expect(h.typing.requests.isEmpty)

        h.model.confirm(second)
        #expect(h.typing.requests.map(\.text) == ["второй текст"])
    }

    @Test func failedRaiseKeepsDraft() {
        let h = Harness()
        h.windows.raiseSucceeds = false
        h.model.setDraft("текст", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        #expect(h.model.errorMessage == "Окно не вышло вперёд")
        #expect(h.typing.requests.isEmpty)
        #expect(h.model.draft(for: h.chatID) == "текст")
        #expect(!h.model.isTyping)
        #expect(h.messages.isEmpty)
    }

    @Test func firstSendFindsWindowAfterLongTextConfirmation() throws {
        var session = Harness.session
        session.window = nil
        let h = Harness(settings: GlobalSettings(confirmThreshold: 5), sessions: [session])
        let id = h.chatID
        h.model.setDraft("секрет", for: id)
        #expect(h.model.canSend(chatID: id))
        h.model.send(chatID: id, secret: true)
        #expect(h.windows.titleRequests.isEmpty)
        h.model.confirm(try #require(h.model.pendingConfirmation))
        #expect(h.windows.titleRequests == [session])
        #expect(h.typing.requests.isEmpty)
        #expect(h.model.draft(for: id) == "секрет")

        h.windows.open([Harness.session])
        h.windows.finishTitleLookup?(.success(Harness.window))
        #expect(h.typing.requests.map(\.clientPID) == [Harness.window.pid])
        #expect(h.typing.requests.map(\.text) == ["секрет"])
        #expect(h.model.draft(for: id).isEmpty)
        h.typing.finish()
        #expect(h.messages.count == 1)
        #expect(h.messages.first?.isSecret == true)

        h.windows.open([])
        h.model.setDraft("текст", for: id)
        h.model.send(chatID: id, secret: false)
        #expect(!h.model.canSend(chatID: id))
        #expect(h.model.errorMessage?.contains("закрыто") == true)
        #expect(h.windows.titleRequests == [session])
    }

    @Test func failedFirstSendPreservesDraftAndSecretLock() {
        var session = Harness.session
        session.window = nil
        let h = Harness(sessions: [session])
        let id = h.chatID
        h.model.setSecretLock(true, for: id)
        h.model.setDraft("пароль", for: id)
        for error in [WindowLookupError.ambiguous, .unavailable, .focusFailed] {
            h.model.send(chatID: id, secret: false)
            h.windows.finishTitleLookup?(.failure(error))
            #expect(h.model.errorMessage != nil)
            #expect(!h.model.isTyping)
            #expect(h.model.draft(for: id) == "пароль")
            #expect(h.model.isSecretLocked(id))
            #expect(h.messages.isEmpty)
            #expect(h.typing.requests.isEmpty)
        }
    }

    @Test func stopDuringFirstWindowLookupPreventsTyping() {
        var session = Harness.session
        session.window = nil
        let h = Harness(sessions: [session])
        let id = h.chatID
        h.model.setDraft("текст", for: id)
        h.model.send(chatID: id, secret: false)
        h.model.stop()
        h.windows.open([Harness.session])
        h.windows.finishTitleLookup?(.success(Harness.window))
        #expect(h.typing.requests.isEmpty)
        #expect(!h.model.isTyping)
        #expect(h.model.draft(for: id) == "текст")
    }

    @Test func firstSendRejectsAWindowBoundToAnotherChat() {
        var session = Harness.session
        session.window = nil
        let h = Harness(sessions: [session])
        let id = h.chatID
        h.model.setDraft("текст", for: id)
        h.model.send(chatID: id, secret: false)
        let otherWindow = TyperKit.WindowRef(pid: Harness.window.pid, token: 8)
        let other = SessionWindow(clientBundleID: session.clientBundleID, title: "Другая", window: otherWindow)
        h.windows.open([Harness.session, other])
        h.windows.finishTitleLookup?(.success(otherWindow))
        #expect(h.typing.requests.isEmpty)
        #expect(h.model.errorMessage != nil)
        #expect(h.model.draft(for: id) == "текст")
    }

    @Test func navigateByTitleBlocksOverlappingRequestsAndPreservesDraft() {
        var session = Harness.session
        session.window = nil
        let h = Harness(sessions: [session])
        let id = h.chatID
        h.model.setDraft("черновик", for: id)
        h.model.showSessionWindow(chatID: id)
        h.model.showSessionWindow(chatID: id)
        h.clipboard.text = "буфер"
        h.hotKeys.press(.typeClipboard)
        #expect(h.windows.titleRequests == [session])
        #expect(h.typing.requests.isEmpty)
        h.windows.finishTitleLookup?(.failure(.ambiguous))
        #expect(h.model.errorMessage?.contains(session.title) == true)
        #expect(h.model.canShowSessionWindow(chatID: id))

        h.model.showSessionWindow(chatID: id)
        h.windows.open([Harness.session])
        #expect(!h.model.canSend(chatID: id))
        h.windows.finishTitleLookup?(.success(Harness.window))
        #expect(h.model.canSend(chatID: id))
        #expect(h.model.errorMessage == nil)
        #expect(h.model.draft(for: id) == "черновик")
        #expect(h.messages.isEmpty)
        #expect(h.typing.requests.isEmpty)
    }

    @Test func blockedSendExplainsWhy() {
        let h = Harness()
        h.permissions.state.accessibility = false
        h.model.requestPermissions()
        h.model.setDraft("текст", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        #expect(h.windows.raised.isEmpty)
        #expect(h.model.errorMessage == "Не отправлено: нет разрешения «Универсальный доступ»")
        #expect(h.model.draft(for: h.chatID) == "текст")
    }

    @Test func showSessionWindowRaisesWithoutTyping() {
        let h = Harness()
        h.model.showSessionWindow(chatID: h.chatID)
        #expect(h.windows.raised == [Harness.window])
        #expect(h.typing.requests.isEmpty)
        #expect(h.model.errorMessage == nil)
        h.windows.raiseSucceeds = false
        h.model.showSessionWindow(chatID: h.chatID)
        #expect(h.model.errorMessage == "Окно не вышло вперёд")
    }

    @Test func opensClosedChatFromItsFileAndRaisesItAfterConnection() throws {
        let h = Harness()
        let id = h.chatID
        let file = URL(fileURLWithPath: "/tmp/Test server.RDP")
        h.model.updateConnectionFile(file, chatID: id)
        h.model.setDraft("черновик", for: id)
        h.windows.open([])
        #expect(h.model.row(id)?.isActive == false)
        #expect(h.model.canOpenSession(chatID: id))

        h.model.openSession(chatID: id)
        h.model.openSession(chatID: id)
        #expect(h.windows.launchedConnections.count == 1)
        #expect(h.windows.launchedConnections.first?.0 == file)
        #expect(h.windows.launchedConnections.first?.1 == Harness.client.bundleID)
        #expect(h.model.isConnecting(id))
        h.windows.finishConnectionLaunch?(.success(()))
        #expect(h.model.isConnecting(id))
        #expect(!h.model.canSend(chatID: id))

        var reopened = Harness.session
        reopened.window = WindowRef(pid: 42, token: 9)
        h.windows.open([reopened])
        #expect(h.model.row(id)?.session == reopened)
        #expect(!h.model.isConnecting(id))
        h.model.openSession(chatID: id)
        #expect(h.windows.raised == [try #require(reopened.window)])
        #expect(h.windows.launchedConnections.count == 1)
        #expect(h.typing.requests.isEmpty)
        #expect(h.model.draft(for: id) == "черновик")
    }

    @Test func launchesSavedWindowsDeviceAndProtectsAgainstDuplicateRequests() throws {
        let h = Harness()
        let id = h.chatID
        h.model.updateConnectionMethod(.savedDevice, deviceName: "Избранный сервер", chatID: id)
        h.windows.open([])
        #expect(h.model.row(id)?.isActive == false)
        #expect(h.model.canOpenSession(chatID: id))
        h.model.openSession(chatID: id)
        h.model.openSession(chatID: id)
        #expect(h.windows.launchedDevices == ["Избранный сервер"])
        #expect(h.windows.launchedConnections.isEmpty)
        h.windows.finishConnectionLaunch?(.success(()))
        #expect(h.model.isConnecting(id))
        var reopened = Harness.session
        reopened.window = WindowRef(pid: 42, token: 9)
        h.windows.open([reopened])
        #expect(!h.model.isConnecting(id))
        h.model.openSession(chatID: id)
        #expect(h.windows.raised == [try #require(reopened.window)])
        #expect(h.windows.launchedDevices.count == 1)
        #expect(h.typing.requests.isEmpty)
    }

    @Test func savedDeviceCanBeLaunchedByTitleAndRequiresAccessibility() {
        let h = Harness()
        let id = h.chatID
        h.model.setDraft("text", for: id)
        h.model.send(chatID: id, secret: false)
        h.typing.finish()
        h.windows.open([])
        h.permissions.state.accessibility = false
        h.permissions.onChange?()
        #expect(!h.model.canOpenSession(chatID: id))
        h.model.openSession(chatID: id)
        #expect(h.windows.launchedDevices.isEmpty)
        h.permissions.state.accessibility = true
        h.permissions.onChange?()
        h.model.openSession(chatID: id)
        #expect(h.windows.launchedDevices == [Harness.session.title])
    }

    @Test func connectionFailureCanBeRetriedAndBindingsArePerChat() throws {
        struct MissingFile: LocalizedError {
            var errorDescription: String? { "Файл недоступен" }
        }
        let other = SessionWindow(clientBundleID: Harness.client.bundleID, title: "Другой сервер", window: WindowRef(pid: 42, token: 8))
        let h = Harness(sessions: [Harness.session, other])
        let id = try #require(h.model.rows.first { $0.chat.title == Harness.session.title }?.id)
        let otherID = try #require(h.model.rows.first { $0.chat.title == other.title }?.id)
        h.model.updateConnectionFile(URL(fileURLWithPath: "/tmp/example.rdp"), chatID: id)
        h.model.updateConnectionFile(URL(fileURLWithPath: "/tmp/example.txt"), chatID: otherID)
        #expect(h.model.row(otherID)?.chat.connectionFilePath == nil)
        h.windows.open([])
        h.model.openSession(chatID: id)
        h.windows.finishConnectionLaunch?(.failure(MissingFile()))
        #expect(h.model.errorMessage?.contains("Файл недоступен") == true)
        #expect(!h.model.isConnecting(id))
        h.model.openSession(chatID: id)
        #expect(h.windows.launchedConnections.count == 2)
        h.windows.finishConnectionLaunch?(.success(()))
        h.model.updateConnectionFile(nil, chatID: id)
        #expect(!h.model.isConnecting(id))
        #expect(!h.model.canOpenSession(chatID: id))
    }

    @Test func hotKeyInSessionTypesWithChatSettingsAndSaves() {
        let h = Harness()
        let custom = ChatSettings(newline: .shiftEnter, stripIndent: true, delayMs: 3, holdMs: 2)
        h.model.updateChatSettings(custom, chatID: h.chatID)
        h.windows.frontmost = Harness.session
        h.clipboard.text = "из буфера"
        h.hotKeys.press(.typeClipboard)

        #expect(h.windows.raised.isEmpty)
        let request = h.typing.requests[0]
        #expect(request.settings == custom)
        #expect(request.clientPID == 42)
        #expect(request.waitForModifierRelease)
        #expect(request.switchKeyboardMode)
        #expect(request.verifyFocus?() == true)
        h.windows.frontmost = nil
        #expect(request.verifyFocus?() == false)
        h.typing.finish()
        #expect(h.messages[0].text == "из буфера")
        #expect(h.messages[0].source == .clipboard)
    }

    @Test func secretHotKeyInSessionSavesMark() {
        let h = Harness()
        h.windows.frontmost = Harness.session
        h.clipboard.text = "секрет"
        h.hotKeys.press(.typeClipboardSecret)
        h.typing.finish()
        #expect(h.messages[0].isSecret)
        #expect(h.messages[0].source == .clipboard)
    }

    @Test func hotKeyOutsideSessionUsesDefaults() {
        let defaults = ChatSettings(delayMs: 10, holdMs: 5)
        let h = Harness(settings: GlobalSettings(defaultChatSettings: defaults))
        h.windows.frontmost = nil
        h.clipboard.text = "куда угодно"
        h.hotKeys.press(.typeClipboard)

        let request = h.typing.requests[0]
        #expect(request.settings == defaults)
        #expect(request.clientPID == 99)
        #expect(!request.switchKeyboardMode)
        #expect(request.waitForModifierRelease)
        #expect(request.verifyFocus == nil)
        h.typing.finish()
        #expect(h.messages.isEmpty)
    }

    @Test func emptyClipboardTypesNothing() {
        let h = Harness()
        h.clipboard.text = ""
        h.hotKeys.press(.typeClipboard)
        #expect(h.typing.requests.isEmpty)
    }

    @Test func longHotKeyTextAsksInAppThenRaisesSession() throws {
        let h = Harness(settings: GlobalSettings(confirmThreshold: 3))
        h.windows.frontmost = Harness.session
        h.clipboard.text = "длинный"
        h.hotKeys.press(.typeClipboard)
        #expect(h.openedMainWindow == 1)
        #expect(h.typing.requests.isEmpty)

        h.model.confirm(try #require(h.model.pendingConfirmation))
        #expect(h.windows.raised == [Harness.window])
        #expect(h.typing.requests[0].clientPID == 42)
        h.typing.finish()
        #expect(h.messages[0].text == "длинный")
    }

    @Test func longHotKeyTextOutsideSessionIsNotTyped() throws {
        let h = Harness(settings: GlobalSettings(confirmThreshold: 3))
        h.clipboard.text = "длинный"
        h.hotKeys.press(.typeClipboard)
        // Вернуть окно после подтверждения нечем — отказ сразу, без вопроса.
        #expect(h.model.pendingConfirmation == nil)
        #expect(h.typing.requests.isEmpty)
        #expect(h.model.errorMessage != nil)
    }

    @Test func hotKeyIgnoredWhileTypingOrRecording() {
        let h = Harness()
        h.clipboard.text = "раз"
        h.model.isRecordingHotKey = true
        h.hotKeys.press(.typeClipboard)
        #expect(h.typing.requests.isEmpty)
        h.model.isRecordingHotKey = false
        h.hotKeys.press(.typeClipboard)
        h.hotKeys.press(.typeClipboard)
        #expect(h.typing.requests.count == 1)
    }

    @Test func resendUpdatesOriginalMessage() throws {
        let h = Harness(settings: GlobalSettings(historyLimit: 1))
        h.model.setDraft("ещё раз", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        h.typing.finish()
        let original = try #require(h.messages.first)
        #expect(original.sendCount == 1)
        h.model.setDraft("черновик", for: h.chatID)

        h.model.resend(messageID: original.id, chatID: h.chatID)
        #expect(h.windows.raised.count == 2)
        #expect(h.typing.requests.map(\.text) == ["ещё раз", "ещё раз"])
        h.typing.finish()
        #expect(h.messages.map(\.id) == [original.id])
        #expect(h.messages.first?.sendCount == 2)

        h.model.resend(messageID: original.id, chatID: h.chatID)
        h.typing.finish(.stopped(typed: 2, reason: "нажатие клавиши"))
        #expect(h.messages.map(\.id) == [original.id])
        #expect(h.messages.first?.sendCount == 2)
        #expect(h.messages.first?.result == .stopped(typed: 2, reason: "нажатие клавиши"))
        // Повтор не трогает поле.
        #expect(h.model.draft(for: h.chatID) == "черновик")
    }

    @Test func resumeUsesOriginalPreparedTextAndAllowsAnotherInterruption() throws {
        let h = Harness()
        let originalSettings = ChatSettings(newline: .shiftEnter, stripIndent: true)
        h.model.updateChatSettings(originalSettings, chatID: h.chatID)
        h.model.setDraft("  A  B\r\n\tC👩‍💻", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        #expect(h.model.progress?.total == 7)
        h.typing.finish(.stopped(typed: 2, reason: "стоп"))
        let original = try #require(h.messages.first)
        #expect(original.stoppedSettings == originalSettings)
        #expect(original.stoppedLength == 7)

        h.model.updateChatSettings(ChatSettings(), chatID: h.chatID)
        h.model.setDraft("другой черновик", for: h.chatID)
        let review = try #require(h.model.resumeReview(messageID: original.id, chatID: h.chatID))
        #expect(review.text == " B\nC👩‍💻")
        #expect(h.typing.requests.count == 1)
        h.model.resume(review, text: review.text)
        let request = try #require(h.typing.requests.last)
        #expect(request.settings.newline == .shiftEnter)
        #expect(!request.settings.stripIndent)
        #expect(TypingSteps.make(request.text, request.settings) == [
            .text(" "), .text("B"), .returnKey(shift: true), .text("C"), .text("👩‍💻")
        ])
        #expect(h.model.draft(for: h.chatID) == "другой черновик")
        h.typing.finish(.stopped(typed: 1, reason: "стоп"))
        let continuation = try #require(h.messages.last)
        #expect(continuation.id != original.id)
        #expect(h.model.resumeReview(messageID: continuation.id, chatID: h.chatID)?.text == "B\nC👩‍💻")
    }

    @Test func resumeRejectsStaleWindowAndSecretMessages() throws {
        let h = Harness()
        h.model.setDraft("abc", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        h.typing.finish(.stopped(typed: 1, reason: "стоп"))
        let review = try #require(h.model.resumeReview(messageID: h.messages[0].id, chatID: h.chatID))
        var newSession = Harness.session
        newSession.window = WindowRef(pid: Harness.window.pid, token: 9)
        h.windows.open([newSession])
        h.model.resume(review, text: review.text)
        #expect(h.typing.requests.count == 1)

        h.model.setDraft("secret", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: true)
        h.typing.finish(.stopped(typed: 1, reason: "стоп"))
        let mark = try #require(h.messages.last)
        #expect(mark.text == nil)
        #expect(mark.stoppedSettings == nil)
        #expect(h.model.resumeReview(messageID: mark.id, chatID: h.chatID) == nil)
    }

    @Test func olderInterruptedMessageAllowsManualReview() throws {
        let h = Harness()
        let old = Message(date: h.date, text: "  a", length: 3, source: .field,
                          result: .stopped(typed: 2, reason: "стоп"))
        h.chats.append(old, to: h.chatID, limit: 3, now: h.date)
        h.model.updateChatSettings(ChatSettings(stripIndent: true), chatID: h.chatID)
        let review = try #require(h.model.resumeReview(messageID: old.id, chatID: h.chatID))
        #expect(review.message.stoppedSettings == nil)
        #expect(review.text.isEmpty)
        #expect(h.typing.requests.isEmpty)
        h.model.resume(review, text: "a")
        #expect(h.typing.requests.last?.text == "a")
    }

    @Test func inputHeightGrowsForNewlinesAndWrappedTextWithinLimits() {
        let empty = InputTextView.preferredHeight(text: "", width: 300)
        let two = InputTextView.preferredHeight(text: "one\ntwo", width: 300)
        let three = InputTextView.preferredHeight(text: "one\ntwo\n", width: 300)
        let eight = InputTextView.preferredHeight(text: String(repeating: "line\n", count: 7) + "line", width: 300)
        let many = InputTextView.preferredHeight(text: String(repeating: "line\n", count: 50), width: 300)
        #expect(empty == two)
        #expect(three > two)
        #expect(eight > three)
        #expect(many == eight)
        #expect(InputTextView.preferredHeight(text: String(repeating: "text ", count: 25), width: 100) > empty)
    }

    @Test func historyActions() {
        let h = Harness()
        h.model.setDraft("в поле", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        h.typing.finish()
        let id = h.messages[0].id
        h.model.insertIntoField(messageID: id, chatID: h.chatID)
        #expect(h.model.draft(for: h.chatID) == "в поле")
        h.model.deleteMessage(messageID: id, chatID: h.chatID)
        #expect(h.messages.isEmpty)
    }

    @Test func historyIsTrimmedToLimit() {
        let h = Harness(settings: GlobalSettings(historyLimit: 2))
        for text in ["1", "2", "3"] {
            h.model.setDraft(text, for: h.chatID)
            h.model.send(chatID: h.chatID, secret: false)
            h.typing.finish()
        }
        #expect(h.messages.compactMap(\.text) == ["2", "3"])
    }

    @Test func pinningChangesVisibleHistoryAndUnpinningRestoresLimit() {
        let h = Harness(settings: GlobalSettings(historyLimit: 1))
        h.model.setDraft("закрепить", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        h.typing.finish()
        let pinnedID = h.messages[0].id
        h.model.setMessagePinned(true, messageID: pinnedID, chatID: h.chatID)
        #expect(h.messages.first?.isPinned == true)

        for text in ["2", "3"] {
            h.model.setDraft(text, for: h.chatID)
            h.model.send(chatID: h.chatID, secret: false)
            h.typing.finish()
        }
        #expect(h.messages.compactMap(\.text) == ["закрепить", "3"])
        h.model.setMessagePinned(false, messageID: pinnedID, chatID: h.chatID)
        #expect(h.messages.compactMap(\.text) == ["3"])
    }

    @Test func rowsFollowWindowChanges() throws {
        let h = Harness()
        let second = SessionWindow(
            clientBundleID: Harness.client.bundleID, title: "Второй", window: TyperKit.WindowRef(pid: 42, token: 8)
        )
        h.windows.open([Harness.session, second])
        #expect(Set(h.model.rows.map(\.chat.title)) == ["Сервер", "Второй"])

        h.model.selectedChatID = try #require(h.model.rows.first { $0.session == second }).id
        h.windows.open([Harness.session])
        // Чат закрытого окна без истории удалён, выбор перешёл на оставшийся.
        #expect(h.model.rows.map(\.chat.title) == ["Сервер"])
        #expect(h.model.selectedChatID == h.model.rows[0].id)
    }

    @Test func stopFromStatusBar() {
        let h = Harness()
        h.statusBar.onStop?()
        #expect(h.typing.stopCount == 1)
    }

    @Test func progressIsShown() {
        let h = Harness()
        h.model.setDraft("абв", for: h.chatID)
        h.model.send(chatID: h.chatID, secret: false)
        h.typing.onProgress?(2, 3)
        #expect(h.model.progress == TypingProgress(typed: 2, total: 3))
        h.typing.finish()
        #expect(h.model.progress == nil)
    }

    @Test func saveSettingsReconfigures() {
        let h = Harness()
        var settings = h.model.settings
        settings.clients.append(RDPClient(bundleID: "x.y", name: "Другой", serviceWindowTitles: [], hasKeyboardModes: false))
        settings.hotKeys.typeClipboard.keyCode = 8
        h.hotKeys.errors = [.typeClipboard: "Занято"]
        h.model.saveSettings(settings)
        #expect(h.settings.settings == settings)
        #expect(h.windows.configured.last == settings.clients)
        #expect(h.hotKeys.registered.count == 2)
        #expect(h.model.hotKeyErrors[.typeClipboard] == "Занято")
    }

    @Test func clearedChatStaysUnselectedWhenSessionsRefresh() {
        let h = Harness()
        let id = h.chatID
        h.model.setDraft("черновик", for: id)
        h.model.clearChatSelection()
        h.windows.open([Harness.session])
        #expect(h.model.selectedRow == nil)
        #expect(h.model.draft(for: id) == "черновик")

        h.model.selectedChatID = id
        #expect(h.model.selectedRow?.id == id)
    }

    @Test func russianPlurals() {
        #expect(Texts.characters(1) == "1 символ")
        #expect(Texts.characters(24) == "24 символа")
        #expect(Texts.characters(11) == "11 символов")
        #expect(Texts.duration(0.2) == "~1 с")
        #expect(Texts.duration(125) == "~2 мин 5 с")
    }

    @Test func messageDateAndTimeUseTheLocalDayAndPadded24HourClock() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(secondsFromGMT: 3 * 3_600))
        let midnight = Date(timeIntervalSince1970: 21 * 3_600)

        #expect(Texts.messageDate(midnight, calendar: calendar).hasPrefix("2 января 1970"))
        #expect(Texts.messageTime(midnight, calendar: calendar) == "00:00")
        #expect(Texts.messageTime(midnight.addingTimeInterval(7 * 60), calendar: calendar) == "00:07")
        #expect(Texts.messageTime(midnight.addingTimeInterval(17 * 3_600), calendar: calendar) == "17:00")
    }
}
