// Раскладка клавиатуры Mac: текущая (EN/RU) и переключение на следующую.
// Раскладку Windows внутри окна RDP узнать нельзя — Windows App обычно
// подхватывает раскладку Mac при входе в окно.

import AppKit
import Carbon.HIToolbox
import Observation

@MainActor
@Observable
final class InputSourceMonitor {
    private(set) var label = "??"
    @ObservationIgnored private var observer: NSObjectProtocol?

    init() {
        refresh()
        observer = DistributedNotificationCenter.default().addObserver(
            forName: Notification.Name(kTISNotifySelectedKeyboardInputSourceChanged as String),
            object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.refresh() }
        }
    }

    deinit {
        if let observer { DistributedNotificationCenter.default().removeObserver(observer) }
    }

    func refresh() {
        label = Self.shortName(TISCopyCurrentKeyboardInputSource().takeRetainedValue())
    }

    /// Следующая из включённых раскладок.
    func selectNext() {
        let filter = [
            kTISPropertyInputSourceCategory as String: kTISCategoryKeyboardInputSource as String,
            kTISPropertyInputSourceIsSelectCapable as String: true,
        ] as CFDictionary
        guard let list = TISCreateInputSourceList(filter, false)?.takeRetainedValue() as? [TISInputSource],
              list.count > 1 else { return }
        let current = Self.id(TISCopyCurrentKeyboardInputSource().takeRetainedValue())
        let index = list.firstIndex { Self.id($0) == current } ?? -1
        TISSelectInputSource(list[(index + 1) % list.count])
        refresh()
    }

    private static func id(_ source: TISInputSource) -> String {
        property(source, kTISPropertyInputSourceID) as? String ?? ""
    }

    private static func shortName(_ source: TISInputSource) -> String {
        let languages = property(source, kTISPropertyInputSourceLanguages) as? [String]
        return (languages?.first ?? "??").prefix(2).uppercased()
    }

    private static func property(_ source: TISInputSource, _ key: CFString) -> AnyObject? {
        TISGetInputSourceProperty(source, key).map { Unmanaged<AnyObject>.fromOpaque($0).takeUnretainedValue() }
    }
}
