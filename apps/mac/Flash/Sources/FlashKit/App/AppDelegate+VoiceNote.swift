import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Local Voice Note & Offline On-Device Dictation HUD controller stored on `model`.
    public var voiceNote: VoiceNoteController? {
        get { model.voiceNote }
        set { model.voiceNote = newValue }
    }

    /// Wires Local Voice Note into `AppDelegate` with atomic JSON persistence and zero idle audio sessions.
    func wireVoiceNote(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let usesMemoryStore = paths?.switches.usesMemorySettingsStore == true
        let store: any VoiceNoteStore
        if usesMemoryStore || isRecordMode {
            store = MemoryVoiceNoteStore()
        } else if let dataFolder = paths?.dataFolder {
            store = FileVoiceNoteStore(
                fileURL: dataFolder.appending(path: VoiceNoteMetrics.storeFileName)
            )
        } else {
            store = MemoryVoiceNoteStore()
        }

        let driver: any VoiceNoteDriver
        if isRecordMode {
            driver = RecordingVoiceNoteDriver()
        } else {
            driver = LiveVoiceNoteDriver()
        }

        let voice = VoiceNoteController(
            store: store,
            driver: driver,
            log: services.log
        )
        voice.onStateChange = { [weak self] snapshot, action in
            self?.model.isVoiceNoteVisible = snapshot.isShown
            self?.model.isVoiceNoteListening = snapshot.state == .listening
            self?.model.voiceNoteSummary =
                self?.voiceNote?.summaryText ?? VoiceNoteModel().summaryText
            if isRecordMode {
                let line =
                    "voice_note state=\(snapshot.state.rawValue) notes=\(snapshot.notes.count)"
                    + " chars=\(snapshot.liveTranscript.count) action=\(action)"
                self?.probe.write(line)
            }
        }
        voice.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        voiceNote = voice
        model.isVoiceNoteVisible = voice.isShown
        model.isVoiceNoteListening = false
        model.voiceNoteSummary = voice.summaryText
    }

    /// Toggles the Local Voice Note HUD visibility (closing immediately stops the microphone).
    public func toggleVoiceNoteHud() {
        _ = voiceNote?.toggleHud()
    }

    /// Starts or stops on-device dictation (opens HUD when starting so live transcript is visible).
    public func toggleVoiceNoteDictation() {
        guard let voice = voiceNote else { return }
        if !voice.isShown {
            voice.show()
        }
        voice.toggleListening()
    }

    /// Unconditionally stops microphone/speech sessions, tears down HUD, and clears references.
    func shutdownVoiceNote() {
        voiceNote?.shutdown()
        voiceNote = nil
        model.isVoiceNoteVisible = false
        model.isVoiceNoteListening = false
        model.voiceNoteSummary = VoiceNoteModel().summaryText
    }
}
