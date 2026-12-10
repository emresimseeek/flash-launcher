import CFlash
import Foundation
import Synchronization
import Testing

@testable import FlashCore

// Test folders live in the package's own (gitignored) .build folder, not in the system temp dir.
private func searchDirectory(_ name: String) -> URL {
    heldDirectory(name)
}

/// Collects a core's events (always delivered on the main actor) and waits for them in order.
private final class Events: Sendable {
    private let queue = Mutex<[FlashEvent]>([])
    private let offMain = Mutex<Bool>(false)

    func record(_ event: FlashEvent) {
        if !Thread.isMainThread {
            offMain.withLock { $0 = true }
        }
        queue.withLock { $0.append(event) }
    }

    var everOffMain: Bool { offMain.withLock { $0 } }

    /// Removes and returns the first event `match` accepts, waiting up to 5 s; earlier events are dropped.
    func next<T>(_ match: @escaping @Sendable (FlashEvent) -> T?) async throws -> T {
        let deadline = ContinuousClock.now + .seconds(5)
        while ContinuousClock.now < deadline {
            let found: T? = queue.withLock { events in
                while !events.isEmpty {
                    let event = events.removeFirst()
                    if let hit = match(event) { return hit }
                }
                return nil
            }
            if let found { return found }
            try await Task.sleep(for: .milliseconds(5))
        }
        throw FlashError(kind: .timeout, message: "no matching event within 5 s")
    }

    func block(_ queryNo: UInt64) async throws -> ResultBlock {
        try await next { event in
            if case .results(let block) = event, block.queryNo == queryNo { return block }
            return nil
        }
    }

    func stale() async throws {
        try await next { event in
            if case .resultsStale = event { return () }
            return nil
        }
    }
}

private func makeCore(_ name: String) throws -> (Core, Events) {
    let events = Events()
    let core = try Core(dataDirectory: searchDirectory(name)) { event in
        MainActor.assertIsolated()
        events.record(event)
    }
    return (core, events)
}

private let safari = AppRecord(
    stableID: "com.apple.Safari", name: "Safari", launch: "/Applications/Safari.app", iconKey: "icon:safari")
private let slack = AppRecord(
    stableID: "com.tinyspeck.slackmacgap", name: "Slack", launch: "/Applications/Slack.app")
private let chrome = AppRecord(
    stableID: "com.google.Chrome", name: "Google Chrome", launch: "/Applications/Google Chrome.app")

@Suite struct SearchTests {
    @Test func layoutsAndNumbers() {
        #expect(MemoryLayout<FlashSearchRequest>.size == 112)
        #expect(MemoryLayout<FlashSearchRequest>.offset(of: \FlashSearchRequest.plugin) == 40)
        #expect(MemoryLayout<FlashRowActionRecordV3>.size == 96)
        #expect(MemoryLayout<FlashPluginToastEvent>.size == 96)
        #expect(MemoryLayout<FlashAppRecord>.size == 88)
        #expect(MemoryLayout<CFlash.FlashAction>.size == 24)
        #expect(FLASH_EVENT_KIND_RESULTS_STALE.rawValue == 2)
        #expect(FLASH_ACTION_KIND_SHOW_LIST.rawValue == 7)
    }

    @Test func syncThenSearchReadsTheBlock() async throws {
        let (core, events) = try makeCore("sync-search")
        try core.appsSync([safari, slack, chrome])
        let n = try core.search("saf")
        #expect(n >= 1)
        let block = try await events.block(n)
        let row = try block.record(at: 0)
        #expect(row.title == "Safari")
        #expect(row.kind == UInt16(FLASH_RECORD_KIND_APP.rawValue))
        #expect(row.plugin == UInt16(FLASH_PLUGIN_APPS))
        #expect(row.matches.map { [$0.0, $0.1] } == [[0, 3]])
        #expect(row.iconKey == "icon:safari")
        #expect(!events.everOffMain)
    }

    @Test func activateOpensTheAppAndRejectsStaleClicks() async throws {
        let (core, events) = try makeCore("activate")
        try core.appsSync([safari, slack, chrome])
        let n = try core.search("saf")
        let b = try await events.block(n).blockNo
        #expect(b > 0)
        #expect(try core.activate(queryNo: n, blockNo: b, row: 0) == .openApp("/Applications/Safari.app"))
        let stale = #expect(throws: FlashError.self) { try core.activate(queryNo: n + 1000, blockNo: b, row: 0) }
        #expect(stale?.kind == .notFound)
        let noBlock = #expect(throws: FlashError.self) { try core.activate(queryNo: n, blockNo: 0, row: 0) }
        #expect(noBlock?.kind == .notFound)
        let outOfRange = #expect(throws: FlashError.self) { try core.activate(queryNo: n, blockNo: b, row: 99) }
        #expect(outOfRange?.kind == .invalidArgument)
    }

