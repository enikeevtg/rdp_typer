// Общее для хранилищ: JSON с датами ISO 8601, атомарная запись, битый файл.

import Foundation

struct JSONFile {
    let url: URL?
    private var readIssue: Issue?
    private var writeIssue: Issue?

    init(url: URL?) { self.url = url }

    var issue: String? { (writeIssue ?? readIssue)?.localizedDescription }

    private enum Issue: LocalizedError {
        case recovered(URL)
        case read(URL, Error)
        case write(URL, Error)

        var errorDescription: String? {
            switch self {
            case .recovered(let backup):
                "Повреждённый файл сохранён как «\(backup.lastPathComponent)»."
            case .read(let url, let error):
                "Не удалось прочитать «\(url.lastPathComponent)». После устранения ошибки перезапустите приложение. \(error.localizedDescription)"
            case .write(let url, let error):
                "Не удалось сохранить «\(url.lastPathComponent)». \(error.localizedDescription)"
            }
        }
    }

    static func makeEncoder() -> JSONEncoder {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .custom { date, encoder in
            var container = encoder.singleValueContainer()
            try container.encode(date.formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true)))
        }
        return encoder
    }

    static func makeDecoder() -> JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .custom { decoder in
            let string = try decoder.singleValueContainer().decode(String.self)
            // С долями секунды (как пишем сами) и без них (правка руками).
            if let date = try? Date(string, strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)) {
                return date
            }
            return try Date(string, strategy: Date.ISO8601FormatStyle())
        }
        return decoder
    }

    mutating func load<T: Decodable>(_ type: T.Type) -> T? {
        guard let url else { return nil }
        let data: Data
        do {
            data = try Data(contentsOf: url)
        } catch let error as CocoaError where error.code == .fileReadNoSuchFile || error.code == .fileNoSuchFile {
            return nil
        } catch {
            readIssue = .read(url, error)
            return nil
        }
        do {
            return try Self.makeDecoder().decode(type, from: data)
        } catch {
            do {
                readIssue = .recovered(try Self.moveAside(url))
            } catch {
                readIssue = .read(url, error)
            }
            return nil
        }
    }

    private static func moveAside(_ url: URL) throws -> URL {
        let fm = FileManager.default
        let directory = url.deletingLastPathComponent()
        let broken = directory.appendingPathComponent(url.lastPathComponent + ".broken")
        do {
            try fm.moveItem(at: url, to: broken)
            return broken
        } catch let error as CocoaError where error.code == .fileWriteFileExists {
            let unique = directory.appendingPathComponent(url.lastPathComponent + ".\(UUID().uuidString).broken")
            try fm.moveItem(at: url, to: unique)
            return unique
        }
    }

    mutating func save<T: Encodable>(_ value: T) -> Bool {
        guard let url else { return true }
        if case .read = readIssue { return false }
        do {
            try Self.write(value, to: url)
            writeIssue = nil
            return true
        } catch {
            writeIssue = .write(url, error)
            return false
        }
    }

    static func write<T: Encodable>(_ value: T, to url: URL) throws {
        let data = try makeEncoder().encode(value)
        try FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: url, options: .atomic)
    }
}
