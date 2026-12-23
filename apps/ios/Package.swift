// swift-tools-version: 5.9
import PackageDescription

// Paket scaffolding agar sumber bisa dibuka/diperiksa di Mac.
// Target app iOS sesungguhnya dibuat dari project.yml (XcodeGen).
let package = Package(
    name: "MonClawApp",
    platforms: [.iOS(.v17), .macOS(.v14)],
    targets: [
        .executableTarget(name: "MonClawApp", path: "Sources/MonClawApp")
    ]
)
