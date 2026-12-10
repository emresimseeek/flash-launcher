import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Global Mic Mute controller stored on `model`.
    public var micMute: MicMuteController? {
        get { model.micMute }
        set { model.micMute = newValue }
    }

    /// Wires the Global Mic Mute controller into `AppDelegate` with zero idle polling.
    func wireMicMute(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any MicMuteDriver
        let indicator: any MicMuteIndicator
        if isRecordMode {
            driver = RecordingMicMuteDriver()
            indicator = RecordingMicMuteIndicator()
        } else {
            driver = CoreAudioMicMuteDriver()
            indicator = MicMuteOverlayPanel()
        }
        let mic = MicMuteController(
            driver: driver,
            indicator: indicator,
            log: services.log
        )
        mic.onStateChange = { [weak self] state in
            self?.model.isMicMuted = state.isMuted
            if isRecordMode {
                self?.probe.write("mic_mute muted=\(state.isMuted ? 1 : 0)")
            }
        }
        mic.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        micMute = mic
        model.isMicMuted = mic.isMuted
    }

    /// Toggles the default microphone mute state and updates the floating LED indicator.
    public func toggleMicMute() {
        _ = micMute?.toggle()
    }

    /// Explicitly applies the requested microphone mute state without flipping an already-muted mic live.
    public func setMicMuted(_ muted: Bool) {
        _ = micMute?.setMuted(muted)
    }

    /// Reads the live default microphone mute state so menu toggles never display stale state.
    public func refreshMicMute() {
        _ = micMute?.refresh()
    }

    /// Hides the LED indicator and safely restores unmute if Flash itself muted the mic.
    func shutdownMicMute() {
        micMute?.shutdown()
        micMute = nil
        model.isMicMuted = false
    }
}
