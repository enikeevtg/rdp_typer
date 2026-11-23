// Общие обёртки над Accessibility: чтение атрибутов чужих приложений.
// Только чтение и открытые API. Пункты меню чужих приложений не нажимаем
// (никаких AXPress/AXPick/AXCancel): нажатие пункта закрытого меню Windows App
// открывает меню и оставляет клиент висеть до принудительного завершения
// (docs/prototype-checks.md, прогон 8).

import ApplicationServices

enum AX {
    /// Таймаут одного обращения к чужому приложению, с. По умолчанию — 6 с:
    /// зависший клиент на столько же подвешивал бы главный поток при каждом
    /// опросе меню и окон.
    static let messagingTimeout: Float = 1

    private nonisolated(unsafe) static var timeoutSet = false

    /// Ставит таймаут для всех обращений процесса (системный элемент задаёт
    /// общий таймаут). Вызывается с главного потока, повтор ничего не меняет.
    static func limitMessagingTimeout() {
        guard !timeoutSet else { return }
        timeoutSet = true
        AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), messagingTimeout)
    }

    static func application(_ pid: pid_t) -> AXUIElement {
        AXUIElementCreateApplication(pid)
    }

    static func attribute<T>(_ element: AXUIElement, _ name: String) -> T? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success else { return nil }
        return value as? T
    }

    /// Атрибут вместе с кодом ошибки: `.invalidUIElement` — элемента больше
    /// нет (окно закрыто), `.cannotComplete` — приложение не ответило.
    static func read<T>(_ element: AXUIElement, _ name: String) -> (value: T?, error: AXError) {
        var value: CFTypeRef?
        let error = AXUIElementCopyAttributeValue(element, name as CFString, &value)
        return (value as? T, error)
    }
}
