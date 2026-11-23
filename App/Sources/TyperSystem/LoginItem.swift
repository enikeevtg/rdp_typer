// Автозапуск при входе в систему: само приложение как элемент входа.

import ServiceManagement
import TyperKit

@MainActor
public final class LoginItem: LoginItemService {
    public init() {}

    /// `.requiresApproval` (пользователь выключил в «Объектах входа») — не
    /// включён.
    public var isEnabled: Bool { SMAppService.mainApp.status == .enabled }

    public func setEnabled(_ enabled: Bool) throws {
        let service = SMAppService.mainApp
        if enabled {
            guard service.status != .enabled else { return }
            try service.register()
        } else {
            guard service.status == .enabled || service.status == .requiresApproval else { return }
            try service.unregister()
        }
    }
}
