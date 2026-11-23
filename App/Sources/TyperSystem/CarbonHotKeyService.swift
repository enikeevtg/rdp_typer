// Глобальные сочетания через `RegisterEventHotKey`: перехватывается ровно
// зарегистрированная комбинация, остальные клавиши идут как обычно. Работает
// и когда Windows App на весь экран (прогон 1, проверка 4).

import Carbon.HIToolbox
import Foundation
import TyperKit

@MainActor
public final class CarbonHotKeyService: HotKeyService {
    private var refs: [EventHotKeyRef] = []
    private var actions: [UInt32: HotKeyAction] = [:]
    private var handler: ((HotKeyAction) -> Void)?
    private var eventHandler: EventHandlerRef?

    /// Подпись своих сочетаний ("RDPT").
    private static let signature = OSType(0x5244_5054)

    public init() {}

    isolated deinit {
        refs.forEach { UnregisterEventHotKey($0) }
        if let eventHandler { RemoveEventHandler(eventHandler) }
    }

    public func register(
        _ bindings: HotKeyBindings, handler: @escaping (HotKeyAction) -> Void
    ) -> [HotKeyAction: String] {
        installHandlerIfNeeded()
        refs.forEach { UnregisterEventHotKey($0) }
        refs.removeAll()
        actions.removeAll()
        self.handler = handler

        var errors: [HotKeyAction: String] = [:]
        var used: [HotKey: HotKeyAction] = [:]
        for (index, action) in HotKeyAction.allCases.enumerated() {
            let key = bindings[action]
            if used[key] != nil {
                errors[action] = "Совпадает с другим сочетанием приложения"
                continue
            }
            let id = UInt32(index + 1)
            var ref: EventHotKeyRef?
            let status = RegisterEventHotKey(
                key.keyCode, key.modifiers, EventHotKeyID(signature: Self.signature, id: id),
                GetApplicationEventTarget(), 0, &ref
            )
            if status == noErr, let ref {
                refs.append(ref)
                actions[id] = action
                used[key] = action
            } else {
                errors[action] = Self.message(status)
            }
        }
        return errors
    }

    private static func message(_ status: OSStatus) -> String {
        switch Int(status) {
        case eventHotKeyExistsErr: "Сочетание занято другим приложением"
        case eventHotKeyInvalidErr: "Недопустимое сочетание"
        default: "Не удалось зарегистрировать сочетание (ошибка \(status))"
        }
    }

    private func fire(_ id: UInt32) {
        guard let action = actions[id] else { return }
        handler?(action)
    }

    private func installHandlerIfNeeded() {
        guard eventHandler == nil else { return }
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        // Обработчик — функция C без захвата: служба передаётся через
        // userData. Ссылка без удержания: обработчик снимается в deinit.
        let me = Unmanaged.passUnretained(self).toOpaque()
        InstallEventHandler(GetApplicationEventTarget(), { _, event, userData in
            guard let event, let userData else { return OSStatus(eventNotHandledErr) }
            var hotKeyID = EventHotKeyID()
            let status = GetEventParameter(
                event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID),
                nil, MemoryLayout<EventHotKeyID>.size, nil, &hotKeyID
            )
            guard status == noErr, hotKeyID.signature == CarbonHotKeyService.signature else {
                return OSStatus(eventNotHandledErr)
            }
            let service = Unmanaged<CarbonHotKeyService>.fromOpaque(userData).takeUnretainedValue()
            let id = hotKeyID.id
            DispatchQueue.main.async {
                MainActor.assumeIsolated { service.fire(id) }
            }
            return noErr
        }, 1, &spec, me, &eventHandler)
    }
}
