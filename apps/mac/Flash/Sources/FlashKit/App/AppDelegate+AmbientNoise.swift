import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Offline Synthesized Ambient Focus Noise Mixer controller stored on `model`.
    public var ambientNoise: AmbientNoiseController? {
        get { model.ambientNoise }
        set { model.ambientNoise = newValue }
    }

    /// Wires Offline Ambient Focus Noise Mixer into `AppDelegate` with zero audio hardware while off.
    func wireAmbientNoise(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any AmbientNoiseDriver
        if isRecordMode {
            driver = RecordingAmbientNoiseDriver()
        } else {
            driver = LiveAmbientNoiseDriver()
        }
        let mixer = AmbientNoiseController(
            driver: driver,
            log: services.log
        )
        mixer.onStateChange = { [weak self] snapshot in
            self?.model.isAmbientNoiseVisible = snapshot.isShown
            self?.model.isAmbientNoisePlaying = snapshot.isPlaying
            self?.model.ambientNoiseSummary = self?.ambientNoise?.summaryText ?? "Ambient \u{00B7} Off"
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                let playFlag = snapshot.isPlaying ? 1 : 0
                let presetRaw = snapshot.activePreset?.rawValue ?? "custom"
                self?.probe.write(
                    "ambient_noise shown=\(shownFlag) playing=\(playFlag) preset=\(presetRaw) master=\(snapshot.levels.master)"
                )
            }
        }
        mixer.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        ambientNoise = mixer
        model.isAmbientNoiseVisible = mixer.isShown
        model.isAmbientNoisePlaying = mixer.isPlaying
        model.ambientNoiseSummary = mixer.summaryText
    }

    /// Toggles the Ambient Focus Noise mini mixer HUD visibility.
    public func toggleAmbientNoisePanel() {
        _ = ambientNoise?.togglePanel()
    }

    /// Toggles ambient noise audio playback on or off.
    public func toggleAmbientNoisePlayback() {
        _ = ambientNoise?.togglePlayPause()
    }

    /// Applies an ambient preset and starts playback if currently paused.
    public func selectAmbientNoisePreset(_ preset: AmbientPreset) {
        ambientNoise?.selectPreset(preset)
        if ambientNoise?.isPlaying == false {
            _ = ambientNoise?.togglePlayPause()
        }
    }

    /// Stops audio hardware, invalidates timers, hides panel, and clears references on app shutdown.
    func shutdownAmbientNoise() {
        ambientNoise?.shutdown()
        ambientNoise = nil
        model.isAmbientNoiseVisible = false
        model.isAmbientNoisePlaying = false
        model.ambientNoiseSummary = AmbientNoiseModel().summaryText
    }
}
