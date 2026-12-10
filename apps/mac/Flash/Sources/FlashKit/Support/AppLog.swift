import FlashCore
import Synchronization

/// Where the app's log lines go. Lines carry counts, durations, kinds, `OSStatus` numbers and
/// versions only: never app names, bundle ids, paths, queries, typed text, combos or icon keys.
public protocol LogSink: Sendable {
    func write(_ level: LogLevel, _ message: String)
}

/// The core's log file (source `MAC_APP`), so Rust and Swift lines share one timeline.
public struct CoreLogSink: LogSink {
    public init() {}

    public func write(_ level: LogLevel, _ message: String) {
        // A line that cannot be written (the log failed to start) is dropped: the app keeps running
        // without a log file, and the start-up status already says why.
        try? Log.write(level, message)
    }
}

/// Keeps every line in memory; the logic tests read it.
public final class RecordingLogSink: LogSink {
    private let stored = Mutex<[(LogLevel, String)]>([])

    public init() {}

    public func write(_ level: LogLevel, _ message: String) {
        stored.withLock { $0.append((level, message)) }
    }

    public var lines: [String] { stored.withLock { $0.map(\.1) } }

    public func count(where match: (String) -> Bool) -> Int {
        lines.filter(match).count
    }
}
