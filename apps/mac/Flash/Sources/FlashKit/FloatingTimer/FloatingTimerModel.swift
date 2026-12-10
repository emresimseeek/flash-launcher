import Foundation

/// Operating mode of the floating timer pill HUD.
public enum FloatingTimerMode: String, CaseIterable, Equatable, Sendable {
    case countdown
    case stopwatch
}

/// Lifecycle state of the floating timer engine.
public enum FloatingTimerState: String, Equatable, Sendable {
    case idle
    case running
    case paused
    case completed
}

/// Built-in countdown presets matching Windows PR #238 parity.
public enum FloatingTimerPreset: String, CaseIterable, Equatable, Sendable {
    case break5
    case sprint15
    case focus25
    case deep45

    public var title: String {
        switch self {
        case .break5: "Break 5m"
        case .sprint15: "Sprint 15m"
        case .focus25: "Focus 25m"
        case .deep45: "Deep 45m"
        }
    }

    public var seconds: Int {
        switch self {
        case .break5: FloatingTimerMetrics.break5Seconds
        case .sprint15: FloatingTimerMetrics.sprint15Seconds
        case .focus25: FloatingTimerMetrics.focus25Seconds
        case .deep45: FloatingTimerMetrics.deep45Seconds
        }
    }
}

/// Immutable value snapshot rendered by the floating pill HUD and observed by `AppModel`.
public struct FloatingTimerSnapshot: Equatable, Sendable {
    public let mode: FloatingTimerMode
    public let state: FloatingTimerState
    public let targetMs: Int64
    public let remainingMs: Int64
    public let elapsedMs: Int64
    public let label: String
    public let lapCount: Int
    public let justCompleted: Bool
    public let progress01: Double
    public let readout: String
    public let statusText: String

    public var isRunning: Bool {
        state == .running
    }

    public init(
        mode: FloatingTimerMode,
        state: FloatingTimerState,
        targetMs: Int64,
        remainingMs: Int64,
        elapsedMs: Int64,
        label: String,
        lapCount: Int,
        justCompleted: Bool,
        progress01: Double,
        readout: String,
        statusText: String
    ) {
        self.mode = mode
        self.state = state
        self.targetMs = targetMs
        self.remainingMs = remainingMs
        self.elapsedMs = elapsedMs
        self.label = label
        self.lapCount = lapCount
        self.justCompleted = justCompleted
        self.progress01 = progress01
        self.readout = readout
        self.statusText = statusText
    }
}

/// Platform driver seam so headless tests can assert visibility, ticking, and actions without WindowServer.
@MainActor
public protocol FloatingTimerDriver: AnyObject {
    var isShown: Bool { get }
    var isTicking: Bool { get }
    var onTogglePlayPause: (@MainActor () -> Void)? { get set }
    var onExtend1m: (@MainActor () -> Void)? { get set }
    var onExtend5m: (@MainActor () -> Void)? { get set }
    var onReset: (@MainActor () -> Void)? { get set }
    var onModeOrLap: (@MainActor () -> Void)? { get set }
    var onHide: (@MainActor () -> Void)? { get set }
    var onTick: (@MainActor () -> Void)? { get set }

    func show(snapshot: FloatingTimerSnapshot)
    func update(snapshot: FloatingTimerSnapshot)
    func hide()
    func setTicking(_ active: Bool)
}

/// Pure Swift `@MainActor` drift-free monotonic countdown timer and stopwatch engine.
@MainActor
public final class FloatingTimerModel {
    private var lastTickMs: Int64 = 0

    public private(set) var mode: FloatingTimerMode = .countdown
    public private(set) var state: FloatingTimerState = .idle
    public private(set) var targetMs: Int64 =
        Int64(FloatingTimerMetrics.defaultCountdownSeconds) * FloatingTimerMetrics.msPerSecond
    public private(set) var remainingMs: Int64 =
        Int64(FloatingTimerMetrics.defaultCountdownSeconds) * FloatingTimerMetrics.msPerSecond
    public private(set) var elapsedMs: Int64 = 0
    public private(set) var label: String = FloatingTimerPreset.focus25.title
    public private(set) var justCompleted = false
    public private(set) var laps: [Int64] = []

    public init() {}

    /// Clamps custom countdown durations strictly to `10...28800` seconds.
    public static func clampCountdownSeconds(_ seconds: Int) -> Int {
        min(max(seconds, FloatingTimerMetrics.minCountdownSeconds), FloatingTimerMetrics.maxCountdownSeconds)
    }

