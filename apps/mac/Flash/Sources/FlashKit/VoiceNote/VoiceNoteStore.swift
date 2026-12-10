import Foundation

/// Persistence boundary for local voice notes (`voice-notes.json` or in-memory test storage).
@MainActor
public protocol VoiceNoteStore: AnyObject {
    func load() -> [VoiceNoteItem]
    func save(_ notes: [VoiceNoteItem])
}

/// In-memory voice note store for headless tests and `--settings-store memory`.
@MainActor
public final class MemoryVoiceNoteStore: VoiceNoteStore {
    public private(set) var storedNotes: [VoiceNoteItem]
    public private(set) var saveCount = 0

    public init(initialNotes: [VoiceNoteItem] = []) {
        self.storedNotes = Array(initialNotes.prefix(VoiceNoteMetrics.maxNotes))
    }

    public func load() -> [VoiceNoteItem] {
        storedNotes
    }

    public func save(_ notes: [VoiceNoteItem]) {
        storedNotes = Array(notes.prefix(VoiceNoteMetrics.maxNotes))
        saveCount += 1
    }
}

/// Atomic JSON file store (`voice-notes.json`) with `.corrupt` quarantine recovery.
/// Refuses to overwrite existing on-disk notes after a transient read failure until the file
/// can be read again, preventing accidental data loss from a single I/O error.
@MainActor
public final class FileVoiceNoteStore: VoiceNoteStore {
    public let fileURL: URL
    public private(set) var lastLoadFailed: Bool = false
    private let readData: (URL) throws -> Data

    public init(fileURL: URL, readData: @escaping (URL) throws -> Data = { try Data(contentsOf: $0) }) {
        self.fileURL = fileURL
        self.readData = readData
    }

    public func load() -> [VoiceNoteItem] {
        let path = fileURL.path(percentEncoded: false)
        guard FileManager.default.fileExists(atPath: path) else {
            lastLoadFailed = false
            return []
        }
        guard let data = try? readData(fileURL) else {
            lastLoadFailed = true
            return []
        }
        lastLoadFailed = false
        return decodeOrQuarantine(data)
    }

    public func save(_ notes: [VoiceNoteItem]) {
        var toWrite = notes
        if lastLoadFailed {
            let path = fileURL.path(percentEncoded: false)
            if FileManager.default.fileExists(atPath: path) {
                guard let existingData = try? readData(fileURL) else {
                    // Existing file is still unreadable; refuse to clobber stored notes.
                    return
                }
                let recovered = decodeOrQuarantine(existingData)
                var seen = Set(notes.map(\.id))
                var merged = notes
                for item in recovered where seen.insert(item.id).inserted {
                    merged.append(item)
                }
                toWrite = merged
            }
            lastLoadFailed = false
        }
        let clamped = Array(toWrite.prefix(VoiceNoteMetrics.maxNotes))
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(clamped) else { return }
        let dir = fileURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? data.write(to: fileURL, options: [.atomic])
    }

    private func decodeOrQuarantine(_ data: Data) -> [VoiceNoteItem] {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        guard let decoded = try? decoder.decode([VoiceNoteItem].self, from: data) else {
            quarantineCorruptFile()
            return []
        }
        return decoded.prefix(VoiceNoteMetrics.maxNotes).compactMap { item in
            guard let clean = VoiceNoteModel.normalizeText(item.text) else { return nil }
            return VoiceNoteItem(id: item.id, text: clean, createdAt: item.createdAt)
        }
    }

    /// Moves a corrupt JSON file aside to `<fileURL>.corrupt` (never overwriting prior backups).
    private func quarantineCorruptFile() {
        let fm = FileManager.default
        let basePath = fileURL.path(percentEncoded: false) + VoiceNoteMetrics.corruptFileSuffix
        var targetURL = URL(fileURLWithPath: basePath)
        if fm.fileExists(atPath: targetURL.path(percentEncoded: false)) {
            for suffix in 2...VoiceNoteMetrics.maxCollisionAttempts {
                let candidate = URL(fileURLWithPath: "\(basePath)-\(suffix)")
                if !fm.fileExists(atPath: candidate.path(percentEncoded: false)) {
                    targetURL = candidate
                    break
                }
            }
        }
        try? fm.moveItem(at: fileURL, to: targetURL)
    }
}
