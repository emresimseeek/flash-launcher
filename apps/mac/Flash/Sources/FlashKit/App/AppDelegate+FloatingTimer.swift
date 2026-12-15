import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Floating Timer & Stopwatch HUD controller stored on `model`.
    public var floatingTimer: FloatingTimerController? {
        get { model.floatingTimer }
        set { model.floatingTimer = newValue }
    }

    /// Wires Floating Timer & Stopwatch HUD into `AppDelegate` with zero timers while off or paused.
    func wireFloatingTimer(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any FloatingTimerDriver
        if isRecordMode {
            driver = RecordingFloatingTimerDriver()
        } else {
            driver = LiveFloatingTimerDriver()
        }
        let timerHud = FloatingTimerController(
            driver: driver,
            log: services.log
        )
        timerHud.onStateChange = { [weak self] snapshot, isShown in
            self?.model.isFloatingTimerVisible = isShown
            self?.model.floatingTimerSummary = snapshot.statusText
            self?.model.widgetLiveCoordinator?.syncTimer(snapshot: snapshot)
            if isRecordMode {
                let shownFlag = isShown ? 1 : 0
                self?.probe.write(
                    "floating_timer shown=\(shownFlag) mode=\(snapshot.mode.rawValue) state=\(snapshot.state.rawValue)"
                )
            }
        }
        timerHud.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        floatingTimer = timerHud
        model.isFloatingTimerVisible = timerHud.isShown
        model.floatingTimerSummary = timerHud.summaryText
    }

    /// Toggles the Floating Timer & Stopwatch HUD pill visibility.
    public func toggleFloatingTimer() {
        _ = floatingTimer?.toggleHud()
    }

    /// Starts a named countdown preset (`Break 5m`, `Sprint 15m`, `Focus 25m`, `Deep 45m`) on the floating HUD.
    public func startFloatingTimerPreset(_ preset: FloatingTimerPreset) {
        floatingTimer?.startPreset(preset)
    }

    /// Starts the floating stopwatch immediately.
    public func startFloatingStopwatch() {
        floatingTimer?.startStopwatch()
    }

    /// Toggles play/pause on the active floating timer.
    public func toggleFloatingTimerPlayPause() {
        floatingTimer?.togglePlayPause()
    }

    /// Extends the active floating countdown by `seconds`.
    public func extendFloatingTimer(seconds: Int) {
        floatingTimer?.extend(seconds: seconds)
    }

    /// Resets the floating timer or stopwatch.
    public func resetFloatingTimer() {
        floatingTimer?.reset()
    }

    /// Stops any active timer, hides the pill, and clears references on app shutdown.
    func shutdownFloatingTimer() {
        floatingTimer?.shutdown()
        floatingTimer = nil
        model.isFloatingTimerVisible = false
        model.floatingTimerSummary = FloatingTimerModel().formatStatus()
    }
}