    /// Formats milliseconds as `MM:SS`, `H:MM:SS` (when >= 1 hour), or `MM:SS.t` / `H:MM:SS.t` with tenths.
    public static func formatClock(ms: Int64, includeTenths: Bool = false) -> String {
        let safeMs = max(0, ms)
        if includeTenths {
            let totalTenths = safeMs / FloatingTimerMetrics.msPerTenth
            let tenths = totalTenths % FloatingTimerMetrics.tenthsPerSecond
            let totalSec = totalTenths / FloatingTimerMetrics.tenthsPerSecond
            let sec = totalSec % FloatingTimerMetrics.secondsPerMinute
            let totalMin = totalSec / FloatingTimerMetrics.secondsPerMinute
            let min = totalMin % FloatingTimerMetrics.secondsPerMinute
            let hours = totalMin / FloatingTimerMetrics.secondsPerMinute
            if hours > 0 {
                return String(format: "%lld:%02lld:%02lld.%lld", hours, min, sec, tenths)
            }
            return String(format: "%02lld:%02lld.%lld", min, sec, tenths)
        }

        // Round up partial countdown seconds so 0.1s shows 00:01 instead of premature 00:00.
        let displaySec = (safeMs + FloatingTimerMetrics.roundUpOffsetMs) / FloatingTimerMetrics.msPerSecond
        let sec = displaySec % FloatingTimerMetrics.secondsPerMinute
        let min = (displaySec / FloatingTimerMetrics.secondsPerMinute) % FloatingTimerMetrics.secondsPerMinute
        let hours = displaySec / FloatingTimerMetrics.secondsPerHour
        if hours > 0 {
            return String(format: "%lld:%02lld:%02lld", hours, min, sec)
        }
        return String(format: "%02lld:%02lld", min, sec)
    }

    /// Normalized progress in `0...1` for the thin champagne pill progress bar.
    public var progress01: Double {
        switch mode {
        case .countdown:
            guard targetMs > 0 else { return FloatingTimerMetrics.unitZero }
            let raw = Double(targetMs - remainingMs) / Double(targetMs)
            return min(max(raw, FloatingTimerMetrics.unitZero), FloatingTimerMetrics.unitOne)
        case .stopwatch:
            let cyclePos = elapsedMs % FloatingTimerMetrics.stopwatchCycleMs
            return Double(cyclePos) / FloatingTimerMetrics.stopwatchCycleDouble
        }
    }

    /// Primary formatted clock readout (`MM:SS` / `H:MM:SS` in countdown, `MM:SS.t` in stopwatch).
    public func formatReadout() -> String {
        switch mode {
        case .countdown:
            Self.formatClock(ms: remainingMs, includeTenths: false)
        case .stopwatch:
            Self.formatClock(ms: elapsedMs, includeTenths: true)
        }
    }

    /// Concise status line (for example `"24:59 · Focus 25m"` or `"01:12.4 · 3 laps"`).
    public func formatStatus() -> String {
        switch mode {
        case .countdown:
            let suffix = state == .completed ? "Done" : label
            return "\(formatReadout()) \u{00B7} \(suffix)"
        case .stopwatch:
            if laps.isEmpty {
                return "\(formatReadout()) \u{00B7} Stopwatch"
            }
            let lapLabel = laps.count == 1 ? "1 lap" : "\(laps.count) laps"
            return "\(formatReadout()) \u{00B7} \(lapLabel)"
        }
    }

    /// Returns an immutable snapshot of the current timer state.
    public func snapshot() -> FloatingTimerSnapshot {
        FloatingTimerSnapshot(
            mode: mode,
            state: state,
            targetMs: targetMs,
            remainingMs: remainingMs,
            elapsedMs: elapsedMs,
            label: label,
            lapCount: laps.count,
            justCompleted: justCompleted,
            progress01: progress01,
            readout: formatReadout(),
            statusText: formatStatus()
        )
    }

    /// Configures a countdown preset or custom duration (clamped to `10...28800` seconds).
    public func configureCountdown(
        seconds: Int,
        label rawLabel: String,
        nowMs: Int64,
        autoStart: Bool = true,
        driver: (any FloatingTimerDriver)? = nil
    ) {
        let clamped = Self.clampCountdownSeconds(seconds)
        mode = .countdown
        targetMs = Int64(clamped) * FloatingTimerMetrics.msPerSecond
        remainingMs = targetMs
        let trimmed = rawLabel.trimmingCharacters(in: .whitespacesAndNewlines)
        label = trimmed.isEmpty ? "\(clamped / Int(FloatingTimerMetrics.secondsPerMinute))m" : trimmed
        justCompleted = false
        if autoStart {
            start(nowMs: nowMs, driver: driver)
        } else {
            state = .idle
            driver?.setTicking(false)
            driver?.update(snapshot: snapshot())
        }
    }

