import Foundation

/// Coordinates `MonitorBrightnessModel`, `MonitorBrightnessDriver`, and atomic persistence store
/// with strict `25%..100%` blackout protection, zero-dimmer idle state at `100%`, and numeric-only logging.
@MainActor
public final class MonitorBrightnessController {
    public let model: MonitorBrightnessModel
    private let driver: any MonitorBrightnessDriver
    private let store: any MonitorBrightnessStore
    private let log: LogSink?

    /// Invoked whenever visibility, display levels, sync state, or active dimmer count changes.
    public var onStateChange: (@MainActor (MonitorBrightnessSnapshot, String) -> Void)?
    /// Invoked with a short privacy-safe status message (never contains monitor names or serial numbers).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var activeDimmerCount: Int {
        driver.activeDimmerCount
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: MonitorBrightnessModel = MonitorBrightnessModel(),
        driver: any MonitorBrightnessDriver,
        store: any MonitorBrightnessStore = MemoryMonitorBrightnessStore(),
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.store = store
        self.log = log

        driver.onSelectIndex = { [weak self] idx in self?.selectIndex(idx) }
        driver.onSetBrightness = { [weak self] id, pct in self?.setBrightness(displayID: id, percent: pct) }
        driver.onStepBrightness = { [weak self] delta in self?.stepSelected(delta: delta) }
        driver.onMoveSelection = { [weak self] down in
            if down {
                _ = self?.selectNext()
            } else {
                _ = self?.selectPrevious()
            }
        }
        driver.onApplyPreset = { [weak self] preset in self?.applyPreset(preset) }
        driver.onToggleSync = { [weak self] in self?.toggleSync() }
        driver.onResetAll = { [weak self] in self?.resetAll() }
        driver.onDisplaysChanged = { [weak self] in self?.handleDisplaysChanged() }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the Monitor Brightness HUD open or closed.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Discovers attached displays, merges persisted privacy-safe levels, applies any restored
    /// brightness overrides, syncs dimmers, and shows the HUD.
    public func show() {
        let config = store.load()
        let attached = driver.listDisplays()
        let attachedLevels = Dictionary(uniqueKeysWithValues: attached.map { ($0.displayID, $0.brightnessPercent) })
        model.load(displays: attached, config: config, shown: true)
        applySavedOverrides(attachedLevels: attachedLevels)
        driver.syncDimmerPanels(for: model.displays)
        let snap = model.snapshot(activeDimmerCount: driver.activeDimmerCount)
        driver.showOrUpdate(snapshot: snap)
        emit(snap, action: "open")
    }

