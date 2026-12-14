// Глобальные настройки в JSON-файле.

import Foundation

@MainActor
public final class SettingsStore: SettingsStoring {
    public private(set) var settings: GlobalSettings
    private var file: JSONFile
    public var storageIssue: String? { file.issue }

    /// `fileURL` nil — только в памяти. Нет файла или он битый — значения
    /// по умолчанию (битый файл переименовывается в `<имя>.broken`).
    public init(fileURL: URL?) {
        var file = JSONFile(url: fileURL)
        settings = file.load(GlobalSettings.self) ?? GlobalSettings()
        self.file = file
    }

    @discardableResult
    public func update(_ settings: GlobalSettings) -> Bool {
        guard file.save(settings) else { return false }
        self.settings = settings
        return true
    }
}
