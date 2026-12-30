// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "VouchLens",
    platforms: [.macOS("14.0")],
    products: [
        .executable(name: "VouchLensApp", targets: ["VouchLensApp"]),
        .executable(name: "vouchlens", targets: ["VouchLensCLI"]),
        .executable(name: "vouchlens-mcp", targets: ["VouchLensMCP"]),
        .library(name: "VTEngine", targets: ["VTEngine"])
    ],
    targets: [
        .target(
            name: "VTCore",
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: [.linkedLibrary("sqlite3")]
        ),
        .target(
            name: "VTMedia",
            dependencies: ["VTCore"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .target(
            name: "VTInfer",
            dependencies: ["VTCore"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .target(
            name: "VTMCP",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .target(
            name: "VTEngine",
            dependencies: ["VTCore", "VTMedia", "VTInfer", "VTMCP"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .target(
            name: "VTUI",
            dependencies: ["VTCore", "VTMedia", "VTInfer", "VTEngine", "VTMCP"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .executableTarget(
            name: "VouchLensApp",
            dependencies: ["VTUI", "VTCore", "VTMedia", "VTInfer", "VTEngine"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .executableTarget(
            name: "VouchLensCLI",
            dependencies: ["VTCore", "VTMedia", "VTInfer", "VTEngine"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .executableTarget(
            name: "VouchLensMCP",
            dependencies: ["VTCore", "VTMCP"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .testTarget(
            name: "VTEngineTests",
            dependencies: ["VTEngine", "VTInfer", "VTCore", "VTMCP"],
            swiftSettings: [.swiftLanguageMode(.v5)]
        )
    ]
)