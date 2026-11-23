// Общее для хранилищ: JSON с датами ISO 8601, атомарная запись, битый файл.

import Foundation

enum JSONFile {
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

    /// Читает файл. Нет файла или он не читается — nil. Файл есть, но не
    /// разбирается — переименовывает его в `<имя>.broken` и тоже nil.
    static func load<T: Decodable>(_ type: T.Type, from url: URL) -> T? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        do {
            return try makeDecoder().decode(type, from: data)
        } catch {
            moveAside(url)
            return nil
        }
    }

    static func moveAside(_ url: URL) {
        let fm = FileManager.default
        let broken = url.deletingLastPathComponent().appendingPathComponent(url.lastPathComponent + ".broken")
        try? fm.removeItem(at: broken)
        try? fm.moveItem(at: url, to: broken)
    }

    static func save<T: Encodable>(_ value: T, to url: URL) {
        guard let data = try? makeEncoder().encode(value) else { return }
        try? FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: url, options: .atomic)
    }
}