    @Test func removingAnAppRaisesStaleOnTheMainActor() async throws {
        let (core, events) = try makeCore("stale")
        try core.appsSync([safari, slack, chrome])
        // The setup sync raises its own stale event; it must not be mistaken for the one under test.
        try await events.stale()
        try core.appsChanged(added: [], removed: ["com.apple.Safari"])
        try await events.stale()
        #expect(!events.everOffMain)
        let n = try core.search("saf")
        let block = try await events.block(n)
        if block.count > 0 {
            #expect(try block.record(at: 0).title != "Safari")
        }
    }

    @Test func turkishTitlesHighlightInUTF16() async throws {
        let (core, events) = try makeCore("turkish")
        try core.appsSync([AppRecord(stableID: "tr.cagri", name: "Çağrı Merkezi", launch: "/Applications/Cagri.app")])
        for query in ["cagri", "ÇAĞRI"] {
            let n = try core.search(query)
            let row = try await events.block(n).record(at: 0)
            #expect(row.title == "Çağrı Merkezi")
            #expect(row.matches.map { [$0.0, $0.1] } == [[0, 5]], "\(query)")
        }
    }

    @Test func altNamesFindTheirAppWithoutHighlights() async throws {
        let (core, events) = try makeCore("alt-names")
        // Alt names on the first and the last record with a record without any in between, so a
        // wrong per-record offset or a wrong index inside one record's span points at other bytes.
        try core.appsSync([
            AppRecord(
                stableID: "com.apple.Music", name: "Music", altNames: ["Müzik", "Musique"],
                launch: "/System/Applications/Music.app"),
            safari,
            AppRecord(
                stableID: "com.apple.Notes", name: "Notes", altNames: ["Notlar", "Bloknot"],
                launch: "/System/Applications/Notes.app"),
        ])
        let cases = [
            ("muzik", "Music", "/System/Applications/Music.app"),
            ("musique", "Music", "/System/Applications/Music.app"),
            ("notlar", "Notes", "/System/Applications/Notes.app"),
            ("bloknot", "Notes", "/System/Applications/Notes.app"),
        ]
        for (query, title, launch) in cases {
            let n = try core.search(query)
            let block = try await events.block(n)
            let row = try block.record(at: 0)
            #expect(row.title == title, "\(query)")
            #expect(row.matches.isEmpty, "\(query)")
            #expect(try core.activate(queryNo: n, blockNo: block.blockNo, row: 0) == .openApp(launch), "\(query)")
        }
    }

    @Test func emptyQueryGetsAnEmptyBlockLater() async throws {
        let (core, events) = try makeCore("empty")
        try core.appsSync([safari])
        let n = try core.search("   ")
        let block = try await events.block(n)
        #expect(block.count == 0)
    }

    @Test func validationThroughTheRawAPI() async throws {
        let (core, events) = try makeCore("validate")
        try core.appsSync([safari])
        var text = "saf"
        let statuses: [UInt32] = text.withUTF8 { bytes in
            var queryNo: UInt64 = 0
            var zero = FlashSearchRequest(
                struct_size: 0, text: FlashStr(ptr: bytes.baseAddress, len: bytes.count), scope: 0, limit: 0, offset: 0,
                plugin: FlashStr(ptr: nil, len: 0), clip_kinds: 0, reserved: 0, tag: FlashStr(ptr: nil, len: 0),
                filter: FlashStr(ptr: nil, len: 0), cursor: FlashStr(ptr: nil, len: 0))
            var tooMany = zero
            tooMany.struct_size = UInt32(MemoryLayout<FlashSearchRequest>.size)
            tooMany.limit = 51
            return [
                UInt32(flash_search(core.handle, &zero, &queryNo, nil)),
                UInt32(flash_search(core.handle, &tooMany, &queryNo, nil)),
            ]
        }
        #expect(statuses == [FlashErrorKind.invalidArgument.rawValue, FlashErrorKind.invalidArgument.rawValue])
        // A repeated id keeps its first record: two copies of one app on disk are a fact, not a bad call.
        try core.appsSync([safari, slack, slack])
        let slackBlock = try await events.block(try core.search("slack"))
        var slackRows = 0
        for row in 0..<slackBlock.count where try slackBlock.record(at: row).title == "Slack" {
            slackRows += 1
        }
        #expect(slackRows == 1)
        let n = try core.search("saf")
        #expect(try await events.block(n).record(at: 0).title == "Safari")
    }
}

