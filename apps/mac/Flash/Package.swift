// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "Flash",
    platforms: [.macOS(.v26)],
    products: [
        .executable(name: "Flash", targets: ["Flash"])
    ],
    dependencies: [
        .package(path: "../FlashCore")
    ],
    targets: [
        // Every piece of the app lives here, so the logic tests can import it; UI types are
        // `@MainActor` one by one, never by a package-wide default.
        .target(
            name: "FlashKit",
            dependencies: [.product(name: "FlashCore", package: "FlashCore")],
            resources: [
                .copy("Resources/StoreIcons")
            ],
            linkerSettings: [
                .linkedFramework("Carbon"),
                .linkedFramework("UserNotifications"),
                .linkedFramework("Translation"),
                .linkedFramework("NaturalLanguage"),
                .linkedFramework("FoundationModels"),
                .linkedFramework("SystemConfiguration"),
                .linkedFramework("IOBluetooth"),
                .linkedFramework("CoreBluetooth"),
                .linkedFramework("CoreWLAN"),
                .linkedFramework("CoreLocation"),
                .linkedFramework("Security"),
                .unsafeFlags([
                    "-Xlinker", "-delay_framework", "-Xlinker", "Vision",
                    "-Xlinker", "-delay_framework", "-Xlinker", "Contacts",
                    "-Xlinker", "-delay_framework", "-Xlinker", "EventKit",
                    "-Xlinker", "-delay_framework", "-Xlinker", "AVFAudio",
                    "-Xlinker", "-delay_framework", "-Xlinker", "AVFoundation",
                    "-Xlinker", "-delay_framework", "-Xlinker", "CoreMedia",
                    "-Xlinker", "-delay_framework", "-Xlinker", "Speech",
                ]),
            ]
        ),
        .executableTarget(name: "Flash", dependencies: ["FlashKit"]),
        .testTarget(
            name: "FlashKitTests",
            dependencies: ["FlashKit", .product(name: "FlashTestSupport", package: "FlashCore")]
        ),
        // Drives the built Flash.app as a user would, so it links neither FlashKit nor FlashCore.
        .testTarget(
            name: "FlashUITests",
            dependencies: [.product(name: "FlashTestSupport", package: "FlashCore")],
            linkerSettings: [.linkedFramework("ApplicationServices"), .linkedFramework("Carbon")]
        ),
    ],
    swiftLanguageModes: [.v6]
)
