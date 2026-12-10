import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct SmallWinsTests {
    @Test func constantsMatchHeader() {
        #expect(Core.Features.smallWins.rawValue == 0)
        #expect(Core.Features.smallWins.flags2 == UInt64(FLASH_CONFIG_FLAG2_SMALL_WINS))
        #expect(Core.Features.smallWins.flags2 == 16)
        #expect(SearchScope.downloads.rawValue == FLASH_SCOPE_DOWNLOADS.rawValue)
        #expect(SearchScope.downloads.rawValue == 47)
        #expect(SearchScope.recentFiles.rawValue == FLASH_SCOPE_RECENT_FILES.rawValue)
        #expect(SearchScope.recentFiles.rawValue == 48)
        #expect(FLASH_RECORD_KIND_BANG.rawValue == 48)
        #expect(FLASH_PLUGIN_BANGS == 59)
        #expect(FLASH_PLUGIN_RECENT_FILES == 60)
        #expect(FLASH_ACTION_KIND_CLEAN_KEYBOARD.rawValue == 75)
    }

    @Test func bangsQuicklinkOverrideCleanKeyboardAndFeatureFlag() async throws {
        let dir = testDataDirectory("small-wins-roundtrip")
        let events = EventLog()
        let core = try Core(dataDirectory: dir, features: [.smallWins]) { events.record($0) }

        let qGh = try core.search("!gh rustlings", scope: .root)
        let bGh = try await events.block(qGh)
        try #require(bGh.count > 0)
        let r0 = try bGh.record(at: 0)
        #expect(r0.kind == FLASH_RECORD_KIND_BANG.rawValue)
        #expect(r0.accessory == "!gh")
        #expect(
            try core.activate(queryNo: qGh, blockNo: bGh.blockNo, row: 0, pick: .primary)
                == .openURL(
                    "https://github.com/search?q=rustlings"))

        let qSuffix = try core.search("istanbul !w", scope: .root)
        let bSuffix = try await events.block(qSuffix)
        try #require(bSuffix.count > 0)
        let rw = try bSuffix.record(at: 0)
        #expect(rw.kind == FLASH_RECORD_KIND_BANG.rawValue)
        #expect(
            try core.activate(queryNo: qSuffix, blockNo: bSuffix.blockNo, row: 0, pick: .primary)
                == .openURL(
                    "https://en.wikipedia.org/w/index.php?search=istanbul"))

        _ = try core.putQuicklink(QuicklinkInput(name: "!gh", link: "https://example.com/gh?q={query}"))
        let qOv = try core.search("!gh rust", scope: .root)
        let bOv = try await events.block(qOv)
        try #require(bOv.count > 0)
        #expect(try bOv.record(at: 0).kind == FLASH_RECORD_KIND_BANG.rawValue)
        #expect(
            try core.activate(queryNo: qOv, blockNo: bOv.blockNo, row: 0, pick: .primary)
                == .openURL(
                    "https://example.com/gh?q=rust"))

        let qClean = try core.search("clean keyboard", scope: .root)
        let bClean = try await events.block(qClean)
        try #require(bClean.count > 0)
        #expect(try bClean.record(at: 0).title == "Clean Keyboard")
        #expect(try core.activate(queryNo: qClean, blockNo: bClean.blockNo, row: 0, pick: .primary) == .cleanKeyboard)

        let offDir = testDataDirectory("small-wins-off")
        let offEvents = EventLog()
        let offCore = try Core(dataDirectory: offDir, features: []) { offEvents.record($0) }
        for scope in [SearchScope.downloads, .recentFiles] {
            do {
                _ = try offCore.search("", scope: scope)
                Issue.record("expected invalidArgument when smallWins feature bit is off for \(scope)")
            } catch {
                #expect(error.kind == .invalidArgument)
            }
        }
    }
}
