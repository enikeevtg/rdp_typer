import Foundation
import Testing

@testable import TyperKit

@MainActor
struct SettingsStoreTests {
    @Test func defaultsWhenNoFile() {
        #expect(SettingsStore(fileURL: tempFile("settings.json")).settings == GlobalSettings())
        #expect(SettingsStore(fileURL: nil).settings == GlobalSettings())
    }

    @Test func updateIsSavedAndLoaded() {
        let url = tempFile("settings.json")
        let store = SettingsStore(fileURL: url)
        var changed = GlobalSettings()
        changed.historyLimit = 25
        changed.inactiveChatDays = 7
        changed.launchAtLogin = false
        changed.credentialAuthentication.afterOpening = false
        changed.credentialAuthentication.afterInactivity = true
        changed.credentialAuthentication.mode = .always
        changed.defaultChatSettings = ChatSettings(newline: .shiftEnter, stripIndent: true, delayMs: 10, holdMs: 5)
        changed.hotKeys.typeClipboard = HotKey(keyCode: 0, modifiers: HotKey.command)
        changed.clients.append(RDPClient(bundleID: "x.y", name: "Икс", serviceWindowTitles: ["Меню"], hasKeyboardModes: false))
        store.update(changed)
        #expect(store.settings == changed)
        #expect(SettingsStore(fileURL: url).settings == changed)
    }

    @Test func authenticationSettingsWithoutInactivityKeepExistingChoices() throws {
        let data = Data("""
            {"credentialAuthentication":{"afterOpening":false,"afterSystemUnlock":true,"mode":"never"}}
            """.utf8)
        let settings = try JSONFile.makeDecoder().decode(GlobalSettings.self, from: data).credentialAuthentication
        #expect(!settings.afterOpening)
        #expect(settings.afterSystemUnlock)
        #expect(!settings.afterInactivity)
        #expect(settings.mode == .never)
    }

    @Test func brokenFileGivesDefaultsAndIsMovedAside() throws {
        let url = tempFile("settings.json")
        try "}{".write(to: url, atomically: true, encoding: .utf8)
        let store = SettingsStore(fileURL: url)
        #expect(store.settings == GlobalSettings())
        let broken = url.deletingLastPathComponent().appendingPathComponent("settings.json.broken")
        #expect(FileManager.default.fileExists(atPath: broken.path))
        store.update(GlobalSettings())
        #expect(SettingsStore(fileURL: url).settings == GlobalSettings())
    }

    @Test func missingKeysTakeDefaults() throws {
        let json = #"""
            {"historyLimit": 40,
             "defaultChatSettings": {"delayMs": 3},
             "hotKeys": {"typeClipboard": {"keyCode": 1, "modifiers": 256}},
             "clients": [{"bundleID": "com.microsoft.rdc.macos", "name": "Windows App"},
                         {"bundleID": "other", "name": "Other", "serviceWindowTitles": ["Hub"]}]}
            """#
        let url = tempFile("settings.json")
        try json.write(to: url, atomically: true, encoding: .utf8)
        let s = SettingsStore(fileURL: url).settings
        let d = GlobalSettings()
        #expect(s.historyLimit == 40)
        #expect(s.confirmThreshold == d.confirmThreshold)
        #expect(s.inactiveChatDays == d.inactiveChatDays)
        #expect(s.switchKeyboardMode == d.switchKeyboardMode)
        #expect(s.launchAtLogin == d.launchAtLogin)
        #expect(s.defaultChatSettings == ChatSettings(newline: .enter, stripIndent: false, delayMs: 3, holdMs: 1))
        #expect(s.hotKeys.typeClipboard == HotKey(keyCode: 1, modifiers: 256))
        #expect(s.hotKeys.typeClipboardSecret == d.hotKeys.typeClipboardSecret)
        #expect(s.clients.count == 2)
        #expect(s.clients[0].serviceWindowTitles.isEmpty)
        #expect(s.clients[0].hasKeyboardModes)
        #expect(s.clients[1].serviceWindowTitles == ["Hub"])
        #expect(!s.clients[1].hasKeyboardModes)
    }

    @Test func emptyObjectGivesDefaults() throws {
        let decoded = try JSONFile.makeDecoder().decode(GlobalSettings.self, from: Data("{}".utf8))
        #expect(decoded == GlobalSettings())
    }

    @Test func encodingStaysSynthesized() throws {
        let data = try JSONFile.makeEncoder().encode(GlobalSettings())
        let object = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        for key in ["clients", "defaultChatSettings", "hotKeys", "switchKeyboardMode", "historyLimit",
                    "confirmThreshold", "inactiveChatDays", "launchAtLogin"] {
            #expect(object[key] != nil)
        }
    }

    @Test func storagePaths() {
        let dir = URL(fileURLWithPath: "/tmp/x")
        #expect(StoragePaths.chatsFile(in: dir).lastPathComponent == "chats.json")
        #expect(StoragePaths.settingsFile(in: dir).lastPathComponent == "settings.json")
        #expect(StoragePaths.defaultDirectory().path.hasSuffix("Application Support/RDP Typer"))
    }
}
