import Foundation

/// Coordinates `KeyVisualizerModel` and `KeyVisualizerDriver` with strict privacy guarantees:
/// never logs or persists any keystroke, character, shortcut combo, app name, or window title.
/// Logs only `enabled`, `mode`, and `capsules` count.
@MainActor
public final class KeyVisualizerController {
    public let model: KeyVisualizerModel
    private let driver: any KeyVisualizerDriver
    private let nowMs: @MainActor () -> Int64
    private let log: LogSink?

    /// Invoked whenever enabled state, mode, protected shield, or capsules change.
    public var onStateChange: (@MainActor (KeyVisualizerSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner (never contains keystrokes).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isEnabled: Bool {
        model.isEnabled
    }

    public var mode: KeyVisualizerMode {
        model.mode
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: KeyVisualizerModel = KeyVisualizerModel(),
        driver: any KeyVisualizerDriver,
        nowMs: @escaping @MainActor () -> Int64 = {
            Int64(DispatchTime.now().uptimeNanoseconds / 1_000_000)
        },
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.nowMs = nowMs
        self.log = log

        driver.onKeystroke = { [weak self] input, context in
            self?.handleKeystroke(input, context: context)
        }
        driver.onExpiryTick = { [weak self] in
            self?.tickExpiry()
        }
    }

    /// Toggles the Keystroke & Shortcut Visualizer HUD on or off.
    @discardableResult
    public func toggle() -> Bool {
        if model.isEnabled {
            disable()
            return false
        }
        return enable()
    }

    /// Enables monitoring in the current mode (default `.shortcutsOnly`).
    /// Quietly informs the user if Accessibility permission is not yet granted.
    @discardableResult
    public func enable() -> Bool {
        if model.isEnabled {
            return true
        }
        guard driver.startMonitoring() else {
            model.setEnabled(false)
            let snap = model.snapshot()
            logState(snap)
            onStateChange?(snap)
            onStatus?("Accessibility access is needed for Keystroke Visualizer")
            return false
        }
        model.setEnabled(true)
        let snap = model.snapshot()
        driver.render(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
        onStatus?("Keystroke Visualizer On (\(model.mode.title))")
        return true
    }

    /// Disables monitoring, stops all monitors/timers/panels, and wipes RAM capsules immediately.
    public func disable() {
        model.setEnabled(false)
        driver.stopMonitoring()
        let snap = model.snapshot()
        logState(snap)
        onStateChange?(snap)
        onStatus?("Keystroke Visualizer Off")
    }

    /// Switches between `.shortcutsOnly` and `.allKeys` modes.
    @discardableResult
    public func toggleMode() -> KeyVisualizerMode {
        let next = model.toggleMode()
        let snap = model.snapshot()
        if model.isEnabled {
            driver.render(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        onStatus?("Key HUD \u{00B7} \(next.title)")
        return next
    }

    /// Sets the filtering mode explicitly.
    public func setMode(_ newMode: KeyVisualizerMode) {
        guard model.mode != newMode else { return }
        model.setMode(newMode)
        let snap = model.snapshot()
        if model.isEnabled {
            driver.render(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
        onStatus?("Key HUD \u{00B7} \(newMode.title)")
    }

    /// Processes a normalized keystroke against the privacy shield and mode filter.
    public func handleKeystroke(_ input: KeystrokeInput, context: KeyVisualizerContext) {
        guard model.recordKey(input, context: context, nowMs: nowMs()) else {
            return
        }
        let snap = model.snapshot()
        driver.render(snapshot: snap)
        onStateChange?(snap)
    }

    /// Prunes expired capsules and `[Protected]` badges after `1,600 ms` of inactivity.
    public func tickExpiry() {
        guard model.isEnabled, model.pruneExpired(nowMs: nowMs()) else {
            return
        }
        let snap = model.snapshot()
        driver.render(snapshot: snap)
        onStateChange?(snap)
    }

    /// Unconditionally removes monitors, invalidates timers, closes HUD, and wipes RAM state on app exit.
    public func shutdown() {
        driver.onKeystroke = nil
        driver.onExpiryTick = nil
        model.setEnabled(false)
        driver.stopMonitoring()
        onStateChange = nil
        onStatus = nil
    }

    private func logState(_ snap: KeyVisualizerSnapshot) {
        let enabledFlag = snap.isEnabled ? 1 : 0
        log?.write(
            .info,
            "key_visualizer enabled=\(enabledFlag) mode=\(snap.mode.rawValue) capsules=\(snap.capsules.count)"
        )
    }
}
