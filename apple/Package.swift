// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "Gryt",
    platforms: [.iOS(.v16), .macOS(.v14)],
    products: [.library(name: "Gryt", targets: ["Gryt"]), .library(name: "GrytScreen", targets: ["GrytScreen"])],
    targets: [
        .binaryTarget(name: "GrytFFI", path: "build/GrytFFI.xcframework"),
        .target(
            name: "Gryt",
            dependencies: ["GrytFFI"],
            linkerSettings: ["Security", "SystemConfiguration", "AudioToolbox", "CoreAudio", "AVFoundation", "Network"].map { .linkedFramework($0) }
        ),
        .target(name: "GrytScreen"),
        .testTarget(name: "GrytTests", dependencies: ["Gryt"]),
        .testTarget(name: "GrytScreenTests", dependencies: ["GrytScreen"]),
    ]
)
