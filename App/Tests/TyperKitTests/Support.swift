import Foundation

@testable import TyperKit

let appA = "com.example.rdp-a"
let appB = "com.example.rdp-b"

/// Секунды от фиксированной точки отсчёта (целые — даты переживают JSON без потерь).
func t(_ seconds: Double = 0) -> Date { Date(timeIntervalSince1970: 1_700_000_000 + seconds) }

func day(_ days: Double) -> Double { days * 86_400 }

func win(_ token: Int) -> WindowRef { WindowRef(pid: 100, token: token) }

func session(_ title: String, _ token: Int?, client: String = appA) -> SessionWindow {
    SessionWindow(clientBundleID: client, title: title, window: token.map(win))
}

func message(_ text: String? = "текст", at date: Date = t()) -> Message {
    Message(date: date, text: text, length: text?.count ?? 5, source: .field, result: .finished)
}

func tempFile(_ name: String = "chats.json") -> URL {
    let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
    try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir.appendingPathComponent(name)
}

let defaults = GlobalSettings()
