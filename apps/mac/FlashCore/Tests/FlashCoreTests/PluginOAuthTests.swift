import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite("Plugin OAuth Wrapper")
struct PluginOAuthTests {
    @Test func layoutAndConstantsMatchNative() throws {
        #expect(MemoryLayout<FlashOAuthGrantRecord>.size == 80)
        #expect(Core.Features.pluginOAuth.rawValue == UInt64(FLASH_CONFIG_FLAG_PLUGIN_OAUTH))
        #expect(OAuthState(wireValue: 0) == .signedOut)
        #expect(OAuthState(wireValue: 6) == .signingOut)
        #expect(OAuthState(wireValue: 999) == .signedOut)
        #expect(OAuthReason(wireValue: 0) == .none)
        #expect(OAuthReason(wireValue: 18) == .adminConsent)
        #expect(OAuthReason(wireValue: 999) == .server)
        #expect(ReviewPart.signIn.rawValue == 21)
        #expect(ReviewPart.measure.rawValue == 22)
    }

    @Test func pluginOAuthGetReturnsNotFoundForUnknownPlugin() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-oauth-wrapper-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let core = try Core(dataDirectory: dir, features: [.pluginOAuth]) { _ in }
        do {
            _ = try core.pluginOAuth(plugin: "acme/missing")
            Issue.record("expected notFound")
        } catch {
            #expect(error.kind == .notFound)
        }
    }
}
