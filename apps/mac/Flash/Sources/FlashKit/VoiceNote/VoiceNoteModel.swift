import Foundation

/// Lifecycle state of the Local Voice Note & Offline On-Device Dictation HUD.
public enum VoiceNoteState: String, Equatable, Sendable {
    case idle
    case listening
    case permissionRequired
    case unavailable
    case error

    public var badgeTitle: String {
        switch self {
        case .idle:
            return "Ready"
        case .listening:
            return "LISTENING"
        case .permissionRequired:
            return "Permission"
        case .unavailable:
            return "Offline N/A"
        case .error:
            return "Error"
        }
    }
}

/// One locally persisted timestamped voice note.
public struct VoiceNoteItem: Equatable, Sendable, Codable, Identifiable {
    public let id: UUID
    public let text: String
    public let createdAt: Date

    public init(id: UUID = UUID(), text: String, createdAt: Date = Date()) {
        self.id = id
        self.text = text
        self.createdAt = createdAt
    }
}

/// Immutable snapshot handed from `VoiceNoteController` to the HUD overlay panel and `AppModel`.
/// Privacy rule: `summaryText` and `statusMessage` never contain spoken text, note text, device names, or file paths.
public struct VoiceNoteSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let state: VoiceNoteState
    public let committedText: String
    public let partialText: String
    public let liveTranscript: String
    public let notes: [VoiceNoteItem]
    public let statusMessage: String?
    public let summaryText: String

    public var canCopyOrSave: Bool {
        !liveTranscript.isEmpty
    }

    public var canExport: Bool {
        !liveTranscript.isEmpty || !notes.isEmpty
    }

    public init(
        isShown: Bool,
        state: VoiceNoteState,
        committedText: String,
        partialText: String,
        liveTranscript: String,
        notes: [VoiceNoteItem],
        statusMessage: String?,
        summaryText: String
    ) {
        self.isShown = isShown
        self.state = state
        self.committedText = committedText
        self.partialText = partialText
        self.liveTranscript = liveTranscript
        self.notes = notes
        self.statusMessage = statusMessage
        self.summaryText = summaryText
    }
}

/// Pure `@MainActor` state machine for Local Voice Note & Offline On-Device Dictation.
/// Enforces the 50-note local cap, clean partial-to-committed transitions, and collision-free `.md` export.
@MainActor
public final class VoiceNoteModel {
    public private(set) var isShown: Bool = false
    public private(set) var state: VoiceNoteState = .idle
    public private(set) var committedText: String = ""
    public private(set) var partialText: String = ""
    public private(set) var notes: [VoiceNoteItem] = []
    public private(set) var statusMessage: String?

    public init(notes: [VoiceNoteItem] = []) {
        self.notes = Array(notes.prefix(VoiceNoteMetrics.maxNotes))
    }

    /// Combined committed transcript plus current live partial hypothesis.
    public var liveTranscript: String {
        let committed = committedText.trimmingCharacters(in: .whitespacesAndNewlines)
        let partial = partialText.trimmingCharacters(in: .whitespacesAndNewlines)
        if committed.isEmpty {
            return partial
        }
        if partial.isEmpty {
            return committed
        }
        return "\(committed) \(partial)"
    }

    /// Privacy-safe menu summary (never exposes transcript text, note content, device names, or file paths).
    public var summaryText: String {
        switch state {
        case .listening:
            return "Voice Note \u{00B7} Listening"
        case .permissionRequired:
            return "Voice Note \u{00B7} Permission"
        case .unavailable:
            return "Voice Note \u{00B7} Offline N/A"
        case .idle, .error:
            if notes.isEmpty {
                return "Voice Note"
            }
            return "Voice Note \u{00B7} \(notes.count)"
        }
    }

    public func setShown(_ shown: Bool) {
        isShown = shown
    }

    public func setStatus(_ message: String?) {
        statusMessage = message
    }

    public func replaceNotes(_ loaded: [VoiceNoteItem]) {
        notes = Array(loaded.prefix(VoiceNoteMetrics.maxNotes))
    }

    public func enterListening() {
        partialText = ""
        state = .listening
        statusMessage = "Listening on-device... Press Space to stop"
    }

    public func applyPartialHypothesis(_ text: String) {
        guard state == .listening else { return }
        partialText = Self.clampTranscript(text)
    }

    public func commitFinalSegment(_ text: String) {
        guard state == .listening else { return }
        let cleaned = Self.normalizeText(text) ?? ""
        partialText = ""
        guard !cleaned.isEmpty else { return }
        if committedText.isEmpty {
            committedText = cleaned
        } else {
            committedText = Self.clampTranscript("\(committedText) \(cleaned)")
        }
    }

    /// Stops active dictation and promotes any in-flight partial hypothesis into `committedText`.
    public func stopListening(message: String? = "Dictation stopped") {
        promotePendingPartial()
        state = .idle
        statusMessage = message
    }

    public func enterPermissionRequired() {
        partialText = ""
        state = .permissionRequired
        statusMessage = "Microphone and Speech Recognition permissions are required in System Settings"
    }

    public func enterUnavailable() {
        partialText = ""
        state = .unavailable
        statusMessage = "On-device speech recognition is unavailable for this locale (no audio sent to cloud)"
    }

