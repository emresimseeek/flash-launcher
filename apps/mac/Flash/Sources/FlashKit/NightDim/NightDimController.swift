import Foundation

/// Coordinates `NightDimModel` and `NightDimDriver` with privacy-safe logging (enabled, kelvin, dim percent only).
@MainActor
public final class NightDimController {
    public let model: NightDimModel
    private let driver: any NightDimDriver
    private let log: LogSink?

    /// Invoked whenever enabled state, warmth Kelvin, or extra dim percentage changes.
    public var onStateChange: (@MainActor (NightDimSnapshot) -> Void)?
    /// Invoked with a short user-facing status message (counts/kelvin/percent only).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isEnabled: Bool {
        model.isEnabled
    }

    public var warmthKelvin: Int {
        model.warmthKelvin
    }

    public var dimPercent: Int {
        model.dimPercent
    }

    public var statusText: String {
        model.statusText
    }

    public init(
        model: NightDimModel = NightDimModel(),
        driver: any NightDimDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.log = log
    }

    /// Toggles the Night Warmth & Extra Dim overlay on or off.
    /// If toggled on while completely neutral (`6500K` and `0%` dim), applies `.warm` for immediate warmth.
    @discardableResult
    public func toggle() -> Bool {
        if model.isEnabled {
            disable()
            return false
        }
        if model.warmthKelvin == NightDimMetrics.defaultKelvin,
            model.dimPercent == NightDimMetrics.defaultDimPercent
        {
            model.setPreset(.warm)
        }
        enable()
        return true
    }

    /// Enables and applies the current tint across all screens.
    public func enable() {
        model.setEnabled(true)
        syncDriverAndNotify(announceStatus: true)
    }

    /// Disables the overlay and destroys every overlay window immediately.
    public func disable() {
        model.setEnabled(false)
        syncDriverAndNotify(announceStatus: true)
    }

    /// Applies a named preset (`Daylight 6500K`, `Warm 4500K`, `Amber 3400K`, `Night 2700K`).
    /// Selecting `.daylight` cleanly turns the overlay off with zero windows.
    public func setPreset(_ preset: NightDimPreset) {
        model.setPreset(preset)
        if preset == .daylight {
            model.setEnabled(false)
        } else {
            model.setEnabled(true)
        }
        syncDriverAndNotify(announceStatus: true)
    }

    /// Sets colour temperature in Kelvin (`2700...6500`) and updates live overlays if active.
    @discardableResult
    public func setWarmth(kelvin: Int) -> Int {
        let clamped = model.setWarmth(kelvin: kelvin)
        syncDriverAndNotify(announceStatus: model.isEnabled)
        return clamped
    }

    /// Sets extra dim percentage (`0...70`) and updates live overlays if active.
    @discardableResult
    public func setDim(percent: Int) -> Int {
        let clamped = model.setDim(percent: percent)
        syncDriverAndNotify(announceStatus: model.isEnabled)
        return clamped
    }

    /// Steps extra dim percentage by `delta` (clamped to `0...70`), enabling the overlay when stepping dimmer.
    @discardableResult
    public func stepDim(by delta: Int) -> Int {
        let updated = model.stepDim(by: delta)
        if delta > 0 && !model.isEnabled {
            model.setEnabled(true)
        }
        syncDriverAndNotify(announceStatus: true)
        return updated
    }

    /// Steps colour temperature by `delta` Kelvin (`2700...6500`), enabling the overlay when stepping warmer.
    @discardableResult
    public func stepWarmth(by delta: Int) -> Int {
        let updated = model.stepWarmth(by: delta)
        if delta < 0 && !model.isEnabled {
            model.setEnabled(true)
        }
        syncDriverAndNotify(announceStatus: true)
        return updated
    }

    /// Resets to neutral `6500K` / `0%` dim and removes all overlays.
    public func reset() {
        model.reset()
        syncDriverAndNotify(announceStatus: true)
    }

    /// Unconditionally removes all overlays and clears callbacks on app quit.
    public func shutdown() {
        model.setEnabled(false)
        driver.removeAll()
        onStateChange = nil
        onStatus = nil
    }

    private func syncDriverAndNotify(announceStatus: Bool) {
        let snap = model.snapshot()
        if snap.isEnabled {
            driver.apply(tint: snap.tint)
        } else {
            driver.removeAll()
        }
        log?.write(
            .info,
            "night_dim enabled=\(snap.isEnabled ? 1 : 0) kelvin=\(snap.warmthKelvin) dim=\(snap.dimPercent)"
        )
        onStateChange?(snap)
        if announceStatus {
            onStatus?(snap.isEnabled ? snap.statusText : "Night Warmth & Dim Off")
        }
    }
}
