// swift-tools-version: 5.9
// Platform-independent pieces of the phone client: the pairing payload, certificate
// pinning, the desktop API client and the paired-desktop record. Kept as a package so
// `swift test` can run it without building the app.
import PackageDescription

let package = Package(
    name: "BridgeKit",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [.library(name: "BridgeKit", targets: ["BridgeKit"])],
    targets: [
        .target(name: "BridgeKit"),
        .testTarget(name: "BridgeKitTests", dependencies: ["BridgeKit"]),
    ]
)
