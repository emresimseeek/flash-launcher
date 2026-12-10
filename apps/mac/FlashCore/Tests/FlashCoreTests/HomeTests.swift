import CFlash
import Foundation
import Testing

@testable import FlashCore

private let safari = "apps:com.apple.Safari"
private let slack = "apps:com.tinyspeck.slackmacgap"

@Suite struct HomeTests {
    @Test func theNewStructsHaveTheirBridgeSizes() {
        #expect(MemoryLayout<FlashPinRecord>.size == 8)
        #expect(MemoryLayout<CFlash.FlashHomeRequest>.size == 16)
        #expect(MemoryLayout<CFlash.FlashHomeSections>.size == 32)
        #expect(FLASH_HOME_SECTIONS_V1_SIZE == 16)
        #expect(FLASH_HOME_FLAG_WHATS_NEW == 1)
        #expect(FLASH_ACTION_KIND_FLASH_COMMAND.rawValue == 11)
        #expect(FLASH_LIST_KIND_PINS.rawValue == 6)
    }

    @Test func aColdStartShowsTheSettingsRowWhichRunsAFlashCommand() throws {
        let (core, _, _) = try commandsCore("home-cold")
        let (block, sections) = try core.home()
        #expect(sections == HomeSections(flashRows: 1, pinned: 0, suggested: 0))
        #expect(try titles(block) == ["Flash Settings"])
        #expect(
            try core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: 0) == "commands:flash.settings")
        #expect(try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0) == .flashCommand("settings"))
    }

    @Test func pinsComeFirstThenSuggestionsAndTheReleaseNotesLead() async throws {
        let (core, log, _) = try commandsCore("home-order")
        let (n, rows) = try await rows(core, log, "slack")
        let row = try #require(rows.firstIndex { $0.title == "Slack" })
        _ = try core.activate(queryNo: n.queryNo, blockNo: n.blockNo, row: UInt32(row))
        try core.setPin(safari)
        try core.setPin("commands:system.lock", at: 0)
        #expect(try core.pins() == ["commands:system.lock", safari])
        let (block, sections) = try core.home(HomeRequest(suggestionLimit: 3, showsWhatsNew: true))
        #expect(sections == HomeSections(flashRows: 1, pinned: 2, suggested: 1))
        let keys = try (0..<UInt32(block.count)).map {
            try core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: $0)
        }
        #expect(keys == ["commands:flash.whats_new", "commands:system.lock", safari, slack])
        #expect(try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0) == .flashCommand("whats_new"))
    }

    @Test func hiddenSuggestionsLeaveAndComeBack() async throws {
        let (core, log, _) = try commandsCore("home-hide")
        let (n, rows) = try await rows(core, log, "slack")
        let row = try #require(rows.firstIndex { $0.title == "Slack" })
        _ = try core.activate(queryNo: n.queryNo, blockNo: n.blockNo, row: UInt32(row))
        #expect(try core.home().1.suggested == 1)
        try core.hideSuggestion(slack)
        #expect(try await log.settingsChanged() == "home")
        #expect(try core.home().1 == HomeSections(flashRows: 1, pinned: 0, suggested: 0))
        try core.unhideAllSuggestions()
        #expect(try core.home().1.suggested == 1)
    }

    @Test func typedErrorsComeThroughTheWrapper() async throws {
        let (core, log, _) = try commandsCore("home-errors")
        let tooMany = #expect(throws: FlashError.self) { try core.home(HomeRequest(suggestionLimit: 13)) }
        #expect(tooMany?.kind == .invalidArgument)
        let file = #expect(throws: FlashError.self) { try core.setPin("files:/a.txt") }
        #expect(file?.kind == .invalidArgument)
        let notPinned = #expect(throws: FlashError.self) { try core.removePin(safari) }
        #expect(notPinned?.kind == .notFound)
        let quicklink = #expect(throws: FlashError.self) { try core.hideSuggestion("quicklinks:1") }
        #expect(quicklink?.kind == .invalidArgument)
        let (block, _) = try core.home()
        let past = #expect(throws: FlashError.self) {
            try core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: 1)
        }
        #expect(past?.kind == .invalidArgument)
        _ = try await rows(core, log, "safari")
        let stale = #expect(throws: FlashError.self) {
            try core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: 0)
        }
        #expect(stale?.kind == .notFound)
    }
}
