// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "FlashCore",
    platforms: [.macOS(.v26)],
    products: [
        .library(name: "FlashCore", targets: ["FlashCore"]),
        .library(name: "FlashTestSupport", targets: ["FlashTestSupport"]),
    ],
    targets: [
        // Built by `just xcframework` from core/flash-ffi; not committed.
        .binaryTarget(name: "CFlash", path: "Artifacts/CFlash.xcframework"),
        // A static library carries no framework flags: these are the non-system entries of
        // `--print native-static-libs` (FSEvents for the config watcher, iconv for SQLite).
        .target(
            name: "FlashCore", dependencies: ["CFlash"],
            linkerSettings: [
                .linkedFramework("CoreServices"), .linkedFramework("CoreFoundation"), .linkedLibrary("iconv"),
            ]
        ),
        .target(name: "FlashTestSupport"),
        .testTarget(name: "FlashCoreTests", dependencies: ["FlashCore", "FlashTestSupport"]),
    ]
)
