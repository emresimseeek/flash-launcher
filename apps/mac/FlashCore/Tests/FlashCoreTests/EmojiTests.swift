import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct EmojiTests {
    @Test func constantsMatchHeader() {
        #expect(Core.Features.emoji.rawValue == 0)
        #expect(Core.Features.emoji.flags2 == UInt64(FLASH_CONFIG_FLAG2_EMOJI))
        #expect(Core.Features.emoji.flags2 == 8)
        #expect(SearchScope.emoji.rawValue == FLASH_SCOPE_EMOJI.rawValue)
        #expect(SearchScope.emoji.rawValue == 46)
        #expect(FLASH_RECORD_KIND_EMOJI.rawValue == 47)
        #expect(FLASH_PLUGIN_EMOJI == 58)
    }

    @Test func searchActivateSkinToneAndFeatureFlag() async throws {
        let dir = testDataDirectory("emoji-roundtrip")
        let events = EventLog()
        let core = try Core(dataDirectory: dir, features: [.emoji]) { events.record($0) }

        let qTr = try core.search("ates", scope: .emoji)
        let bTr = try await events.block(qTr)
        try #require(bTr.count > 0)
        let r0 = try bTr.record(at: 0)
        #expect(r0.title == "🔥")
        #expect(r0.subtitle == "fire")
        #expect(try core.activate(queryNo: qTr, blockNo: bTr.blockNo, row: 0, pick: .primary) == .pasteText("🔥"))
        #expect(try core.activate(queryNo: qTr, blockNo: bTr.blockNo, row: 0, pick: .alternate) == .copyText("🔥"))
        #expect(try core.activate(queryNo: qTr, blockNo: bTr.blockNo, row: 0, pick: .action3) == .copyText("fire"))

        let qFood = try core.search("", scope: .emoji, tag: "food")
        let bFood = try await events.block(qFood)
        try #require(bFood.count > 0)
        #expect(try bFood.record(at: 0).accessory == "Food & Drink")

        try core.setSetting("emoji.skin_tone", "\"medium_dark\"")
        let qWave = try core.search("waving hand", scope: .emoji)
        let bWave = try await events.block(qWave)
        try #require(bWave.count > 0)
        #expect(try bWave.record(at: 0).title == "👋🏾")

        let offDir = testDataDirectory("emoji-off")
        let offEvents = EventLog()
        let offCore = try Core(dataDirectory: offDir, features: []) { offEvents.record($0) }
        do {
            _ = try offCore.search("fire", scope: .emoji)
            Issue.record("expected invalidArgument when emoji feature bit is off")
        } catch {
            #expect(error.kind == .invalidArgument)
        }
    }
}
