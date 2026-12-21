import ApplicationServices
import Foundation
import Testing
import TyperKit
@testable import TyperSystem

struct WindowMenuReaderTests {
    @Test func savedDeviceSelectionRequiresExactUniqueEnabledName() throws {
        let target = AXUIElementCreateApplication(42)
        let other = AXUIElementCreateApplication(43)
        let items: [WindowsAppDeviceReader.Item] = [
            .init(name: "Server 2", element: other, enabled: true),
            .init(name: "Server", element: target, enabled: true)
        ]
        let selection = try WindowsAppDeviceReader.uniqueDevice(named: "Server", in: items)
        let found = try #require(selection)
        #expect(CFEqual(found, target))
        #expect(try WindowsAppDeviceReader.uniqueDevice(named: "Serv", in: items) == nil)
        #expect(try WindowsAppDeviceReader.uniqueDevice(named: "Server", in: [.init(name: "Server", element: target, enabled: false)]) == nil)
        #expect(throws: SavedDeviceError.self) {
            try WindowsAppDeviceReader.uniqueDevice(named: "Server", in: items + [.init(name: "Server", element: other, enabled: false)])
        }
    }

    private func items(_ titles: [String]) -> [WindowMenuReader.Item] {
        titles.map { .init(title: $0, enabled: true, element: AXUIElementCreateSystemWide()) }
    }

    @Test func selectsOnlyTheExactTitleInTheWindowSection() throws {
        let menu = items(["Close", "", "Connection Center", "Server 2", "Server", "", "Settings"])
        let item = try WindowMenuReader.uniqueItem(titled: "Server", in: menu, client: .windowsApp)
        #expect(item.title == "Server")
        for title in ["Serv", "Close", "Connection Center", "Settings"] {
            #expect(throws: WindowLookupError.unavailable) {
                try WindowMenuReader.uniqueItem(titled: title, in: menu, client: .windowsApp)
            }
        }
    }

    @Test func duplicateSessionTitlesAreAmbiguousEvenIfOneEntryIsDisabled() {
        var menu = items(["Connection Center", "Server", "Server"])
        menu[1].enabled = false
        #expect(throws: WindowLookupError.ambiguous) {
            try WindowMenuReader.uniqueItem(titled: "Server", in: menu, client: .windowsApp)
        }
    }

    @Test @MainActor func reconnectRebindsChatWhileOldWindowIsStillCached() throws {
        let store = ChatStore(fileURL: nil)
        let client = RDPClient.windowsApp.bundleID
        let old = SessionWindow(clientBundleID: client, title: "Server", window: WindowRef(pid: 100, token: 1))
        let new = SessionWindow(clientBundleID: client, title: "Server", window: WindowRef(pid: 100, token: 2))
        let now = Date(timeIntervalSince1970: 1_700_000_000)
        let settings = GlobalSettings()
        let titles = [old.title]
        store.sync(sessions: [old], settings: settings, now: now)
        let id = try #require(store.rows.first?.id)
        let message = Message(date: now, text: "Hello", length: 5, source: .field, result: .finished)
        store.append(message, to: id, limit: 11, now: now)
        let chatSettings = ChatSettings(newline: .shiftEnter, delayMs: 5)
        store.updateSettings(chatSettings, chatID: id)
        store.setPinned(true, chatID: id)

        for known in [[old, new], [new]] {
            let sessions = WindowMenuReader.sessions(titled: titles, clientBundleID: client, known: known)
            store.sync(sessions: sessions, settings: settings, now: now)
            #expect(store.rows.map(\.id) == [id])
            let rebound = try #require(store.row(for: new))
            #expect(rebound.id == id)
            #expect(rebound.session?.window == new.window)
            #expect(rebound.chat.messages == [message])
            #expect(rebound.chat.settings == chatSettings)
            #expect(rebound.chat.pinned)
        }
    }

    @Test func retainsBothKnownWindowsWhenTheMenuListsBoth() {
        let client = RDPClient.windowsApp.bundleID
        let windows = [1, 2].map {
            SessionWindow(clientBundleID: client, title: "Server", window: WindowRef(pid: 100, token: $0))
        }
        let sessions = WindowMenuReader.sessions(titled: ["Server", "Server"], clientBundleID: client, known: windows)
        #expect(sessions == windows)
    }

    @Test func commandSectionCannotBeUsedAsAWindowListForNavigation() {
        #expect(throws: WindowLookupError.unavailable) {
            try WindowMenuReader.uniqueItem(titled: "Close", in: items(["Minimize", "Close"]), client: .windowsApp)
        }
    }
}
