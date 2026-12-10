import CFlash
import Foundation
import Testing

@testable import FlashCore

/// The six named corpus apps of the 0.3 bridge tests, each revealing its bundle as the app sends it.
let commandApps = [
    AppRecord(stableID: "com.apple.Safari", name: "Safari", launch: "/Applications/Safari.app"),
    AppRecord(stableID: "com.tinyspeck.slackmacgap", name: "Slack", launch: "/Applications/Slack.app"),
    AppRecord(stableID: "com.spotify.client", name: "Spotify", launch: "/Applications/Spotify.app"),
    AppRecord(
        stableID: "com.apple.systempreferences", name: "System Settings",
        launch: "/System/Applications/System Settings.app"),
    AppRecord(stableID: "com.apple.Notes", name: "Notes", launch: "/System/Applications/Notes.app"),
    AppRecord(stableID: "com.apple.calculator", name: "Calculator", launch: "/System/Applications/Calculator.app"),
].map { app in
    var app = app
    app.revealPath = app.launch
    return app
}

/// A core with the six apps synced.
func commandsCore(_ name: String, separator: DecimalSeparator = .dot) throws -> (Core, EventLog, URL) {
    let directory = testDataDirectory(name)
    let log = EventLog()
    let core = try Core(dataDirectory: directory, decimalSeparator: separator) { event in log.record(event) }
    try core.appsSync(commandApps)
    return (core, log, directory)
}

/// The rows of the block for `query`, with the block they were read from.
func rows(_ core: Core, _ log: EventLog, _ query: String) async throws -> (ResultBlock, [ResultRecord]) {
    let n = try core.search(query)
    let block = try await log.block(n)
    return (block, try (0..<block.count).map { try block.record(at: $0) })
}

private let calcKind = UInt16(FLASH_RECORD_KIND_CALC.rawValue)

@Suite struct CommandsTests {
    @Test func theCalculatorShowsAndCopiesItsResult() async throws {
        let (core, log, _) = try commandsCore("commands-calc")
        let (n, first) = try await rows(core, log, "5/2")
        #expect(first.first?.kind == calcKind)
        #expect(first.first?.title == "2.5")
        #expect(try core.activate(queryNo: n.queryNo, blockNo: n.blockNo, row: 0) == .copyText("2.5"))
        let (m, grouped) = try await rows(core, log, "1234567*10")
        #expect(grouped.first?.title == "12,345,670")
        #expect(try core.activate(queryNo: m.queryNo, blockNo: m.blockNo, row: 0) == .copyText("12345670"))
        let (_, zip) = try await rows(core, log, "7-zip")
        #expect(!zip.contains { $0.kind == calcKind })
    }

    @Test func aCommaCoreReadsAndWritesCommas() async throws {
        let (core, log, _) = try commandsCore("commands-comma", separator: .comma)
        let (n, sum) = try await rows(core, log, "3,5+1")
        #expect(sum.first?.title == "4,5")
        #expect(try core.activate(queryNo: n.queryNo, blockNo: n.blockNo, row: 0) == .copyText("4,5"))
        let (_, grouped) = try await rows(core, log, "1234,5*2")
        #expect(grouped.first?.title == "2.469")
        let (_, dot) = try await rows(core, log, "1.5+1")
        #expect(!dot.contains { $0.kind == calcKind })
    }

    @Test func lockIsASystemCommand() async throws {
        let (core, log, _) = try commandsCore("commands-lock")
        let (n, found) = try await rows(core, log, "lock")
        #expect(found.first?.kind == UInt16(FLASH_RECORD_KIND_COMMAND.rawValue))
        #expect(found.first?.title == "Lock Screen")
        #expect(try core.activate(queryNo: n.queryNo, blockNo: n.blockNo, row: 0) == .system("lock"))
    }

    @Test func aQuicklinkLivesItsWholeLife() async throws {
        let (core, log, _) = try commandsCore("commands-quicklink")
        let id = try core.addQuicklink(name: "gh", urlTemplate: "https://github.com/search?q={query}")
        #expect(id >= 1)
        #expect(try core.quicklinks().map(\.name) == ["gh"])
        let (n, found) = try await rows(core, log, "gh rust lang")
        #expect(found.first?.kind == UInt16(FLASH_RECORD_KIND_QUICKLINK.rawValue))
        #expect(found.first?.accessory == "rust lang")
        #expect(
            try core.activate(queryNo: n.queryNo, blockNo: n.blockNo, row: 0)
                == .openURL("https://github.com/search?q=rust%20lang"))
        try core.updateQuicklink(id: id, name: "github", urlTemplate: "https://github.com/search?q={query}")
        #expect(try core.quicklinks().map(\.name) == ["github"])
        try core.removeQuicklink(id: id)
        #expect(try core.quicklinks().isEmpty)
        let again = #expect(throws: FlashError.self) { try core.removeQuicklink(id: id) }
        #expect(again?.kind == .notFound)
        let noScheme = #expect(throws: FlashError.self) {
            try core.addQuicklink(name: "gh", urlTemplate: "github.com")
        }
        #expect(noScheme?.kind == .invalidArgument)
    }

    @Test func quicklinksPersistAndIdsAreNeverReused() async throws {
        let directory = testDataDirectory("commands-quicklink-persist")
        var removed: Int64 = 0
        do {
            let (core, _) = try makeCore(at: directory)
            try core.addQuicklink(name: "gh", urlTemplate: "https://github.com/search?q={query}")
            removed = try core.addQuicklink(name: "wiki", urlTemplate: "https://en.wikipedia.org/?q={query}")
            try core.removeQuicklink(id: removed)
        }
        let (core, _) = try makeCore(at: directory)
        #expect(try core.quicklinks().map(\.name) == ["gh"])
        #expect(try core.addQuicklink(name: "docs", urlTemplate: "https://docs.rs/{query}") > removed)
    }
}
