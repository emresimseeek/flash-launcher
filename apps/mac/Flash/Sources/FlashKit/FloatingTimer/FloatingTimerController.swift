import Darwin
import Foundation

/// Coordinates `FloatingTimerModel` and `FloatingTimerDriver` on a monotonic clock that keeps counting while
/// the Mac sleeps, with zero drift and zero active timers when idle, paused, completed, or hidden.
@MainActor
public final class FloatingTimerController {
    public let model: FloatingTimerModel
    private let driver: any FloatingTimerDriver
    private let nowMsProvider: @MainActor () -> Int64
    private let log: LogSink?

    /// Invoked whenever timer state, mode, visibility, or completion changes.
    public var onStateChange: (@MainActor (FloatingTimerSnapshot, Bool) -> Void)?
    /// Invoked with a short user-facing status banner (never logs private content).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var isTicking: Bool {
        driver.isTicking
    }

    public var state: FloatingTimerState {
        model.state
    }

    public var mode: FloatingTimerMode {
        model.mode
    }

    public var summaryText: String {
        model.formatStatus()
    }

    public init(
        model: FloatingTimerModel = FloatingTimerModel(),
        driver: any FloatingTimerDriver,
        nowMsProvider: (@MainActor () -> Int64)? = nil,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.nowMsProvider = nowMsProvider ?? Self.defaultNowMs
        self.log = log

        driver.onTogglePlayPause = { [weak self] in self?.togglePlayPause() }
        driver.onExtend1m = { [weak self] in self?.extend(seconds: FloatingTimerMetrics.extend1mSeconds) }
        driver.onExtend5m = { [weak self] in self?.extend(seconds: FloatingTimerMetrics.extend5mSeconds) }
        driver.onReset = { [weak self] in self?.reset() }
        driver.onModeOrLap = { [weak self] in self?.handleModeOrLapButton() }
        driver.onHide = { [weak self] in self?.hideHud() }
        driver.onTick = { [weak self] in self?.tick() }
    }

    /// Toggles visibility of the floating timer pill HUD.
    @discardableResult
    public func toggleHud() -> Bool {
        if driver.isShown {
            hideHud()
            return false
        }
        showHud()
        return true
    }

    /// Shows the floating timer pill HUD without starting an idle timer.
    public func showHud() {
        let snap = model.snapshot()
        driver.show(snapshot: snap)
        driver.setTicking(model.state == .running)
        notifyState(snap, announce: false)
    }

    /// Hides the floating timer pill HUD and pauses any running timer so zero timers stay active while hidden.
    public func hideHud() {
        if model.state == .running {
            model.pause(nowMs: nowMsProvider(), driver: driver)
        }
        driver.hide()
        let snap = model.snapshot()
        log?.write(.info, "floating_timer hidden=1 mode=\(snap.mode.rawValue) state=\(snap.state.rawValue)")
        notifyState(snap, announce: false)
    }

    /// Starts one of the built-in countdown presets (`Break 5m`, `Sprint 15m`, `Focus 25m`, `Deep 45m`).
    public func startPreset(_ preset: FloatingTimerPreset) {
        startCountdown(seconds: preset.seconds, label: preset.title)
    }

    /// Configures and starts a countdown of `seconds` (`10...28800`) and displays the floating HUD.
    public func startCountdown(seconds: Int, label: String) {
        model.configureCountdown(
            seconds: seconds,
            label: label,
            nowMs: nowMsProvider(),
            autoStart: true,
            driver: driver
        )
        let snap = model.snapshot()
        log?.write(.info, "floating_timer mode=countdown state=running target_ms=\(snap.targetMs)")
        notifyState(snap, announce: true)
    }

    /// Switches to Stopwatch mode and starts counting immediately on the floating HUD.
    public func startStopwatch() {
        let now = nowMsProvider()
        if model.mode != .stopwatch {
            model.switchMode(.stopwatch, nowMs: now, driver: driver)
        }
        model.start(nowMs: now, driver: driver)
        let snap = model.snapshot()
        log?.write(.info, "floating_timer mode=stopwatch state=running")
        notifyState(snap, announce: true)
    }

    /// Toggles between running and paused states.
    public func togglePlayPause() {
        model.togglePlayPause(nowMs: nowMsProvider(), driver: driver)
        let snap = model.snapshot()
        log?.write(.info, "floating_timer mode=\(snap.mode.rawValue) state=\(snap.state.rawValue)")
        notifyState(snap, announce: true)
    }

    /// Resets the current mode to its initial value and stops ticking.
    public func reset() {
        model.reset(driver: driver)
        let snap = model.snapshot()
        log?.write(.info, "floating_timer mode=\(snap.mode.rawValue) state=idle")
        notifyState(snap, announce: true)
    }

    /// Extends (or trims) the active countdown by `seconds` (for example `+60` or `+300`).
    public func extend(seconds: Int) {
        model.extend(deltaSeconds: seconds, driver: driver)
        let snap = model.snapshot()
        log?.write(.info, "floating_timer mode=\(snap.mode.rawValue) remaining_ms=\(snap.remainingMs)")
        notifyState(snap, announce: true)
    }

    /// Records a lap in Stopwatch mode (up to 20 laps).
    @discardableResult
    public func recordLap() -> Bool {
        let recorded = model.recordLap(driver: driver)
        if recorded {
            let snap = model.snapshot()
            log?.write(.info, "floating_timer mode=stopwatch laps=\(snap.lapCount)")
            notifyState(snap, announce: true)
        }
        return recorded
    }

    /// Switches cleanly between `.countdown` and `.stopwatch` modes.
    public func switchMode(_ newMode: FloatingTimerMode) {
        model.switchMode(newMode, nowMs: nowMsProvider(), driver: driver)
        let snap = model.snapshot()
        log?.write(.info, "floating_timer mode=\(snap.mode.rawValue) state=idle")
        notifyState(snap, announce: true)
    }

    /// Advances the timer using the monotonic clock provider. After a wake the first tick carries the whole
    /// sleep at once, so a countdown that ran out while asleep completes once on that tick.
    public func tick() {
        model.tick(nowMs: nowMsProvider(), driver: driver)
        let snap = model.snapshot()
        if snap.justCompleted {
            log?.write(.info, "floating_timer mode=countdown state=completed")
            notifyState(snap, announce: true)
        } else {
            onStateChange?(snap, driver.isShown)
        }
    }

    /// Stops ticking, hides the HUD, and releases callbacks on app shutdown.
    public func shutdown() {
        driver.onTogglePlayPause = nil
        driver.onExtend1m = nil
        driver.onExtend5m = nil
        driver.onReset = nil
        driver.onModeOrLap = nil
        driver.onHide = nil
        driver.onTick = nil
        model.shutdown(driver: driver)
        onStateChange = nil
        onStatus = nil
    }

    private func handleModeOrLapButton() {
        if model.mode == .stopwatch && model.state == .running {
            _ = recordLap()
        } else {
            let nextMode: FloatingTimerMode = model.mode == .countdown ? .stopwatch : .countdown
            switchMode(nextMode)
        }
    }

    private func notifyState(_ snap: FloatingTimerSnapshot, announce: Bool) {
        onStateChange?(snap, driver.isShown)
        if announce {
            onStatus?(snap.statusText)
        }
    }

    /// `systemUptime` and `CLOCK_UPTIME_RAW` stop while the Mac sleeps, which made a countdown end late by the
    /// whole sleep; `CLOCK_MONOTONIC_RAW` keeps counting through sleep (`man clock_gettime`).
    private static func defaultNowMs() -> Int64 {
        sleepCountingMilliseconds(fromNanoseconds: clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW))
    }

    static func sleepCountingMilliseconds(fromNanoseconds nanoseconds: UInt64) -> Int64 {
        Int64(clamping: nanoseconds / nanosecondsPerMillisecond)
    }

    private static let nanosecondsPerMillisecond: UInt64 = 1_000_000
}
