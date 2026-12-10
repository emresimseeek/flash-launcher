import Foundation
import Testing

@testable import FlashKit

@Suite("PluginHostCallCoordinator app bundle check")
@MainActor
struct PluginHostAppBundleTests {
    @Test func plainExecutablePathIsRefused() {
        #expect(PluginHostCallCoordinator.applicationBundleURL(for: "/bin/ls") == nil)
    }

    @Test func folderNamedLikeAnAppWithoutBundleIsRefused() throws {
        let scratch = Scratch("open-with-fake-app")
        let fake = scratch.url.appending(path: "Tool.app")
        try FileManager.default.createDirectory(at: fake, withIntermediateDirectories: true)
        #expect(PluginHostCallCoordinator.applicationBundleURL(for: fake.path(percentEncoded: false)) == nil)
    }

    @Test func unknownBundleIdentifierIsRefused() {
        #expect(PluginHostCallCoordinator.applicationBundleURL(for: "invalid.flash.no-such-app") == nil)
    }

    @Test func systemAppByBundleIdentifierAndPathResolves() {
        let byID = PluginHostCallCoordinator.applicationBundleURL(for: "com.apple.calculator")
        #expect(byID?.pathExtension == "app")
        let byPath = PluginHostCallCoordinator.applicationBundleURL(for: "/System/Applications/Calculator.app")
        #expect(byPath?.lastPathComponent == "Calculator.app")
    }
}
