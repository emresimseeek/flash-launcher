import Foundation
import Synchronization
import Testing

@testable import FlashCore

/// Test folders live in the package's own (gitignored) .build folder, not in the system temp dir.
func testDataDirectory(_ name: String) -> URL {
    heldDirectory(name)
}

/// Polls `condition` until it returns `true` or `seconds` elapse.
func waitUntil(seconds: Int = 5, _ condition: @Sendable () -> Bool) async throws -> Bool {
    let deadline = ContinuousClock.now + .seconds(seconds)
    while ContinuousClock.now < deadline {
        if condition() { return true }
        try await Task.sleep(for: .milliseconds(5))
    }
    return condition()
}

/// Collects a core's events on the main actor and waits for the ones a test asks for.
final class EventLog: Sendable {
    private let queue = Mutex<[FlashEvent]>([])

    func record(_ event: FlashEvent) {
        MainActor.assertIsolated()
        queue.withLock { $0.append(event) }
    }

    /// Removes and returns the first event `match` accepts within `seconds`; earlier events are dropped.
    func next<T: Sendable>(within seconds: Int = 5, _ match: @escaping @Sendable (FlashEvent) -> T?) async throws -> T?
    {
        let result = Mutex<T?>(nil)
        _ = try await waitUntil(seconds: seconds) {
            let found: T? = self.queue.withLock { events in
                while !events.isEmpty {
                    let event = events.removeFirst()
                    if let hit = match(event) { return hit }
                }
                return nil
            }
            if let found {
                result.withLock { $0 = found }
                return true
            }
            return false
        }
        return result.withLock { $0 }
    }

    func block(_ queryNo: UInt64) async throws -> ResultBlock {
        let block = try await next { event -> ResultBlock? in
            if case .results(let block) = event, block.queryNo == queryNo { return block }
            return nil
        }
        return try #require(block)
    }

    func settingsChanged(within seconds: Int = 5) async throws -> String? {
        try await next(within: seconds) { event in
            if case .settingsChanged(let section) = event { return section }
            return nil
        }
    }

    func stale() async throws {
        let seen = try await next { event -> Bool? in
            if case .resultsStale = event { return true }
            return nil
        }
        try #require(seen == true, "no results-stale event within 5 s")
    }

    func pluginsChanged() async throws {
        let seen = try await next { event -> Bool? in
            if case .pluginsChanged = event { return true }
            return nil
        }
        try #require(seen == true, "no plugins-changed event within 5 s")
    }

    func pluginAction() async throws -> (plugin: String, action: FlashAction)? {
        try await next { event in
            if case .pluginAction(let plugin, let action, _) = event { return (plugin, action) }
            return nil
        }
    }

    func backgroundError() async throws -> FlashError? {
        try await next { event in
            if case .backgroundError(let error) = event { return error }
            return nil
        }
    }
}

func makeCore(at directory: URL) throws -> (Core, EventLog) {
    let log = EventLog()
    let core = try Core(dataDirectory: directory) { event in log.record(event) }
    return (core, log)
}

/// Replaces config.toml the way most editors save: write a sibling file, then rename it over.
func saveByRename(_ text: String, in directory: URL) throws {
    let temp = directory.appending(path: "config.toml.edit")
    try text.write(to: temp, atomically: false, encoding: .utf8)
    _ = try FileManager.default.replaceItemAt(directory.appending(path: "config.toml"), withItemAt: temp)
}

/// Every row title in `block`, in row order.
func titles(_ block: ResultBlock) throws -> [String] {
    try (0..<block.count).map { try block.record(at: $0).title }
}

/// Searches `query` and activates the row titled `title`, repeated `times` times.
func pick(_ core: Core, _ log: EventLog, _ query: String, _ title: String, times: Int) async throws {
    for _ in 0..<times {
        let n = try core.search(query)
        let block = try await log.block(n)
        let row = try #require(try titles(block).firstIndex(of: title))
        _ = try core.activate(queryNo: n, blockNo: block.blockNo, row: UInt32(row))
    }
}
