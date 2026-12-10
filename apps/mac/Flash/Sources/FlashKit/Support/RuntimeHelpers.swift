import CoreGraphics
import CoreServices
import Dispatch

extension DispatchQueue {
    /// Waits up to `timeout` for every block already queued on `self` to finish. Used at quit so
    /// in-flight writes and expansions finish before the core closes.
    public func drain(timeout: DispatchTime) {
        let done = DispatchSemaphore(value: 0)
        async { done.signal() }
        _ = done.wait(timeout: timeout)
    }
}

/// Rate-limits repeated count summaries to at most once per interval (default 60 s).
public struct CountLogThrottle: Sendable {
    /// One minute between periodic count logs, so busy queues never flood the log file.
    public static let defaultIntervalNs: UInt64 = 60_000_000_000

    private var lastLogNs: UInt64
    private let intervalNs: UInt64

    public init(startedAtNs: UInt64 = 0, intervalNs: UInt64 = CountLogThrottle.defaultIntervalNs) {
        self.lastLogNs = startedAtNs
        self.intervalNs = intervalNs
    }

    /// Returns true and advances the window when at least `intervalNs` has elapsed since the last log.
    public mutating func shouldLog(at nowNs: UInt64) -> Bool {
        guard nowNs >= lastLogNs, nowNs - lastLogNs >= intervalNs else { return false }
        lastLogNs = nowNs
        return true
    }
}

/// Shared bounds for waiting until the user releases modifier keys before posting synthetic keys.
public enum ModifierRelease {
    /// Maximum time to wait for held modifiers to release before posting anyway.
    public static let timeout: Duration = .milliseconds(250)
    /// The four user-held modifier flags that alter synthetic key events.
    public static let heldFlags: CGEventFlags = [.maskCommand, .maskShift, .maskAlternate, .maskControl]
}

/// Stops (when started), invalidates and releases an FSEvents stream in the documented order:
/// `FSEventStreamStop` only if started, `FSEventStreamInvalidate` once scheduled, then release.
public func tearDownFSEventStream(_ stream: FSEventStreamRef, isStarted: Bool) {
    if isStarted {
        FSEventStreamStop(stream)
    }
    FSEventStreamInvalidate(stream)
    FSEventStreamRelease(stream)
}
