import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Night Warmth & Extra Dim controller stored on `model`.
    public var nightDim: NightDimController? {
        get { model.nightDim }
        set { model.nightDim = newValue }
    }

    /// Wires Night Warmth & Extra Dim into `AppDelegate` with zero windows and zero observers while off.
    func wireNightDim(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any NightDimDriver
        if isRecordMode {
            driver = RecordingNightDimDriver()
        } else {
            driver = MultiScreenNightDimDriver()
        }
        let overlay = NightDimController(
            driver: driver,
            log: services.log
        )
        overlay.onStateChange = { [weak self] snapshot in
            self?.model.isNightDimEnabled = snapshot.isEnabled
            self?.model.nightDimSummary = snapshot.statusText
            if isRecordMode {
                let onFlag = snapshot.isEnabled ? 1 : 0
                self?.probe.write(
                    "night_dim enabled=\(onFlag) kelvin=\(snapshot.warmthKelvin) dim=\(snapshot.dimPercent)"
                )
            }
        }
        overlay.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        nightDim = overlay
        model.isNightDimEnabled = overlay.isEnabled
        model.nightDimSummary = overlay.statusText
    }

    /// Toggles Night Warmth & Extra Dim on or off.
    public func toggleNightDim() {
        _ = nightDim?.toggle()
    }

    /// Applies a named Night Warmth & Extra Dim preset.
    public func applyNightDimPreset(_ preset: NightDimPreset) {
        nightDim?.setPreset(preset)
    }

    /// Adjusts extra dim percentage up (dimmer) or down (brighter) by `NightDimMetrics.dimStep`.
    public func stepNightDim(dimmer: Bool) {
        let delta = dimmer ? NightDimMetrics.dimStep : -NightDimMetrics.dimStep
        _ = nightDim?.stepDim(by: delta)
    }

    /// Adjusts colour temperature warmer or cooler by `NightDimMetrics.kelvinStep`.
    public func stepNightWarmth(warmer: Bool) {
        let delta = warmer ? -NightDimMetrics.kelvinStep : NightDimMetrics.kelvinStep
        _ = nightDim?.stepWarmth(by: delta)
    }

    /// Resets colour temperature and extra dim to neutral daylight (`Off`).
    public func resetNightDim() {
        nightDim?.reset()
    }

    /// Immediately removes every overlay window and clears references on app shutdown.
    func shutdownNightDim() {
        nightDim?.shutdown()
        nightDim = nil
        model.isNightDimEnabled = false
        model.nightDimSummary = NightDimModel().statusText
    }
}
