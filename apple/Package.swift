// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "Gryt",
    platforms: [.iOS(.v16), .macOS(.v14)],
    products: [.library(name: "Gryt", targets: ["Gryt"])],
    targets: [
        .binaryTarget(name: "GrytFFI", path: "build/GrytFFI.xcframework"),
        .target(
            name: "Gryt",
            dependencies: ["GrytFFI"],
            linkerSettings: ["Security", "SystemConfiguration", "AudioToolbox", "CoreAudio", "AVFoundation", "Network"].map { .linkedFramework($0) }
        ),
        .testTarget(name: "GrytTests", dependencies: ["Gryt"]),
    ]
)
