import Foundation

/// Coordinates `VoiceNoteModel`, `VoiceNoteStore`, and `VoiceNoteDriver` with strict on-device-only
/// dictation, instant microphone teardown on stop/hide/`Esc`/`shutdown()`, and numeric/enum-only
/// logging (never logs speech text, saved notes, file paths, or microphone names).
@MainActor
public final class VoiceNoteController {
    public let model: VoiceNoteModel
    private let store: any VoiceNoteStore
    private let driver: any VoiceNoteDriver
    private let log: LogSink?
    private var requestGeneration: UInt64 = 0

    /// Invoked whenever visibility, state, note count, or transcript length changes.
    public var onStateChange: (@MainActor (VoiceNoteSnapshot, String) -> Void)?
    /// Invoked with a short privacy-safe status message.
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var isListeningActive: Bool {
        driver.isListeningActive
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: VoiceNoteModel = VoiceNoteModel(),
        store: any VoiceNoteStore = MemoryVoiceNoteStore(),
        driver: any VoiceNoteDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.store = store
        self.driver = driver
        self.log = log

        model.replaceNotes(store.load())

        driver.onToggleListening = { [weak self] in self?.toggleListening() }
        driver.onCopyText = { [weak self] in self?.copyTranscript() }
        driver.onSaveNote = { [weak self] in _ = self?.saveCurrentNote() }
        driver.onExportMarkdown = { [weak self] in _ = self?.exportMarkdown() }
        driver.onClearTranscript = { [weak self] in self?.clearTranscript() }
        driver.onCopyNote = { [weak self] id in self?.copyNote(id: id) }
        driver.onDeleteNote = { [weak self] id in self?.deleteNote(id: id) }
        driver.onClearAllNotes = { [weak self] in self?.clearAllNotes() }
        driver.onOpenPermissions = { [weak self] in self?.openPrivacySettings() }
        driver.onClose = { [weak self] in self?.stopAndHide() }
        driver.onPartialResult = { [weak self] text in self?.handlePartialResult(text) }
        driver.onFinalResult = { [weak self] text in self?.handleFinalResult(text) }
        driver.onSessionError = { [weak self] message in self?.handleSessionError(message) }
    }

    /// Toggles the Local Voice Note HUD open or closed (closing unconditionally stops the microphone).
    @discardableResult
    public func toggleHud() -> Bool {
        if driver.isShown {
            stopAndHide()
            return false
        }
        show()
        return true
    }

    /// Opens the HUD without activating the microphone.
    public func show() {
        model.setShown(true)
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        emit(snap, action: "open")
    }

    /// Starts or stops offline on-device dictation.
    public func toggleListening() {
        if model.state == .listening || driver.isListeningActive {
            stopListening()
        } else {
            startListening()
        }
    }

    /// Checks microphone/speech permissions and on-device model support, then starts live dictation.
    public func startListening() {
        requestGeneration &+= 1
        let gen = requestGeneration
        driver.checkAvailabilityAndPermissions { [weak self] availability in
            guard let self, self.requestGeneration == gen else { return }
            switch availability {
            case .permissionRequired:
                self.driver.stopListening()
                self.model.enterPermissionRequired()
                self.broadcast(action: "permission_required")
            case .onDeviceUnavailable:
                self.driver.stopListening()
                self.model.enterUnavailable()
                self.broadcast(action: "unavailable")
            case .ready:
                guard self.driver.startListening() else {
                    self.driver.stopListening()
                    self.model.enterUnavailable()
                    self.broadcast(action: "start_failed")
                    return
                }
                self.model.enterListening()
                self.broadcast(action: "listening_start")
            }
        }
    }

    /// Immediately stops microphone capture and speech recognition, keeping captured text.
    public func stopListening() {
        requestGeneration &+= 1
        driver.stopListening()
        model.stopListening(message: "Dictation stopped")
        broadcast(action: "listening_stop")
    }

    /// Stops any active microphone session, destroys the HUD panel, and enters idle state.
    public func stopAndHide() {
        requestGeneration &+= 1
        driver.stopListening()
        if model.state == .listening {
            model.stopListening(message: nil)
        }
        driver.hideOverlay()
        model.setShown(false)
        let snap = model.snapshot()
        emit(snap, action: "hide")
    }

    public func copyTranscript() {
        let text = model.liveTranscript
        guard !text.isEmpty else { return }
        driver.copyToClipboard(text)
        model.setStatus("Copied transcript")
        broadcast(action: "copy_transcript")
    }

    @discardableResult
    public func saveCurrentNote(now: Date = Date()) -> VoiceNoteItem? {
        guard let item = model.saveCurrentNote(now: now) else { return nil }
        store.save(model.notes)
        broadcast(action: "save_note")
        return item
    }

    @discardableResult
    public func exportMarkdown(now: Date = Date()) -> URL? {
        guard let markdown = model.formatMarkdownExport(now: now) else { return nil }
        guard let url = driver.exportMarkdown(markdown) else {
            model.setStatus("Could not export voice notes")
            broadcast(action: "export_failed")
            return nil
        }
        model.setStatus("Exported voice notes to Markdown")
        broadcast(action: "export_md")
        return url
    }

    public func clearTranscript() {
        model.clearTranscript()
        broadcast(action: "clear_transcript")
    }

    public func copyNote(id: UUID) {
        guard let note = model.note(withID: id) else { return }
        driver.copyToClipboard(note.text)
        model.setStatus("Copied saved voice note")
        broadcast(action: "copy_note")
    }

    public func deleteNote(id: UUID) {
        guard model.deleteNote(id: id) else { return }
        store.save(model.notes)
        broadcast(action: "delete_note")
    }

    public func clearAllNotes() {
        guard model.clearAllNotes() > 0 else { return }
        store.save(model.notes)
        broadcast(action: "clear_notes")
    }

    public func openPrivacySettings() {
        driver.openPrivacySettings()
        emit(model.snapshot(), action: "open_settings")
    }

    /// Unconditionally stops microphone/speech sessions, tears down HUD panel, and clears callbacks.
    public func shutdown() {
        requestGeneration &+= 1
        driver.onToggleListening = nil
        driver.onCopyText = nil
        driver.onSaveNote = nil
        driver.onExportMarkdown = nil
        driver.onClearTranscript = nil
        driver.onCopyNote = nil
        driver.onDeleteNote = nil
        driver.onClearAllNotes = nil
        driver.onOpenPermissions = nil
        driver.onClose = nil
        driver.onPartialResult = nil
        driver.onFinalResult = nil
        driver.onSessionError = nil
        driver.tearDown()
        model.clearForShutdown()
        onStateChange = nil
        onStatus = nil
    }

    private func handlePartialResult(_ text: String) {
        guard model.state == .listening else { return }
        model.applyPartialHypothesis(text)
        let snap = model.snapshot()
        if model.isShown || driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        onStateChange?(snap, "partial")
    }

    private func handleFinalResult(_ text: String) {
        guard model.state == .listening else { return }
        model.commitFinalSegment(text)
        broadcast(action: "final")
    }

    private func handleSessionError(_ message: String) {
        driver.stopListening()
        model.enterError(message)
        broadcast(action: "error")
    }

    private func broadcast(action: String) {
        let snap = model.snapshot()
        if model.isShown || driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: action)
    }

    private func emit(_ snap: VoiceNoteSnapshot, action: String) {
        let line =
            "voice_note state=\(snap.state.rawValue) notes=\(snap.notes.count)"
            + " chars=\(snap.liveTranscript.count) action=\(action)"
        log?.write(.info, line)
        onStateChange?(snap, action)
    }
}
