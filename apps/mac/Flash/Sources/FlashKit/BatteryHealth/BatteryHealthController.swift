import Foundation

/// Coordinates `BatteryHealthModel`, atomic JSON `BatteryHealthStore`, and `BatteryHealthDriver`.
/// Zero timers and zero panels while hidden with charge target Off; logs numeric counters only
/// (`battery_health shown=... pct=... charging=... target=... reached=...`).
@MainActor
public final class BatteryHealthController {
    public let model: BatteryHealthModel
    private let store: any BatteryHealthStore
    private let driver: any BatteryHealthDriver
    private let log: LogSink?

    /// Invoked whenever visibility, telemetry, or charge-target state changes.
    public var onStateChange: (@MainActor (BatteryHealthSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner (never contains serial numbers or hardware IDs).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var chargeTarget: BatteryChargeTarget {
        model.config.chargeTarget
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        store: any BatteryHealthStore = InMemoryBatteryHealthStore(),
        driver: any BatteryHealthDriver,
        log: LogSink? = nil
    ) {
        self.store = store
        self.model = BatteryHealthModel(config: store.load())
        self.driver = driver
        self.log = log

        driver.onSelectTarget = { [weak self] target in self?.selectChargeTarget(target) }
        driver.onRefresh = { [weak self] in _ = self?.refresh() }
        driver.onClose = { [weak self] in self?.hide() }
        driver.onTimerTick = { [weak self] in _ = self?.refresh() }

        // Only arm the 60s timer at startup if the user explicitly persisted an active charge target.
        reconcileTimer()
    }

    /// Toggles the Battery Health HUD visibility.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Shows the HUD, performs an immediate read-only refresh, and arms the low-frequency timer.
    public func show() {
        let triggered = model.applyReading(driver.readBattery())
        let snap = model.snapshot(isShown: true, justTriggeredTargetAlert: triggered)
        driver.showOrUpdate(snapshot: snap)
        reconcileTimer()
        logState(snap)
        onStateChange?(snap)
        if triggered {
            onStatus?(snap.targetBannerText ?? "Charge target reached")
        }
    }

    /// Hides the HUD panel and stops the refresh timer unless a charge target alert is active.
    public func hide() {
        driver.hide()
        reconcileTimer()
        let snap = model.snapshot(isShown: false)
        logState(snap)
        onStateChange?(snap)
    }

    /// Refreshes read-only IOKit battery telemetry on demand or on 60s timer tick.
    @discardableResult
    public func refresh() -> BatteryHealthSnapshot {
        let triggered = model.applyReading(driver.readBattery())
        let snap = model.snapshot(isShown: driver.isShown, justTriggeredTargetAlert: triggered)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        if triggered {
            onStatus?(snap.targetBannerText ?? "Charge target reached")
        }
        return snap
    }

    /// Updates and persists the user's charge-target reminder threshold (`Off / 75% / 80% / 85% / 90%`).
    public func selectChargeTarget(_ target: BatteryChargeTarget) {
        model.setChargeTarget(target)
        store.save(model.config)
        let triggered = model.applyReading(driver.readBattery())
        let snap = model.snapshot(isShown: driver.isShown, justTriggeredTargetAlert: triggered)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        reconcileTimer()
        logState(snap)
        onStateChange?(snap)
        if triggered {
            onStatus?(snap.targetBannerText ?? "Charge target reached")
        } else {
            onStatus?(target == .off ? "Charge target alert off" : "Charge target set to \(target.title)")
        }
    }

    /// Quick toggle for the popular `80%` battery-longevity charge target alert.
    @discardableResult
    public func toggleTarget80() -> BatteryChargeTarget {
        let next: BatteryChargeTarget = (model.config.chargeTarget == .pct80) ? .off : .pct80
        selectChargeTarget(next)
        return next
    }

    /// Stops timers, destroys the panel, and clears all callbacks cleanly on app shutdown.
    public func shutdown() {
        driver.onSelectTarget = nil
        driver.onRefresh = nil
        driver.onClose = nil
        driver.onTimerTick = nil
        driver.tearDown()
        onStateChange = nil
        onStatus = nil
    }

    private func reconcileTimer() {
        let shouldRun = driver.isShown || model.config.chargeTarget != .off
        driver.setRefreshTimerActive(shouldRun)
    }

    private func logState(_ snap: BatteryHealthSnapshot) {
        let shownFlag = snap.isShown ? 1 : 0
        let chargingFlag = snap.reading.isCharging ? 1 : 0
        let reachedFlag = snap.isTargetReached ? 1 : 0
        log?.write(
            .info,
            "battery_health shown=\(shownFlag) pct=\(snap.reading.currentPercent) charging=\(chargingFlag) target=\(snap.chargeTarget.rawValue) reached=\(reachedFlag)"
        )
    }
}
