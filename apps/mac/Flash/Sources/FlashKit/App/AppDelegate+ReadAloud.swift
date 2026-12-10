import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Native Offline Read Aloud controller stored on `model`.
    public var readAloud: ReadAloudController? {
        get { model.readAloud }
        set { model.readAloud = newValue }
    }

    /// Wires Native Offline Read Aloud into `AppDelegate` with lazy `AVSpeechSynthesizer` creation
    /// and zero idle timers.
    func wireReadAloud(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any ReadAloudDriver
        let hud: any ReadAloudHUD
        if isRecordMode {
            driver = RecordingReadAloudDriver()
            hud = RecordingReadAloudHUD()
        } else {
            driver = AVSpeechReadAloudDriver()
            hud = ReadAloudOverlayPanel()
        }
        let speech = ReadAloudController(
            driver: driver,
            hud: hud,
            log: services.log
        )
        speech.onStateChange = { [weak self] snapshot in
            self?.model.isReadingAloud = snapshot.isActive
            if isRecordMode {
                self?.probe.write(
                    "read_aloud state=\(snapshot.state.rawValue) words=\(snapshot.wordCount) rate=\(snapshot.rateLabel)"
                )
            }
        }
        speech.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        readAloud = speech
        model.isReadingAloud = speech.isActive
    }

    /// Reads the frontmost app's selected text aloud, falling back to clipboard text no privacy marker
    /// covers when no selection is available.
    public func readAloudSelectedOrClipboard(frontOverride: FrontApp? = nil) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        if !isRecordMode || frontOverride != nil {
            let front = frontOverride ?? resolveReadAloudFrontApp()
            if let front, let reader = lookupSelectionReader {
                let allowCopy = selectionEntry?.copyFallbackEnabled ?? false
                reader.read(front: front, allowCopy: allowCopy) { [weak self] result in
                    self?.handleReadAloudSelectionResult(result)
                }
                return
            }
        }
        speakReadAloudClipboardFallback()
    }

    /// Pure routing of a `SelectionRead` result into Read Aloud, with clipboard fallback when no text is selected.
    public func handleReadAloudSelectionResult(_ result: SelectionRead) {
        switch result {
        case .text(let text, _, _):
            if !ReadAloudModel.sanitizeForSpeech(text).isEmpty {
                _ = readAloud?.speak(text: text)
                return
            }
            speakReadAloudClipboardFallback()
        case .miss(.secure):
            controller?.showTransientMessage("Cannot read selected text from a secure field.")
        case .miss(.tooLong):
            controller?.showTransientMessage("The selection is too long to read aloud.")
        case .miss:
            speakReadAloudClipboardFallback()
        }
    }

    /// Reads plain text that no privacy marker covers from the pasteboard, or the latest clipboard clip,
    /// when selection is unavailable.
    public func readAloudClipboardFallbackText() -> String? {
        let pasteboard = services.pasteboard.readPlainTextAndTypes()
        // The markers that keep a copy out of clipboard history keep it from being spoken too, except
        // Flash's own marker: Flash puts it on the user's own copy when it writes that copy back after
        // a paste, so alone it does not make the copy private. It is dropped before the check rather
        // than matched after it, because the check names only the first marker it finds.
        if ClipMarkers.skipReason([pasteboard.types.filter { $0 != ClipMarkers.own }]) != nil {
            return nil
        }
        if let text = pasteboard.text, !ReadAloudModel.sanitizeForSpeech(text).isEmpty {
            return text
        }
        if let latest = model.latestClipboardText, !ReadAloudModel.sanitizeForSpeech(latest).isEmpty {
            return latest
        }
        return nil
    }

    /// Stops any active Read Aloud speech and hides the floating HUD capsule.
    public func stopReadAloud() {
        readAloud?.stop()
    }

    /// Stops speech cleanly and clears Read Aloud references during `AppDelegate.shutdown()`.
    func shutdownReadAloud() {
        readAloud?.shutdown()
        readAloud = nil
        model.isReadingAloud = false
    }

    private func speakReadAloudClipboardFallback() {
        let fallback = readAloudClipboardFallbackText()
        _ = readAloud?.speak(text: fallback)
    }

    private func resolveReadAloudFrontApp() -> FrontApp? {
        if let pid = controller?.shownOverPid {
            return FrontApp(pid: pid, name: controller?.shownOverApp ?? "")
        }
        return FrontApp.frontmost()
    }
}
