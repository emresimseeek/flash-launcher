import CoreGraphics
import Foundation

/// Built-in calm break profiles.
public enum BreakPreset: String, Equatable, Sendable, CaseIterable {
    case eyeRest20s = "eye_rest_20s"
    case stretch2m = "stretch_2m"
    case pause5m = "pause_5m"

    /// Default break length in seconds for this preset.
    public var defaultDurationSeconds: Int {
        switch self {
        case .eyeRest20s: BreakCurtainMetrics.eyeRestSeconds
        case .stretch2m: BreakCurtainMetrics.stretchSeconds
        case .pause5m: BreakCurtainMetrics.pauseSeconds
        }
    }

    /// Short menu and command label.
    public var title: String {
        switch self {
        case .eyeRest20s: "20s Eye Rest"
        case .stretch2m: "2m Stretch"
        case .pause5m: "5m Calm Pause"
        }
    }

    /// Gentle guidance text shown inside the primary curtain card.
    public var guidanceText: String {
        switch self {
        case .eyeRest20s: "Look 20 ft away and relax your eyes"
        case .stretch2m: "Stand up, drop your shoulders, and stretch"
        case .pause5m: "Step away and follow the calm breathing rhythm"
        }
    }
}

/// Deterministic 4-4-4-2 Box Breathing phase.
public enum BreathingPhase: String, Equatable, Sendable, CaseIterable {
    case inhale
    case hold
    case exhale
    case rest

    /// Short calm cue displayed above the breathing ring.
    public var cueLabel: String {
        switch self {
        case .inhale: "Inhale"
        case .hold: "Hold"
        case .exhale: "Exhale"
        case .rest: "Rest"
        }
    }
}

/// Current Box Breathing phase, within-phase progress (`0...1`), and ring expansion (`0...1`).
public struct BreathingState: Equatable, Sendable {
    public let phase: BreathingPhase
    public let phaseProgress01: Double
    public let ringExpansion01: Double

    public init(phase: BreathingPhase, phaseProgress01: Double, ringExpansion01: Double) {
        self.phase = phase
        self.phaseProgress01 = phaseProgress01
        self.ringExpansion01 = ringExpansion01
    }
}

/// Immutable state snapshot pushed to the multi-monitor curtain panels and `AppModel`.
public struct BreakCurtainSnapshot: Equatable, Sendable {
    public let isActive: Bool
    public let preset: BreakPreset
    public let totalSeconds: Int
    public let remainingMs: Int64
    public let remainingFormatted: String
    public let progress01: Double
    public let breathing: BreathingState
    public let justCompleted: Bool

    public init(
        isActive: Bool,
        preset: BreakPreset,
        totalSeconds: Int,
        remainingMs: Int64,
        remainingFormatted: String,
        progress01: Double,
        breathing: BreathingState,
        justCompleted: Bool
    ) {
        self.isActive = isActive
        self.preset = preset
        self.totalSeconds = totalSeconds
        self.remainingMs = remainingMs
        self.remainingFormatted = remainingFormatted
        self.progress01 = progress01
        self.breathing = breathing
        self.justCompleted = justCompleted
    }
}

/// Platform driver seam for multi-monitor curtains, local `Esc` handling, and active-only ticks.
@MainActor
public protocol BreakCurtainDriver: AnyObject {
    var isActive: Bool { get }
    var overlayCount: Int { get }
    var onTick: (@MainActor () -> Void)? { get set }
    var onExtend: (@MainActor () -> Void)? { get set }
    var onSkip: (@MainActor () -> Void)? { get set }

    func showOrUpdate(snapshot: BreakCurtainSnapshot)
    func tearDown()
}

/// Pure Swift calm break timer and deterministic 4-4-4-2 Box Breathing engine.
/// Enforces `10...600 s` bounds, monotonic ticking, one-shot `justCompleted`, `+30 s` extend,
/// and instant `skip()` so the user is never locked in.
@MainActor
public final class BreakCurtainModel {
    public private(set) var isActive = false
    public private(set) var preset: BreakPreset = .eyeRest20s
    public private(set) var totalSeconds: Int = BreakCurtainMetrics.eyeRestSeconds
    public private(set) var elapsedMs: Int64 = 0
    private var lastTickMs: Int64 = 0

    public init() {}

    /// Remaining milliseconds in the current break (`0` when inactive or finished).
    public var remainingMs: Int64 {
        guard isActive else { return 0 }
        let totalMs = Int64(totalSeconds) * BreakCurtainMetrics.msPerSecond
        return max(0, totalMs - elapsedMs)
    }

    /// Elapsed fraction clamped strictly to `0...1`.
    public var progress01: Double {
        let totalMs = Double(totalSeconds) * BreakCurtainMetrics.msPerSecondDouble
        guard totalMs > BreakCurtainMetrics.unitZero else { return BreakCurtainMetrics.unitZero }
        return min(
            max(Double(elapsedMs) / totalMs, BreakCurtainMetrics.unitZero),
            BreakCurtainMetrics.unitFull
        )
    }

    /// Concise status summary for the menu bar without leaking any sensitive state.
    public var summaryText: String {
        guard isActive else {
            return "Calm Break \u{00B7} Off"
        }
        return "Calm Break \u{00B7} \(Self.formatTime(remainingMs: remainingMs))"
    }