    /// Starts or resumes the active mode from monotonic timestamp `nowMs`.
    public func start(nowMs: Int64, driver: (any FloatingTimerDriver)? = nil) {
        if mode == .countdown && remainingMs <= 0 {
            remainingMs = targetMs
        }
        justCompleted = false
        lastTickMs = nowMs
        state = .running
        let snap = snapshot()
        driver?.show(snapshot: snap)
        driver?.setTicking(true)
        driver?.update(snapshot: snap)
    }

    /// Pauses playback after settling elapsed time up to `nowMs`, stopping any active timer.
    public func pause(nowMs: Int64, driver: (any FloatingTimerDriver)? = nil) {
        guard state == .running else { return }
        tick(nowMs: nowMs, driver: driver)
        if state == .running {
            state = .paused
            driver?.setTicking(false)
            driver?.update(snapshot: snapshot())
        }
    }

    /// Toggles between running and paused states.
    public func togglePlayPause(nowMs: Int64, driver: (any FloatingTimerDriver)? = nil) {
        if state == .running {
            pause(nowMs: nowMs, driver: driver)
        } else {
            start(nowMs: nowMs, driver: driver)
        }
    }

    /// Resets the active mode back to its initial state and stops ticking.
    public func reset(driver: (any FloatingTimerDriver)? = nil) {
        justCompleted = false
        state = .idle
        switch mode {
        case .countdown:
            remainingMs = targetMs
        case .stopwatch:
            elapsedMs = 0
            laps.removeAll()
        }
        driver?.setTicking(false)
        driver?.update(snapshot: snapshot())
    }

    /// Extends (or trims) the active countdown by `deltaSeconds` (for example `+60` or `+300`).
    public func extend(deltaSeconds: Int, driver: (any FloatingTimerDriver)? = nil) {
        guard mode == .countdown else { return }
        let maxMs = Int64(FloatingTimerMetrics.maxCountdownSeconds) * FloatingTimerMetrics.msPerSecond
        let deltaMs = Int64(deltaSeconds) * FloatingTimerMetrics.msPerSecond
        let nextRemaining = min(max(remainingMs + deltaMs, 0), maxMs)
        remainingMs = nextRemaining
        if nextRemaining > targetMs {
            targetMs = nextRemaining
        }
        justCompleted = false
        if state == .completed && remainingMs > 0 {
            state = .paused
        }
        driver?.update(snapshot: snapshot())
    }

    /// Records a stopwatch lap timestamp, capped strictly at `FloatingTimerMetrics.maxLaps` (`20`).
    @discardableResult
    public func recordLap(driver: (any FloatingTimerDriver)? = nil) -> Bool {
        guard mode == .stopwatch, laps.count < FloatingTimerMetrics.maxLaps else {
            return false
        }
        laps.append(elapsedMs)
        driver?.update(snapshot: snapshot())
        return true
    }

    /// Switches between `.countdown` and `.stopwatch` modes and stops ticking cleanly.
    public func switchMode(
        _ newMode: FloatingTimerMode,
        nowMs: Int64,
        driver: (any FloatingTimerDriver)? = nil
    ) {
        guard mode != newMode else { return }
        mode = newMode
        justCompleted = false
        lastTickMs = nowMs
        state = .idle
        switch newMode {
        case .countdown:
            remainingMs = targetMs
        case .stopwatch:
            elapsedMs = 0
            laps.removeAll()
        }
        driver?.setTicking(false)
        driver?.update(snapshot: snapshot())
    }

    /// Advances the running timer using monotonic milliseconds with zero drift. One tick may carry a long gap
    /// (a wake from sleep): the countdown then completes once and stops ticking instead of firing per missed step.
    public func tick(nowMs: Int64, driver: (any FloatingTimerDriver)? = nil) {
        justCompleted = false
        guard state == .running else { return }
        let delta = max(0, nowMs - lastTickMs)
        lastTickMs = nowMs
        guard delta > 0 else { return }

        switch mode {
        case .countdown:
            let next = max(0, remainingMs - delta)
            let hitZero = remainingMs > 0 && next == 0
            remainingMs = next
            if hitZero {
                state = .completed
                justCompleted = true
                driver?.setTicking(false)
            }
        case .stopwatch:
            elapsedMs += delta
        }
        driver?.update(snapshot: snapshot())
    }

    /// Stops ticking and hides the HUD cleanly on app shutdown.
    public func shutdown(driver: (any FloatingTimerDriver)? = nil) {
        justCompleted = false
        if state == .running {
            state = .paused
        }
        driver?.setTicking(false)
        driver?.hide()
    }
}
