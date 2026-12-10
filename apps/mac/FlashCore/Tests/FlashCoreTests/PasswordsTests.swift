import Foundation
import Testing

@testable import FlashCore

@Suite("Passwords bridge")
struct PasswordsBridgeTests {
    @Test func secretBufferWipesAndRedactsDescription() {
        let buffer = SecretBuffer(utf8: "top-secret-canary")
        #expect(buffer.description == "***")
        #expect(buffer.debugDescription == "***")
        #expect(!buffer.isEmpty)
        let zeroed = buffer.wipeInPlaceForTesting()
        #expect(zeroed.allSatisfy { $0 == 0 })
        buffer.wipe()
        #expect(buffer.isEmpty)
    }

    @Test func passwordCallsRequireFeatureBits() throws {
        let dir = Scratch("swift_passwords_no_bits")
        let core = try Core(dataDirectory: dir.url) { _ in }
        #expect(throws: FlashError.self) { _ = try core.fetchSecret(arg: "1") }
        #expect(throws: FlashError.self) { _ = try core.unlockPasswords(SecretBuffer(utf8: "pw")) }
        #expect(throws: FlashError.self) { try core.lockPasswords() }
        #expect(throws: FlashError.self) { try core.expirePasswords() }
    }
}
