// swift-tools-version: 5.9
import PackageDescription

// Paket scaffolding agar sumber bisa dibuka/diperiksa di Mac.
// Target app iOS sesungguhnya dibuat dari project.yml (XcodeGen).
// MonClawProtocol (Foundation saja) terpisah agar `swift test`
// menguji logika protokol tanpa SwiftUI.
let package = Package(
    name: "MonClawApp",
    platforms: [.iOS(.v17), .macOS(.v14)],
    targets: [
        .target(name: "MonClawProtocol", path: "Sources/MonClawProtocol"),
        .executableTarget(
            name: "MonClawApp",
            dependencies: ["MonClawProtocol"],
            path: "Sources/MonClawApp"),
        .testTarget(
            name: "MonClawProtocolTests",
            dependencies: ["MonClawProtocol"],
            path: "Tests/MonClawProtocolTests"),
    ]
)