    /// Re-scans attached displays after display hotplug/rearrangement, reapplies saved levels,
    /// updates dimmer panel frames/lifecycle, and refreshes the HUD if open.
    public func handleDisplaysChanged() {
        let config = store.load()
        let attached = driver.listDisplays()
        let attachedLevels = Dictionary(uniqueKeysWithValues: attached.map { ($0.displayID, $0.brightnessPercent) })
        model.load(displays: attached, config: config, shown: driver.isShown)
        applySavedOverrides(attachedLevels: attachedLevels)
        driver.syncDimmerPanels(for: model.displays)
        let snap = model.snapshot(activeDimmerCount: driver.activeDimmerCount)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: "displays_changed")
    }

    /// Closes the HUD panel without running any timers (dimmers stay active only for displays < 100%).
    public func hide() {
        driver.hideOverlay()
        model.setShown(false)
        let snap = model.snapshot(activeDimmerCount: driver.activeDimmerCount)
        emit(snap, action: "hide")
    }

    /// Sets brightness (`25...100%`) for `displayID` (or all displays when `Sync All` is on).
    public func setBrightness(displayID: UInt32, percent: Int) {
        ensureDisplaysLoadedIfNeeded()
        let changed = model.setBrightness(displayID: displayID, percent: percent)
        guard !changed.isEmpty else { return }
        applyAndPersist(changed: changed, action: "set_brightness")
    }

    /// Steps the selected display (or all displays when synced) by `delta`.
    public func stepSelected(delta: Int) {
        ensureDisplaysLoadedIfNeeded()
        let changed = model.stepSelected(delta: delta)
        guard !changed.isEmpty else { return }
        applyAndPersist(changed: changed, action: "step")
    }

    /// Applies one of the 4 quick presets (`Day 100%`, `Studio 80%`, `Evening 60%`, `Night 35%`).
    public func applyPreset(_ preset: MonitorBrightnessPreset) {
        ensureDisplaysLoadedIfNeeded()
        let changed = model.applyPreset(preset)
        guard !changed.isEmpty else { return }
        applyAndPersist(changed: changed, action: "preset")
    }

    /// Toggles `Sync All Displays`, aligning all displays to the selected display when enabled.
    public func toggleSync() {
        ensureDisplaysLoadedIfNeeded()
        let changed = model.toggleSync()
        for item in changed {
            _ = driver.applyBrightness(for: item)
        }
        driver.syncDimmerPanels(for: model.displays)
        store.save(model.currentConfig())
        let snap = model.snapshot(activeDimmerCount: driver.activeDimmerCount)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: "toggle_sync")
    }

    /// Resets every attached display to `100%` and destroys all click-through dimmer panels.
    public func resetAll() {
        ensureDisplaysLoadedIfNeeded()
        let changed = model.resetAll()
        for item in changed {
            _ = driver.applyBrightness(for: item)
        }
        driver.clearAllDimmers()
        store.save(model.currentConfig())
        let snap = model.snapshot(activeDimmerCount: driver.activeDimmerCount)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: "reset_all")
    }

    @discardableResult
    public func selectNext() -> Int {
        let idx = model.selectNext()
        renderIfShown()
        return idx
    }

    @discardableResult
    public func selectPrevious() -> Int {
        let idx = model.selectPrevious()
        renderIfShown()
        return idx
    }

    public func selectIndex(_ index: Int) {
        guard model.selectIndex(index) else { return }
        renderIfShown()
    }

    /// Unconditionally resets all software dimmers, destroys the HUD panel, and clears callbacks on shutdown.
    public func shutdown() {
        driver.onSelectIndex = nil
        driver.onSetBrightness = nil
        driver.onStepBrightness = nil
        driver.onMoveSelection = nil
        driver.onApplyPreset = nil
        driver.onToggleSync = nil
        driver.onResetAll = nil
        driver.onDisplaysChanged = nil
        driver.onClose = nil
        driver.tearDown()
        model.clearForShutdown()
        onStateChange = nil
        onStatus = nil
    }

    private func ensureDisplaysLoadedIfNeeded() {
        if model.displays.isEmpty {
            let config = store.load()
            let attached = driver.listDisplays()
            let attachedLevels = Dictionary(
                uniqueKeysWithValues: attached.map { ($0.displayID, $0.brightnessPercent) }
            )
            model.load(displays: attached, config: config, shown: driver.isShown)
            applySavedOverrides(attachedLevels: attachedLevels)
        }
    }

    private func applySavedOverrides(attachedLevels: [UInt32: Int]) {
        for display in model.displays where display.brightnessPercent != attachedLevels[display.displayID] {
            _ = driver.applyBrightness(for: display)
        }
    }

    private func applyAndPersist(changed: [MonitorDisplayItem], action: String) {
        for item in changed {
            _ = driver.applyBrightness(for: item)
        }
        driver.syncDimmerPanels(for: model.displays)
        store.save(model.currentConfig())
        let snap = model.snapshot(activeDimmerCount: driver.activeDimmerCount)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: action)
    }

    private func renderIfShown() {
        guard driver.isShown else { return }
        let snap = model.snapshot(activeDimmerCount: driver.activeDimmerCount)
        driver.showOrUpdate(snapshot: snap)
        onStateChange?(snap, "select")
    }

    private func emit(_ snap: MonitorBrightnessSnapshot, action: String) {
        let shownFlag = snap.isShown ? 1 : 0
        let syncedFlag = snap.isSynced ? 1 : 0
        log?.write(
            .info,
            "monitor_brightness shown=\(shownFlag) displays=\(snap.displays.count) synced=\(syncedFlag) action=\(action)"
        )
        onStateChange?(snap, action)
    }
}