    /// Clamps any break duration strictly into `10...600 s`.
    public static func clampDurationSeconds(_ seconds: Int) -> Int {
        min(
            max(seconds, BreakCurtainMetrics.minDurationSeconds),
            BreakCurtainMetrics.maxDurationSeconds
        )
    }

    /// Computes deterministic 4-4-4-2 Box Breathing phase, phase progress (`0...1`), and ring expansion.
    public static func breathingState(elapsedMs: Int64) -> BreathingState {
        let safeElapsed = max(0, elapsedMs)
        let pos = safeElapsed % BreakCurtainMetrics.cycleMs
        let inhaleEnd = BreakCurtainMetrics.inhaleMs
        let holdEnd = inhaleEnd + BreakCurtainMetrics.holdMs
        let exhaleEnd = holdEnd + BreakCurtainMetrics.exhaleMs

        if pos < inhaleEnd {
            let p = Double(pos) / BreakCurtainMetrics.inhaleDouble
            return BreathingState(phase: .inhale, phaseProgress01: p, ringExpansion01: p)
        }
        if pos < holdEnd {
            let p = Double(pos - inhaleEnd) / BreakCurtainMetrics.holdDouble
            return BreathingState(
                phase: .hold,
                phaseProgress01: p,
                ringExpansion01: BreakCurtainMetrics.unitFull
            )
        }
        if pos < exhaleEnd {
            let p = Double(pos - holdEnd) / BreakCurtainMetrics.exhaleDouble
            return BreathingState(
                phase: .exhale,
                phaseProgress01: p,
                ringExpansion01: BreakCurtainMetrics.unitFull - p
            )
        }
        let p = Double(pos - exhaleEnd) / BreakCurtainMetrics.restDouble
        return BreathingState(
            phase: .rest,
            phaseProgress01: p,
            ringExpansion01: BreakCurtainMetrics.unitZero
        )
    }

    /// Formats remaining milliseconds as `MM:SS` (rounding partial seconds upward while `> 0`).
    public static func formatTime(remainingMs: Int64) -> String {
        let clampedMs = max(0, remainingMs)
        let wholeSeconds = Int(
            (clampedMs + BreakCurtainMetrics.msPerSecond - 1) / BreakCurtainMetrics.msPerSecond
        )
        let minutes = wholeSeconds / BreakCurtainMetrics.secondsPerMinute
        let seconds = wholeSeconds % BreakCurtainMetrics.secondsPerMinute
        let minText = minutes < 10 ? "0\(minutes)" : "\(minutes)"
        let secText = seconds < 10 ? "0\(seconds)" : "\(seconds)"
        return "\(minText):\(secText)"
    }

    /// Builds an immutable snapshot reflecting the current state.
    public func snapshot(justCompleted: Bool = false) -> BreakCurtainSnapshot {
        let rem = remainingMs
        return BreakCurtainSnapshot(
            isActive: isActive,
            preset: preset,
            totalSeconds: totalSeconds,
            remainingMs: rem,
            remainingFormatted: Self.formatTime(remainingMs: rem),
            progress01: progress01,
            breathing: Self.breathingState(elapsedMs: elapsedMs),
            justCompleted: justCompleted
        )
    }

    /// Starts a new calm break using `preset` and optional custom duration (clamped to `10...600 s`).
    @discardableResult
    public func start(
        preset: BreakPreset = .eyeRest20s,
        durationSeconds: Int? = nil,
        nowMs: Int64
    ) -> BreakCurtainSnapshot {
        self.preset = preset
        self.totalSeconds = Self.clampDurationSeconds(durationSeconds ?? preset.defaultDurationSeconds)
        self.elapsedMs = 0
        self.lastTickMs = nowMs
        self.isActive = true
        return snapshot(justCompleted: false)
    }

    /// Advances the break monotonically from `nowMs`, emitting one-shot `justCompleted = true` when finished.
    @discardableResult
    public func tick(nowMs: Int64) -> BreakCurtainSnapshot {
        guard isActive else {
            return snapshot(justCompleted: false)
        }
        let delta = max(0, nowMs - lastTickMs)
        if nowMs > lastTickMs {
            lastTickMs = nowMs
        }
        let totalMs = Int64(totalSeconds) * BreakCurtainMetrics.msPerSecond
        elapsedMs = min(totalMs, elapsedMs + delta)
        if elapsedMs >= totalMs {
            isActive = false
            return snapshot(justCompleted: true)
        }
        return snapshot(justCompleted: false)
    }

    /// Extends the active break by `deltaSeconds` (default `+30 s`), clamped to `10...600 s`.
    @discardableResult
    public func extend(deltaSeconds: Int = BreakCurtainMetrics.extendStepSeconds) -> BreakCurtainSnapshot {
        guard isActive else {
            return snapshot(justCompleted: false)
        }
        totalSeconds = Self.clampDurationSeconds(totalSeconds + deltaSeconds)
        let totalMs = Int64(totalSeconds) * BreakCurtainMetrics.msPerSecond
        if elapsedMs > totalMs {
            elapsedMs = totalMs
        }
        return snapshot(justCompleted: false)
    }

    /// Immediately ends the active break without completion; never traps the user.
    @discardableResult
    public func skip() -> BreakCurtainSnapshot {
        isActive = false
        elapsedMs = 0
        return snapshot(justCompleted: false)
    }
}
