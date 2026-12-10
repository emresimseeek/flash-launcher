import Foundation
import Testing

@testable import FlashCore

// Long queries, repeated ids, learned history, dangling shortcuts and the calculator, through the bridge.

private let ownerApps = [
    AppRecord(stableID: "com.apple.Safari", name: "Safari", launch: "/Applications/Safari.app"),
    AppRecord(stableID: "com.tinyspeck.slackmacgap", name: "Slack", launch: "/Applications/Slack.app"),
    AppRecord(stableID: "com.spotify.client", name: "Spotify", launch: "/Applications/Spotify.app"),
    AppRecord(
        stableID: "com.apple.systempreferences", name: "System Settings",
        launch: "/System/Applications/System Settings.app"),
    AppRecord(stableID: "com.apple.Notes", name: "Notes", launch: "/System/Applications/Notes.app"),
    AppRecord(stableID: "com.apple.calculator", name: "Calculator", launch: "/System/Applications/Calculator.app"),
]

private func searchTitles(_ core: Core, _ log: EventLog, _ query: String) async throws -> [String] {
    let n = try core.search(query)
    return try titles(try await log.block(n))
}

/// The first-run top for "s" and the first row that differs from it; never hard-coded.
private func topAndOther(_ core: Core, _ log: EventLog) async throws -> (String, String) {
    let rows = try await searchTitles(core, log, "s")
    let top = try #require(rows.first)
    let other = try #require(rows.first { $0 != top })
    return (top, other)
}

@Suite struct ProductRulesTests {
    @Test func aLongQueryIsCutNotRefused() async throws {
        let (core, log) = try makeCore(at: testDataDirectory("owner-long-query"))
        try core.appsSync(ownerApps)
        let over = try core.search(String(repeating: " ", count: 1024) + "2+2")
        let overBlock = try await log.block(over)
        #expect(try titles(overBlock).isEmpty, "bytes past 1024 are cut off")
        let within = try core.search(String(repeating: " ", count: 1020) + "2+2")
        let withinBlock = try await log.block(within)
        #expect(try titles(withinBlock).first == "4", "bytes within 1024 stay intact")
        let splitUtf8 = try core.search(String(repeating: "a", count: 1023) + "ş")
        let splitBlock = try await log.block(splitUtf8)
        #expect(try titles(splitBlock).isEmpty, "a multi-byte char crossing 1024 is trimmed cleanly")
    }

    @Test func aRepeatedStableIDKeepsTheFirstRecord() async throws {
        let (core, log) = try makeCore(at: testDataDirectory("owner-duplicate"))
        let slack = AppRecord(
            stableID: "com.tinyspeck.slackmacgap", name: "Slack", launch: "/Applications/Slack.app")
        let slackBeta = AppRecord(
            stableID: "com.tinyspeck.slackmacgap", name: "Slack Beta", launch: "/Applications/Slack Beta.app")
        try core.appsSync([slack, slackBeta])
        let rows = try await searchTitles(core, log, "slack")
        #expect(rows.filter { $0.hasPrefix("Slack") } == ["Slack"])
    }

    @Test func clearingLearnedHistoryReturnsToTheFirstRunOrder() async throws {
        let (core, log) = try makeCore(at: testDataDirectory("owner-clear"))
        try core.appsSync(ownerApps)
        let (top, other) = try await topAndOther(core, log)
        try await pick(core, log, "s", other, times: 3)
        #expect(try await searchTitles(core, log, "s").first == other)
        try core.clearLearnedHistory()
        #expect(try await searchTitles(core, log, "s").first == top)
    }

    @Test func learningOffRecordsNothing() async throws {
        let (core, log) = try makeCore(at: testDataDirectory("owner-learning"))
        try core.appsSync(ownerApps)
        let (top, other) = try await topAndOther(core, log)
        try core.setSetting("core.learning", "false")
        try await pick(core, log, "s", other, times: 3)
        #expect(try await searchTitles(core, log, "s").first == top)
        try core.setSetting("core.learning", "true")
        try await pick(core, log, "s", other, times: 3)
        #expect(try await searchTitles(core, log, "s").first == other)
    }

    @Test func danglingShortcutsAreCountedWhenAsked() async throws {
        let (core, _) = try makeCore(at: testDataDirectory("owner-dangling"))
        try core.setSetting("commands.aliases", #"{ "apps:com.example.missing" = ["miss"] }"#)
        #expect(try core.danglingShortcuts() == DanglingShortcuts(aliases: 1, hotkeys: 0))
        try core.appsSync(
            ownerApps + [AppRecord(stableID: "com.example.missing", name: "Missing", launch: "/Applications/M.app")])
        #expect(try core.danglingShortcuts() == DanglingShortcuts(aliases: 0, hotkeys: 0))
    }

    @Test func theCalculatorTakesSignsAndAlternatePastes() async throws {
        let (core, log) = try makeCore(at: testDataDirectory("owner-calculator"))
        try core.appsSync(ownerApps)
        let n = try core.search("12×7")
        let block = try await log.block(n)
        #expect(try block.record(at: 0).title == "84")
        let primary = try core.activate(queryNo: n, blockNo: block.blockNo, row: 0, pick: .primary)
        #expect(primary == .copyText("84"))
        let alternate = try core.activate(queryNo: n, blockNo: block.blockNo, row: 0, pick: .alternate)
        // The calculator's Alternate has its own kind, so the app can tell a paste of a result apart.
        #expect(alternate == .pasteCalcResult("84"))
    }
}
