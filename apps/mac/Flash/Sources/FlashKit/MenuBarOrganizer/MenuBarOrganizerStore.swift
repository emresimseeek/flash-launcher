import Foundation

/// Persistence boundary for Menu Bar Organizer preferences.
@MainActor
public protocol MenuBarOrganizerStore: AnyObject {
    func load() -> MenuBarOrganizerConfig
    func save(_ config: MenuBarOrganizerConfig)
}

/// Atomic JSON store inside Flash's data folder (`menubar-organizer.json`) with `.corrupt`
/// quarantine recovery.
@MainActor
public final class FileMenuBarOrganizerStore: MenuBarOrganizerStore {
    public let fileURL: URL

    public init(fileURL: URL) {
        self.fileURL = fileURL
    }

    public var corruptBackupURL: URL {
        URL(filePath: fileURL.path(percentEncoded: false) + MenuBarOrganizerMetrics.corruptSuffix)
    }

    public func load() -> MenuBarOrganizerConfig {
        let fm = FileManager.default
        guard fm.fileExists(atPath: fileURL.path(percentEncoded: false)) else {
            return MenuBarOrganizerConfig()
        }
        guard let data = try? Data(contentsOf: fileURL),
            let decoded = try? JSONDecoder().decode(MenuBarOrganizerConfig.self, from: data)
        else {
            quarantineCorruptFile()
            return MenuBarOrganizerConfig()
        }
        return decoded
    }

    public func save(_ config: MenuBarOrganizerConfig) {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(config) else { return }
        let dir = fileURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? data.write(to: fileURL, options: [.atomic])
    }

    private func quarantineCorruptFile() {
        let fm = FileManager.default
        let backup = corruptBackupURL
        try? fm.removeItem(at: backup)
        try? fm.moveItem(at: fileURL, to: backup)
    }
}

/// In-memory store for headless tests and `--system-runner record` runs.
@MainActor
public final class MemoryMenuBarOrganizerStore: MenuBarOrganizerStore {
    public var config: MenuBarOrganizerConfig
    public private(set) var saveCount: Int = 0

    public init(config: MenuBarOrganizerConfig = MenuBarOrganizerConfig()) {
        self.config = config
    }

    public func load() -> MenuBarOrganizerConfig {
        config
    }

    public func save(_ config: MenuBarOrganizerConfig) {
        self.config = config
        saveCount += 1
    }
}
