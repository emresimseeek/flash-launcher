import Foundation

/// What the feed needs to resume its stream after a quit: the history id of every device it
/// watched and the event id taken right before the last scan. The core keeps only the cursor, so
/// the app keeps the rest, next to the data folder it belongs to: a second data folder (the tests'
/// helpers) has its own, and the settings store may live in memory.
public struct StreamResume: Codable, Equatable, Sendable {
    /// History id by device number (`st_dev`), from `FSEventsCopyUUIDForDevice`. A different or
    /// missing id means the device's event history was replaced and stored ids mean nothing.
    public var devices: [String: String]
    /// `FSEventsGetCurrentEventId()` right before the last `scanFiles()`; a first scan's base has
    /// cursor 0, so this is where its stream resumes.
    public var scanStartEventId: UInt64?
    /// Roots owed one look (a volume change or a root's RootChanged) that was not sent yet: the
    /// stream's history moved past its event, so a quit inside the window would lose it otherwise.
    /// Optional, so a file from before it reads as none.
    public var owedRoots: [String]?

    public init(devices: [String: String] = [:], scanStartEventId: UInt64? = nil, owedRoots: [String]? = nil) {
        self.devices = devices
        self.scanStartEventId = scanStartEventId
        self.owedRoots = owedRoots
    }

    /// `<data>/app/files-resume.json`. The `app` folder keeps the write away from the data
    /// folder's root, which the config watcher watches.
    public static func file(in dataFolder: URL) -> URL {
        dataFolder.appending(path: "app", directoryHint: .isDirectory).appending(path: "files-resume.json")
    }

    /// The stored data, or nil when the file is missing or unreadable.
    public static func load(from file: URL) -> StreamResume? {
        guard let data = try? Data(contentsOf: file) else { return nil }
        return try? JSONDecoder().decode(StreamResume.self, from: data)
    }

    /// Written to a temporary file and renamed over the old one, so a crash never leaves half a file.
    public func save(to file: URL) {
        guard let data = try? JSONEncoder().encode(self) else { return }
        try? FileManager.default.createDirectory(
            at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: file, options: .atomic)
    }

    /// True when every device of `current` has the same history id as stored, and none is missing.
    public func matches(_ current: [String: String?]) -> Bool {
        guard !current.isEmpty else { return false }
        return current.allSatisfy { device, id in id != nil && devices[device] == id }
    }
}
