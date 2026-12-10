import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Floating Webcam-Aligned Teleprompter HUD controller stored on `model`.
    public var teleprompter: TeleprompterController? {
        get { model.teleprompter }
        set { model.teleprompter = newValue }
    }

    /// Wires Floating Teleprompter HUD into `AppDelegate` with zero timers while hidden or paused.
    func wireTeleprompter(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any TeleprompterDriver
        if isRecordMode {
            driver = RecordingTeleprompterDriver()
        } else {
            driver = LiveTeleprompterDriver()
        }
        let pasteboard = services.pasteboard
        let prompter = TeleprompterController(
            driver: driver,
            readClipboard: {
                pasteboard.readPlainTextAndTypes()
            },
            log: services.log
        )
        prompter.onStateChange = { [weak self] snapshot in
            self?.model.isTeleprompterVisible = snapshot.isShown
            self?.model.teleprompterSummary = self?.teleprompter?.summaryText ?? "Teleprompter \u{00B7} Ready"
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                let playingFlag = snapshot.isPlaying ? 1 : 0
                self?.probe.write(
                    "teleprompter shown=\(shownFlag) playing=\(playingFlag) words=\(snapshot.wordCount)"
                )
            }
        }
        prompter.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        teleprompter = prompter
        model.isTeleprompterVisible = prompter.isShown
        model.teleprompterSummary = prompter.summaryText
    }

    /// Toggles the Floating Teleprompter HUD panel visibility.
    public func toggleTeleprompter() {
        _ = teleprompter?.toggle()
    }

    /// Pastes plain text from the clipboard into the Floating Teleprompter (blocking concealed items).
    public func pasteTeleprompterScript() {
        _ = teleprompter?.pasteScriptFromClipboard()
    }

    /// Stops timers, hides the Teleprompter HUD, and clears references cleanly on app shutdown.
    func shutdownTeleprompter() {
        teleprompter?.shutdown()
        teleprompter = nil
        model.isTeleprompterVisible = false
        model.teleprompterSummary = TeleprompterModel().summaryText
    }
}
