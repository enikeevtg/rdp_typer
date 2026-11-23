// Разрешения: «Универсальный доступ» (набор, окна, меню клиента) и
// «Мониторинг ввода» (остановка по физическому вводу). Часть разрешений
// начинает действовать только после перезапуска приложения.

import AppKit
import ApplicationServices
import CoreGraphics
import TyperKit

@MainActor
public final class SystemPermissions: PermissionsService {
    public private(set) var state: PermissionState
    public var onChange: (() -> Void)?

    private var timer: Timer?

    public init() {
        state = Self.current()
        // Системные настройки об изменении не сообщают — проверяем сами.
        timer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.update() }
        }
    }

    public func request() {
        _ = CGRequestPostEventAccess()
        _ = CGRequestListenEventAccess()
        _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
        update()
    }

    /// Раздел «Универсальный доступ»; если он уже выдан, а нет только
    /// «Мониторинга ввода» — сразу этот раздел.
    public func openSystemSettings() {
        let pane = state.accessibility && !state.inputMonitoring ? "Privacy_ListenEvent" : "Privacy_Accessibility"
        guard let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)") else { return }
        NSWorkspace.shared.open(url)
    }

    private func update() {
        let now = Self.current()
        guard now != state else { return }
        state = now
        onChange?()
    }

    private static func current() -> PermissionState {
        PermissionState(
            accessibility: AXIsProcessTrusted() && CGPreflightPostEventAccess(),
            inputMonitoring: CGPreflightListenEventAccess()
        )
    }
}
