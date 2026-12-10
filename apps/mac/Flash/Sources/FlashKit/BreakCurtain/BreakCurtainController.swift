import Foundation

/// Coordinates `BreakCurtainModel` and `BreakCurtainDriver` with monotonic uptime ticks and
/// privacy-safe logging (logs `preset`, `durationSeconds`, and `skipped` only).
@MainActor
public final class BreakCurtainController {
    public let model: BreakCurtainModel
    private let driver: any BreakCurtainDriver
    private let nowMs: @MainActor () -> Int64
    private let log: LogSink?

    /// Invoked whenever break state, remaining time, or breathing phase changes.
    public var onStateChange: (@MainActor (BreakCurtainSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner.
    public var onStatus: (@MainActor (String) -> Void)?

    public var isActive: Bool {
        model.isActive
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: BreakCurtainModel = BreakCurtainModel(),
        driver: any BreakCurtainDriver,
        nowMs: @escaping @MainActor () -> Int64 = {
            Int64((ProcessInfo.processInfo.systemUptime * BreakCurtainMetrics.msPerSecondDouble).rounded())
        },
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.nowMs = nowMs
        self.log = log

        driver.onTick = { [weak self] in self?.tick() }
        driver.onExtend = { [weak self] in self?.extend() }
        driver.onSkip = { [weak self] in self?.skip() }
    }

    /// Starts a calm break using `preset` and optional custom duration (clamped to `10...600 s`).
    @discardableResult
    public func start(
        preset: BreakPreset = .eyeRest20s,
        durationSeconds: Int? = nil
    ) -> BreakCurtainSnapshot {
        let snap = model.start(preset: preset, durationSeconds: durationSeconds, nowMs: nowMs())
        driver.showOrUpdate(snapshot: snap)
        log?.write(
            .info,
            "break_curtain start preset=\(snap.preset.rawValue) durationSeconds=\(snap.totalSeconds) skipped=0"
        )
        onStateChange?(snap)
        onStatus?("Calm Break started (\(snap.preset.title))")
        return snap
    }

    /// Toggles the calm break curtain: skips immediately if active, otherwise starts `preset`.
    @discardableResult
    public func toggle(preset: BreakPreset = .eyeRest20s) -> Bool {
        if model.isActive {
            skip()
            return false
        }
        _ = start(preset: preset)
        return true
    }

    /// Extends the active break by `deltaSeconds` (default `+30 s`), clamped to `10...600 s`.
    @discardableResult
    public func extend(deltaSeconds: Int = BreakCurtainMetrics.extendStepSeconds) -> BreakCurtainSnapshot {
        let snap = model.extend(deltaSeconds: deltaSeconds)
        guard snap.isActive else { return snap }
        driver.showOrUpdate(snapshot: snap)
        log?.write(
            .info,
            "break_curtain extend preset=\(snap.preset.rawValue) durationSeconds=\(snap.totalSeconds) skipped=0"
        )
        onStateChange?(snap)
        onStatus?("Extended break (\(snap.remainingFormatted))")
        return snap
    }

    /// Immediately skips and dismisses the break curtain across all displays.
    public func skip() {
        let wasActive = model.isActive
        let presetRaw = model.preset.rawValue
        let duration = model.totalSeconds
        let snap = model.skip()
        driver.tearDown()
        if wasActive {
            log?.write(
                .info,
                "break_curtain end preset=\(presetRaw) durationSeconds=\(duration) skipped=1"
            )
            onStatus?("Calm break skipped")
        }
        onStateChange?(snap)
    }

    /// Advances the active break countdown and tears down cleanly when finished.
    @discardableResult
    public func tick() -> BreakCurtainSnapshot {
        guard model.isActive else {
            return model.snapshot(justCompleted: false)
        }
        let snap = model.tick(nowMs: nowMs())
        if snap.justCompleted {
            driver.tearDown()
            log?.write(
                .info,
                "break_curtain end preset=\(snap.preset.rawValue) durationSeconds=\(snap.totalSeconds) skipped=0"
            )
            onStateChange?(snap)
            onStatus?("Calm break complete")
        } else {
            driver.showOrUpdate(snapshot: snap)
            onStateChange?(snap)
        }
        return snap
    }

    /// Tears down all curtains, timers, observers, and callbacks on app shutdown.
    public func shutdown() {
        driver.onTick = nil
        driver.onExtend = nil
        driver.onSkip = nil
        _ = model.skip()
        driver.tearDown()
        onStateChange = nil
        onStatus = nil
    }
}
