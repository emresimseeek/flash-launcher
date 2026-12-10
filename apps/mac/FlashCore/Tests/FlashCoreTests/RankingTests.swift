import Foundation
import Testing

@testable import FlashCore

private let sixApps = [
    AppRecord(stableID: "com.apple.Safari", name: "Safari", launch: "/Applications/Safari.app"),
    AppRecord(stableID: "com.tinyspeck.slackmacgap", name: "Slack", launch: "/Applications/Slack.app"),
    AppRecord(stableID: "com.spotify.client", name: "Spotify", launch: "/Applications/Spotify.app"),
    AppRecord(
        stableID: "com.apple.systempreferences", name: "System Settings",
        launch: "/System/Applications/System Settings.app"),
    AppRecord(stableID: "com.apple.Notes", name: "Notes", launch: "/System/Applications/Notes.app"),
    AppRecord(stableID: "com.apple.calculator", name: "Calculator", launch: "/System/Applications/Calculator.app"),
]

private func firstTitle(_ core: Core, _ log: EventLog, _ query: String) async throws -> String {
    let n = try core.search(query)
    return try titles(try await log.block(n)).first ?? ""
}

@Suite struct RankingTests {
    @Test func slackWinsSAfterBeingPickedForIt() async throws {
        let directory = testDataDirectory("ranking-slack-for-s")
        do {
            let (core, log) = try makeCore(at: directory)
            try core.appsSync(sixApps)
            // At or after the real time, so the next start's real-time prune keeps the rows.
            try core.testSetClock(unixMs: Int64(Date().timeIntervalSince1970 * 1000) + 60_000)
            let baseline = try await firstTitle(core, log, "s")
            #expect(baseline == "Slack", "the shorter title wins without ranking data")

            // Frecency works through the bridge: without it Slack could keep "s" on the tie-break alone.
            try await pick(core, log, "safari", "Safari", times: 5)
            #expect(try await firstTitle(core, log, "s") == "Safari")

            try await pick(core, log, "s", "Slack", times: 3)
            #expect(try await firstTitle(core, log, "s") == "Slack")

            try core.flush(timeout: .seconds(5))
        }
        // The first core is released at the end of its scope, so it is freed before this one opens.
        let (core, log) = try makeCore(at: directory)
        try core.appsSync(sixApps)
        // A fresh core ranks Slack above Safari for both queries. "a" has no picks, so Safari above
        // Slack there proves the frecency rows came back (commands whose words start with "a" may
        // lead that list); with frecency alone Safari (5 uses) would also take "s", so Slack there
        // proves the picks came back.
        let titles = try await rows(core, log, "a").1.map(\.title)
        let safari = try #require(titles.firstIndex(of: "Safari"))
        let slack = try #require(titles.firstIndex(of: "Slack"))
        #expect(safari < slack, "\(titles)")
        #expect(try await firstTitle(core, log, "s") == "Slack")
    }

    @Test func forcedKindElevenIsDatabaseTooNew() {
        let error = #expect(throws: FlashError.self) { try Flash.testForceError(kind: 11) }
        #expect(error?.kind == .databaseTooNew)
    }
}
