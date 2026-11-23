// Глобальные настройки в JSON-файле.

import Foundation

@MainActor
public final class SettingsStore: SettingsStoring {
    public private(set) var settings: GlobalSettings
    private let fileURL: URL?

    /// `fileURL` nil — только в памяти. Нет файла или он битый — значения
    /// по умолчанию (битый файл переименовывается в `<имя>.broken`).
    public init(fileURL: URL?) {
        self.fileURL = fileURL
        if let fileURL, let loaded = JSONFile.load(GlobalSettings.self, from: fileURL) {
            settings = loaded
        } else {
            settings = GlobalSettings()
        }
    }

    public func update(_ settings: GlobalSettings) {
        self.settings = settings
        if let fileURL { JSONFile.save(settings, to: fileURL) }
    }
}
