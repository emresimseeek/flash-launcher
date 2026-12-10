import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Quick Animated GIF Screen Recorder HUD controller stored on `model`.
    public var screenRecorder: ScreenRecorderController? {
        get { model.screenRecorder }
        set { model.screenRecorder = newValue }
    }

    /// Wires Quick Animated GIF Screen Recorder into `AppDelegate` with zero idle timers or panels.
    func wireScreenRecorder(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any ScreenRecorderDriver
        if isRecordMode {
            driver = RecordingScreenRecorderDriver()
        } else {
            driver = LiveScreenRecorderDriver()
        }
        let recorder = ScreenRecorderController(
            driver: driver,
            log: services.log
        )
        recorder.onStateChange = { [weak self] snapshot, action in
            self?.model.isScreenRecorderVisible = snapshot.isShown
            self?.model.isScreenRecordingActive =
                snapshot.state == .recording || snapshot.state == .countdown
            self?.model.screenRecorderSummary =
                self?.screenRecorder?.summaryText ?? ScreenRecorderModel().summaryText
            if isRecordMode {
                let line =
                    "screen_recorder state=\(snapshot.state.rawValue) frames=\(snapshot.capturedFrameCount)"
                    + " fps=\(snapshot.fps.rawValue) bytes=\(snapshot.savedFileBytes) action=\(action)"
                self?.probe.write(line)
            }
        }
        recorder.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        screenRecorder = recorder
        model.isScreenRecorderVisible = recorder.isShown
        model.isScreenRecordingActive = false
        model.screenRecorderSummary = recorder.summaryText
    }

    /// Toggles the Quick Animated GIF Screen Recorder HUD visibility.
    public func toggleScreenRecorderHud() {
        _ = screenRecorder?.toggleHud()
    }

    /// Starts or stops recording (opens HUD when starting so the live `REC` badge is visible).
    public func toggleScreenRecorderCapture() {
        guard let recorder = screenRecorder else { return }
        if !recorder.isShown {
            recorder.show()
        }
        recorder.toggleRecording()
    }

    /// Unconditionally stops timers, clears frame buffers, tears down HUD, and clears references.
    func shutdownScreenRecorder() {
        screenRecorder?.shutdown()
        screenRecorder = nil
        model.isScreenRecorderVisible = false
        model.isScreenRecordingActive = false
        model.screenRecorderSummary = ScreenRecorderModel().summaryText
    }
}
