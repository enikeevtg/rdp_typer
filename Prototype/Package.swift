// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "RDPTyperProto",
    platforms: [.macOS(.v26)],
    targets: [
        // Чистая логика: раскладки Windows, Alt-коды, план набора. Без AppKit.
        .target(name: "TyperCore"),
        // Окно прототипа, отправка событий, сочетания, остановка.
        .executableTarget(name: "RDPTyperProto", dependencies: ["TyperCore"]),
        .testTarget(name: "TyperCoreTests", dependencies: ["TyperCore"]),
    ],
    swiftLanguageModes: [.v5]
)
