// Где приложение хранит свои файлы.

import Foundation

public enum StoragePaths {
    public static let chatsFileName = "chats.json"
    public static let settingsFileName = "settings.json"
    public static let credentialsFileName = "credentials.json"

    /// `~/Library/Application Support/RDP Typer/`; папка создаётся при необходимости.
    public static func defaultDirectory() -> URL {
        let fm = FileManager.default
        let base =
            (try? fm.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true))
            ?? fm.homeDirectoryForCurrentUser.appendingPathComponent("Library/Application Support", isDirectory: true)
        let directory = base.appendingPathComponent("RDP Typer", isDirectory: true)
        try? fm.createDirectory(at: directory, withIntermediateDirectories: true)
        return directory
    }

    public static func chatsFile(in directory: URL = defaultDirectory()) -> URL {
        directory.appendingPathComponent(chatsFileName)
    }

    public static func settingsFile(in directory: URL = defaultDirectory()) -> URL {
        directory.appendingPathComponent(settingsFileName)
    }
}
