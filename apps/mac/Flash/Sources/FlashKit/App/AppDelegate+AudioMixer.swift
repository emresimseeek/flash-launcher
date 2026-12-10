import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Audio Device Mixer HUD controller stored on `model`.
    public var audioMixer: AudioMixerController? {
        get { model.audioMixer }
        set { model.audioMixer = newValue }
    }

    /// Wires Audio Device Mixer into `AppDelegate` with zero idle panels, timers, or listeners.
    func wireAudioMixer(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any AudioMixerDriver
        if isRecordMode {
            driver = RecordingAudioMixerDriver()
        } else {
            driver = LiveAudioMixerDriver()
        }
        let mixer = AudioMixerController(
            driver: driver,
            log: services.log
        )
        mixer.onStateChange = { [weak self] snapshot, action in
            self?.model.isAudioMixerVisible = snapshot.isShown
            self?.model.audioMixerSummary = self?.audioMixer?.summaryText ?? AudioMixerModel().summaryText
            if action == "mute" || action == "set_default" || action == "refresh" || action == "open" {
                self?.refreshMicMute()
            }
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                self?.probe.write(
                    "audio_mixer shown=\(shownFlag) outputs=\(snapshot.outputs.count) inputs=\(snapshot.inputs.count) action=\(action)"
                )
            }
        }
        mixer.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        audioMixer = mixer
        model.isAudioMixerVisible = mixer.isShown
        model.audioMixerSummary = mixer.summaryText
    }

    /// Toggles the Audio Device Mixer HUD visibility.
    public func toggleAudioMixer() {
        _ = audioMixer?.toggle()
    }

    /// Opens the Audio Device Mixer directly on the requested Outputs or Inputs tab.
    public func openAudioMixerTab(_ tab: AudioMixerTab) {
        audioMixer?.show(tab: tab)
    }

    /// Unconditionally removes listeners, tears down panel, and clears references on shutdown.
    func shutdownAudioMixer() {
        audioMixer?.shutdown()
        audioMixer = nil
        model.isAudioMixerVisible = false
        model.audioMixerSummary = AudioMixerModel().summaryText
    }
}