// The raw C callback re-enters the core before any main-queue hop.

private let reentryCore = Atomic<Int>(0)
private let reentryOutcome = Atomic<Int>(0)

private let reenteringSearchCallback: @convention(c) (UnsafeMutableRawPointer?, UInt32, UnsafeRawPointer?) -> Void = {
    _, kind, payload in
    guard kind == FLASH_EVENT_KIND_RESULTS.rawValue, let payload else { return }
    let header = payload.assumingMemoryBound(to: FlashResultHeader.self)
    let queryNo = header.pointee.query_no
    let blockNo = header.pointee.block_no
    let count = header.pointee.item_count
    flash_results_free(UnsafeMutablePointer(mutating: header))
    guard count > 0, reentryOutcome.load(ordering: .sequentiallyConsistent) == 0,
        let core = OpaquePointer(bitPattern: reentryCore.load(ordering: .sequentiallyConsistent))
    else { return }
    var action = CFlash.FlashAction(kind: 0, arg: FlashStr(ptr: nil, len: 0))
    let activated = flash_activate(core, queryNo, blockNo, 0, 0, &action, nil)
    let opened = action.kind == FLASH_ACTION_KIND_OPEN_APP.rawValue && action.arg.len > 0
    flash_string_free(action.arg)
    var text = "sl"
    let searched = text.withUTF8 { bytes in
        var request = FlashSearchRequest(
            struct_size: UInt32(MemoryLayout<FlashSearchRequest>.size),
            text: FlashStr(ptr: bytes.baseAddress, len: bytes.count), scope: 0, limit: 0, offset: 0,
            plugin: FlashStr(ptr: nil, len: 0), clip_kinds: 0, reserved: 0, tag: FlashStr(ptr: nil, len: 0),
            filter: FlashStr(ptr: nil, len: 0), cursor: FlashStr(ptr: nil, len: 0))
        var next: UInt64 = 0
        return flash_search(core, &request, &next, nil)
    }
    let ok = activated == 0 && opened && searched == 0
    reentryOutcome.store(ok ? 1 : 2, ordering: .sequentiallyConsistent)
}

@Suite(.serialized) struct RawSearchCallbackTests {
    @Test func callbackMaySearchAndActivate() async throws {
        reentryOutcome.store(0, ordering: .sequentiallyConsistent)
        var path = searchDirectory("raw-reentry").path(percentEncoded: false)
        let core: OpaquePointer = try path.withUTF8 { dir in
            var config = FlashConfig()
            config.struct_size = UInt32(MemoryLayout<FlashConfig>.size)
            config.data_dir = FlashStr(ptr: dir.baseAddress, len: dir.count)
            config.callback = reenteringSearchCallback
            var core: OpaquePointer?
            try #require(flash_core_new(&config, &core, nil) == 0)
            return try #require(core)
        }
        defer { flash_core_free(core) }
        reentryCore.store(Int(bitPattern: core), ordering: .sequentiallyConsistent)
        let synced = try withNativeApps([safari, slack], removed: []) { records, count, _, _ in
            flash_apps_sync(core, records, count, MemoryLayout<FlashAppRecordV2>.stride, nil)
        }
        #expect(synced == 0)
        var text = "saf"
        let started = text.withUTF8 { bytes in
            var request = FlashSearchRequest(
                struct_size: UInt32(MemoryLayout<FlashSearchRequest>.size),
                text: FlashStr(ptr: bytes.baseAddress, len: bytes.count), scope: 0, limit: 0, offset: 0,
                plugin: FlashStr(ptr: nil, len: 0), clip_kinds: 0, reserved: 0, tag: FlashStr(ptr: nil, len: 0),
                filter: FlashStr(ptr: nil, len: 0), cursor: FlashStr(ptr: nil, len: 0))
            var queryNo: UInt64 = 0
            return flash_search(core, &request, &queryNo, nil)
        }
        #expect(started == 0)
        let deadline = ContinuousClock.now + .seconds(5)
        while reentryOutcome.load(ordering: .sequentiallyConsistent) == 0 && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(reentryOutcome.load(ordering: .sequentiallyConsistent) == 1)
    }
}
