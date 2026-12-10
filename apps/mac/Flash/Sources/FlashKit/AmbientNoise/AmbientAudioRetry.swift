import Foundation

/// Why ambient audio output stopped for good: how many starts were tried and the last error code.
public struct AmbientAudioFailure: Equatable, Sendable {
    public let attempts: Int
    public let errorCode: Int

    public init(attempts: Int, errorCode: Int) {
        self.attempts = attempts
        self.errorCode = errorCode
    }
}

/// Start gate for the ambient audio engine. A failed start waits for a doubling delay before the next try and
/// gives up after `maxAttempts`, so a missing or switching output device never rebuilds an engine on every
/// panel update or sleep tick.
public struct AmbientAudioRetry: Equatable, Sendable {
    /// What the driver does after a failed start.
    public enum Decision: Equatable, Sendable {
        case retry(afterMs: Int64)
        case giveUp(attempts: Int)
    }

    public static let maxAttempts = 4
    public static let firstRetryDelayMs: Int64 = 500

    public private(set) var failures = 0
    public private(set) var isWaiting = false
    public private(set) var hasGivenUp = false

    public init() {}

    /// False while a retry is pending or after giving up; only a stop (`reset`) opens the gate again.
    public var canStart: Bool {
        !isWaiting && !hasGivenUp
    }

    /// Counts a failed start and picks the next step; the delay doubles with each failure.
    public mutating func recordFailure() -> Decision {
        failures += 1
        guard failures < Self.maxAttempts else {
            isWaiting = false
            hasGivenUp = true
            return .giveUp(attempts: failures)
        }
        isWaiting = true
        return .retry(afterMs: Self.firstRetryDelayMs << Int64(failures - 1))
    }

    /// The pending retry is due, so the next start may run.
    public mutating func retryDue() {
        isWaiting = false
    }

    /// A start worked; a later device change gets the full set of attempts again.
    public mutating func recordSuccess() {
        failures = 0
        isWaiting = false
        hasGivenUp = false
    }

    /// Playback was stopped, so the next play starts from a clean slate.
    public mutating func reset() {
        recordSuccess()
    }

    /// Whether an engine configuration change should rebuild the engine. The engine is watched from before its
    /// start, so a change can arrive for an engine that came up running anyway; rebuilding that one fixes
    /// nothing and would loop if every start posted a change. Only the current, stopped engine is rebuilt.
    public static func rebuildsAfterConfigurationChange(
        isCurrentGeneration: Bool,
        hasEngine: Bool,
        isEngineRunning: Bool
    ) -> Bool {
        isCurrentGeneration && hasEngine && !isEngineRunning
    }
}
