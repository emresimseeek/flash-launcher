import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Calm Break & Guided Box-Breathing Multi-Monitor Curtain controller stored on `model`.
    public var breakCurtain: BreakCurtainController? {
        get { model.breakCurtain }
        set { model.breakCurtain = newValue }
    }

    /// Wires Calm Break Curtain into `AppDelegate` with zero timers, zero windows, and zero observers while off.
    func wireBreakCurtain(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any BreakCurtainDriver
        if isRecordMode {
            driver = RecordingBreakCurtainDriver()
        } else {
            driver = MultiScreenBreakCurtainDriver()
        }
        let curtain = BreakCurtainController(
            driver: driver,
            log: services.log
        )
        curtain.onStateChange = { [weak self] snapshot in
            self?.model.isBreakCurtainActive = snapshot.isActive
            self?.model.breakCurtainSummary = self?.breakCurtain?.summaryText ?? "Calm Break \u{00B7} Off"
            if isRecordMode {
                let activeFlag = snapshot.isActive ? 1 : 0
                let presetRaw = snapshot.preset.rawValue
                self?.probe.write(
                    "break_curtain active=\(activeFlag) preset=\(presetRaw) duration=\(snapshot.totalSeconds)"
                )
            }
        }
        curtain.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        breakCurtain = curtain
        model.isBreakCurtainActive = curtain.isActive
        model.breakCurtainSummary = curtain.summaryText
    }

    /// Toggles the Calm Break curtain (starts 20s Eye Rest if off, skips immediately if on).
    public func toggleBreakCurtain() {
        _ = breakCurtain?.toggle(preset: .eyeRest20s)
    }

    /// Starts a Calm Break using the selected `preset`.
    public func startBreakCurtain(preset: BreakPreset) {
        _ = breakCurtain?.start(preset: preset)
    }

    /// Immediately skips any active Calm Break curtain.
    public func skipBreakCurtain() {
        breakCurtain?.skip()
    }

    /// Tears down all break curtains, timers, observers, and references on app shutdown.
    func shutdownBreakCurtain() {
        breakCurtain?.shutdown()
        breakCurtain = nil
        model.isBreakCurtainActive = false
        model.breakCurtainSummary = BreakCurtainModel().summaryText
    }
}
