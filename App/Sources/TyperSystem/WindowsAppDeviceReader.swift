import ApplicationServices
import Foundation

enum SavedDeviceError: LocalizedError {
    case activationFailed, centerUnavailable, devicesUnavailable, deviceUnavailable(String), ambiguousDevice(String), focusFailed

    var errorDescription: String? {
        switch self {
        case .activationFailed:
            "Не удалось активировать Windows App."
        case .centerUnavailable:
            "Не удалось открыть Connection Center в Windows App."
        case .devicesUnavailable:
            "Не удалось открыть вкладку Devices в Windows App."
        case .deviceUnavailable(let name):
            "Устройство «\(name)» недоступно. Проверьте точное имя, очистите поиск и покажите устройство в списке Devices."
        case .ambiguousDevice(let name):
            "Найдено несколько устройств «\(name)». Задайте им уникальные имена в Windows App."
        case .focusFailed:
            "Connection Center потерял фокус. Повторите подключение."
        }
    }
}

/// Читает элементы локального Connection Center. Пароли Windows App остаются в клиенте.
enum WindowsAppDeviceReader {
    static let centerMenuTitles: Set<String> = ["Connection Center", "Центр подключений"]
    private static let centerWindowTitles = centerMenuTitles.union(["Windows App"])
    private static let devicesTabNames: Set<String> = ["Devices", "Устройства"]
    private static let navigationNames = devicesTabNames.union(["Favorites", "Apps", "Избранное", "Приложения"])

    struct Item {
        let name: String
        let element: AXUIElement
        let enabled: Bool
    }

    static func isConnectionCenter(_ element: AXUIElement) -> Bool {
        if centerWindowTitles.contains(AX.attribute(element, kAXTitleAttribute) ?? "") { return true }
        // В некоторых версиях заголовок окна меняется при выборе вкладки.
        return descendants(of: element).contains(where: isDevicesTab)
    }

    static func devicesTab(in center: AXUIElement) throws -> AXUIElement? {
        let tabs = descendants(of: center).filter(isDevicesTab)
        guard tabs.count <= 1 else { throw SavedDeviceError.devicesUnavailable }
        return tabs.first
    }

    /// В Windows App 11.3 кнопка в боковой навигации находится внутри AXCell/AXRow.
    /// Выбранность и возможность выбора задаёт строка таблицы, а не сама кнопка.
    static func selectDevicesTab(_ tab: AXUIElement) throws {
        let elements = tabAndNavigationRow(tab)
        if elements.contains(where: { AX.attribute($0, kAXSelectedAttribute) == true }) { return }
        if supportsPress(tab), AX.attribute(tab, kAXEnabledAttribute) != false {
            let result = AXUIElementPerformAction(tab, kAXPressAction as CFString)
            guard result == .success || result == .cannotComplete else { throw SavedDeviceError.devicesUnavailable }
            return
        }
        for element in elements {
            var settable: DarwinBoolean = false
            if AXUIElementIsAttributeSettable(element, kAXSelectedAttribute as CFString, &settable) == .success,
               settable.boolValue, AXUIElementSetAttributeValue(element, kAXSelectedAttribute as CFString, kCFBooleanTrue) == .success {
                return
            }
        }
        if let row = elements.last, AX.attribute(row, kAXRoleAttribute) == kAXRowRole,
           let table: AXUIElement = AX.attribute(row, kAXParentAttribute), AX.attribute(table, kAXRoleAttribute) == kAXTableRole {
            var settable: DarwinBoolean = false
            if AXUIElementIsAttributeSettable(table, kAXSelectedRowsAttribute as CFString, &settable) == .success,
               settable.boolValue, AXUIElementSetAttributeValue(table, kAXSelectedRowsAttribute as CFString, [row] as CFArray) == .success {
                return
            }
        }
        throw SavedDeviceError.devicesUnavailable
    }

    static func isDevicesTabSelected(_ tab: AXUIElement) -> Bool? {
        let selection: [Bool] = tabAndNavigationRow(tab).compactMap { AX.attribute($0, kAXSelectedAttribute) }
        return selection.isEmpty ? nil : selection.contains(true)
    }

    private static func tabAndNavigationRow(_ tab: AXUIElement) -> [AXUIElement] {
        var elements = [tab]
        if let cell: AXUIElement = AX.attribute(tab, kAXParentAttribute), AX.attribute(cell, kAXRoleAttribute) == kAXCellRole {
            elements.append(cell)
            if let row: AXUIElement = AX.attribute(cell, kAXParentAttribute), AX.attribute(row, kAXRoleAttribute) == kAXRowRole {
                elements.append(row)
            }
        }
        return elements
    }

    static func device(named name: String, in center: AXUIElement, excluding tab: AXUIElement) throws -> AXUIElement? {
        let items: [Item] = descendants(of: center).compactMap { element in
            guard !CFEqual(element, tab), let description: String = AX.attribute(element, kAXDescriptionAttribute),
                  description == name, !isNavigationButton(element, description: description), supportsPress(element) else { return nil }
            return Item(name: description, element: element, enabled: AX.attribute(element, kAXEnabledAttribute) != false)
        }
        return try uniqueDevice(named: name, in: items)
    }

    static func uniqueDevice(named name: String, in items: [Item]) throws -> AXUIElement? {
        let matches = items.filter { $0.name == name }
        guard matches.count <= 1 else { throw SavedDeviceError.ambiguousDevice(name) }
        guard let item = matches.first, item.enabled else { return nil }
        return item.element
    }

    private static func isNavigationButton(_ element: AXUIElement, description: String) -> Bool {
        navigationNames.contains(description) && AX.attribute(element, kAXRoleAttribute) == kAXButtonRole
    }

    private static func isDevicesTab(_ element: AXUIElement) -> Bool {
        AX.attribute(element, kAXRoleAttribute) == kAXButtonRole
            && devicesTabNames.contains(AX.attribute(element, kAXDescriptionAttribute) ?? "")
    }

    static func supportsPress(_ element: AXUIElement) -> Bool {
        var actions: CFArray?
        guard AXUIElementCopyActionNames(element, &actions) == .success,
              let names = actions as? [String] else { return false }
        return names.contains(kAXPressAction)
    }

    private static func descendants(of root: AXUIElement) -> [AXUIElement] {
        var pending: [(AXUIElement, Int)] = [(root, 0)]
        var result: [AXUIElement] = []
        while let (element, depth) = pending.popLast() {
            result.append(element)
            if depth < 16, let children: [AXUIElement] = AX.attribute(element, kAXChildrenAttribute) {
                pending.append(contentsOf: children.map { ($0, depth + 1) })
            }
        }
        return result
    }
}