    /// Enters error state while preserving any in-flight dictated text from the active session.
    public func enterError(_ message: String) {
        promotePendingPartial()
        state = .error
        statusMessage = message
    }

    private func promotePendingPartial() {
        let pending = Self.normalizeText(partialText)
        partialText = ""
        guard let pending, !pending.isEmpty else { return }
        if committedText.isEmpty {
            committedText = pending
        } else {
            committedText = Self.clampTranscript("\(committedText) \(pending)")
        }
    }

    public func clearTranscript() {
        committedText = ""
        partialText = ""
        statusMessage = "Transcript cleared"
    }

    /// Saves the current transcript as a timestamped local note (newest first, capped at `50`).
    @discardableResult
    public func saveCurrentNote(now: Date = Date()) -> VoiceNoteItem? {
        guard let normalized = Self.normalizeText(liveTranscript) else {
            return nil
        }
        let item = VoiceNoteItem(text: normalized, createdAt: now)
        notes.insert(item, at: 0)
        if notes.count > VoiceNoteMetrics.maxNotes {
            notes = Array(notes.prefix(VoiceNoteMetrics.maxNotes))
        }
        committedText = ""
        partialText = ""
        statusMessage = "Saved voice note (\(notes.count)/\(VoiceNoteMetrics.maxNotes))"
        return item
    }

    public func note(withID id: UUID) -> VoiceNoteItem? {
        notes.first { $0.id == id }
    }

    @discardableResult
    public func deleteNote(id: UUID) -> Bool {
        guard let index = notes.firstIndex(where: { $0.id == id }) else {
            return false
        }
        notes.remove(at: index)
        statusMessage = "Deleted voice note (\(notes.count) remaining)"
        return true
    }

    @discardableResult
    public func clearAllNotes() -> Int {
        let removed = notes.count
        notes.removeAll()
        if removed > 0 {
            statusMessage = "Cleared \(removed) voice notes"
        }
        return removed
    }

    public func clearForShutdown() {
        isShown = false
        state = .idle
        partialText = ""
        statusMessage = nil
    }

    /// Formats the current transcript and/or saved local voice notes into a Markdown document.
    public func formatMarkdownExport(now: Date = Date()) -> String? {
        let current = Self.normalizeText(liveTranscript)
        guard current != nil || !notes.isEmpty else {
            return nil
        }
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime]

        var lines: [String] = [
            "# Flash Voice Notes",
            "",
            "Exported: \(formatter.string(from: now))",
            "",
        ]
        if let current {
            lines.append("## Current Draft")
            lines.append("")
            lines.append(current)
            lines.append("")
        }
        if !notes.isEmpty {
            lines.append("## Saved Notes (\(notes.count))")
            lines.append("")
            for note in notes {
                lines.append("### \(formatter.string(from: note.createdAt))")
                lines.append("")
                lines.append(note.text)
                lines.append("")
            }
        }
        return lines.joined(separator: "\n")
    }

    public func snapshot() -> VoiceNoteSnapshot {
        VoiceNoteSnapshot(
            isShown: isShown,
            state: state,
            committedText: committedText,
            partialText: partialText,
            liveTranscript: liveTranscript,
            notes: notes,
            statusMessage: statusMessage,
            summaryText: summaryText
        )
    }

    /// Trims surrounding whitespace and clamps text to `maxNoteChars`.
    public nonisolated static func normalizeText(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        return clampTranscript(trimmed)
    }

    /// Clamps `raw` to `VoiceNoteMetrics.maxNoteChars` characters.
    public nonisolated static func clampTranscript(_ raw: String) -> String {
        if raw.count <= VoiceNoteMetrics.maxNoteChars {
            return raw
        }
        return String(raw.prefix(VoiceNoteMetrics.maxNoteChars))
    }

    /// Generates a collision-free Markdown export path (`flash-voice-note-YYYYMMDD-HHmmss.md`).
    public nonisolated static func uniqueExportURL(
        in directory: URL,
        now: Date = Date(),
        fileExists: (URL) -> Bool = { FileManager.default.fileExists(atPath: $0.path(percentEncoded: false)) }
    ) -> URL {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyyMMdd-HHmmss"
        let stamp = formatter.string(from: now)
        let baseName = "\(VoiceNoteMetrics.exportFilePrefix)\(stamp)"
        let ext = VoiceNoteMetrics.exportFileExtension

        let first = directory.appending(path: "\(baseName).\(ext)")
        if !fileExists(first) {
            return first
        }
        for suffix in 2...VoiceNoteMetrics.maxCollisionAttempts {
            let candidate = directory.appending(path: "\(baseName)-\(suffix).\(ext)")
            if !fileExists(candidate) {
                return candidate
            }
        }
        return directory.appending(path: "\(baseName)-\(UUID().uuidString.prefix(6)).\(ext)")
    }

    /// Writes UTF-8 Markdown atomically to `url`.
    public nonisolated static func writeMarkdown(_ text: String, to url: URL) -> Bool {
        let dir = url.deletingLastPathComponent()
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try Data(text.utf8).write(to: url, options: [.atomic])
            return true
        } catch {
            return false
        }
    }
}
