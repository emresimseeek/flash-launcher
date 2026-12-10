import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct Pack16CTests {
    @Test func constantsMatchHeader() {
        #expect(Core.Features.pack16C.rawValue == 0)
        #expect(Core.Features.pack16C.flags2 == UInt64(FLASH_CONFIG_FLAG2_PACK16_C))
        #expect(Core.Features.pack16C.flags2 == 2048)
        #expect(SearchScope.docker.rawValue == FLASH_SCOPE_DOCKER.rawValue)
        #expect(SearchScope.docker.rawValue == 58)
        #expect(SearchScope.pasteStack.rawValue == FLASH_SCOPE_PASTE_STACK.rawValue)
        #expect(SearchScope.pasteStack.rawValue == 59)
        #expect(FLASH_PLUGIN_DOCKER == 70)
        #expect(FLASH_PLUGIN_PASTE_STACK == 71)
    }

    @Test func pasteStackAndFeatureFlagGatingRoundtrip() async throws {
        let dir = testDataDirectory("pack16c-roundtrip")
        let events = EventLog()
        let core = try Core(dataDirectory: dir, features: [.pack16C]) { events.record($0) }

        try core.clipboardChanged(.text("first-entry"), sourceApp: nil)
        try core.clipboardChanged(.text("second-entry"), sourceApp: nil)
        try core.flush(timeout: .seconds(10))

        let qClip = try core.search("", scope: .clipboard)
        let bClip = try await events.block(qClip)
        try #require(bClip.count == 2)

        // Add oldest then newest to Paste Stack via Pick.action4.
        let add1 = try core.activate(queryNo: qClip, blockNo: bClip.blockNo, row: 1, pick: .action4)
        #expect(add1 == .showMessage("Added to paste stack (1 queued)"))
        let add2 = try core.activate(queryNo: qClip, blockNo: bClip.blockNo, row: 0, pick: .action4)
        #expect(add2 == .showMessage("Added to paste stack (2 queued)"))

        let qStack = try core.search("", scope: .pasteStack)
        let bStack = try await events.block(qStack)
        try #require(bStack.count == 5)
        #expect(try bStack.record(at: 0).title == "Paste Next from Stack")
        #expect(try bStack.record(at: 3).title == "first-entry")

        let popped = try core.activate(queryNo: qStack, blockNo: bStack.blockNo, row: 0, pick: .primary)
        #expect(popped == .pasteText("first-entry"))

        let offDir = testDataDirectory("pack16c-off")
        let offEvents = EventLog()
        let offCore = try Core(dataDirectory: offDir, features: []) { offEvents.record($0) }
        for scope in [SearchScope.docker, .pasteStack] {
            do {
                _ = try offCore.search("", scope: scope)
                Issue.record("expected invalidArgument when pack16C feature bit is off for \(scope)")
            } catch {
                #expect(error.kind == .invalidArgument)
            }
        }
    }
}
