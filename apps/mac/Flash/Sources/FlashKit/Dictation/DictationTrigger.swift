import Foundation

/// What one hotkey event asks of the recorder.
public enum DictationTriggerEffect: Equatable, Sendable {
    case none
    case start
    case stop
}

/// The hotkey's press/release rules for `toggle`, `hold` and `double_tap`, kept free of audio,
/// clocks and AppKit so the logic tests drive every path with plain numbers.
public struct DictationTrigger: Equatable, Sendable {
    public enum Phase: Equatable, Sendable {
        case idle
        /// Double-tap: one press seen at this time, waiting for the second.
        case armed(atMs: Int64)
        case recording
    }

    public var mode: DictationTriggerMode
    /// The longest gap between the two presses of a double-tap.
    public var doubleTapWindowMs: Int64
    public private(set) var phase: Phase = .idle

    public init(mode: DictationTriggerMode, doubleTapWindowMs: Int64 = DictationMetrics.doubleTapWindowMs) {
        self.mode = mode
        self.doubleTapWindowMs = doubleTapWindowMs
    }

    /// The hotkey went down.
    public mutating func press(atMs now: Int64) -> DictationTriggerEffect {
        switch (phase, mode) {
        case (.recording, .hold):
            // A second key-down while held is the keyboard's auto-repeat, not a new press.
            return .none
        case (.recording, _):
            phase = .idle
            return .stop
        case (.idle, .doubleTap):
            phase = .armed(atMs: now)
            return .none
        case (.armed(let first), .doubleTap):
            if now - first <= doubleTapWindowMs {
                phase = .recording
                return .start
            }
            phase = .armed(atMs: now)
            return .none
        case (.idle, _), (.armed, _):
            phase = .recording
            return .start
        }
    }

    /// The hotkey came up; only `hold` stops on it.
    public mutating func release(atMs now: Int64) -> DictationTriggerEffect {
        guard mode == .hold, phase == .recording else { return .none }
        phase = .idle
        return .stop
    }

    /// A start from the launcher or menu, where there is no key to hold or tap twice.
    public mutating func startDirectly() -> DictationTriggerEffect {
        guard phase != .recording else { return .none }
        phase = .recording
        return .start
    }

    /// The recording ended by other means (Stop, Cancel, an error).
    public mutating func reset() {
        phase = .idle
    }
}
