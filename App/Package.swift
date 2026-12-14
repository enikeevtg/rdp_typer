// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "RDPTyper",
    platforms: [.macOS(.v26)],
    targets: [
        // Модели, контракты служб, правила чатов и хранилища. Без AppKit.
        .target(name: "TyperKit"),
        // Службы системы: набор, окна, режим клавиатуры, сочетания, строка
        // меню, разрешения, автозапуск.
        .target(name: "TyperSystem", dependencies: ["TyperKit"]),
        // Модель приложения и окна SwiftUI. Работает со службами через
        // контракты TyperKit.
        .target(name: "TyperUI", dependencies: ["TyperKit"]),
        // Точка входа: собирает службы и окна.
        .executableTarget(name: "RDPTyper", dependencies: ["TyperKit", "TyperSystem", "TyperUI"]),
        .testTarget(name: "TyperKitTests", dependencies: ["TyperKit"]),
        .testTarget(name: "TyperSystemTests", dependencies: ["TyperSystem", "TyperKit"]),
        .testTarget(name: "TyperUITests", dependencies: ["TyperUI", "TyperKit"]),
    ],
    swiftLanguageModes: [.v5]
)
