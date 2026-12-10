import Foundation

/// Persistence boundary for Monitor Brightness settings (`syncAllDisplays` and per-slot numeric levels).
@MainActor
public protocol MonitorBrightnessStore: AnyObject {
    func load() -> MonitorBrightnessConfig
    func save(_ config: MonitorBrightnessConfig)
}

/// Atomic JSON store inside Flash's data folder (`monitor-brightness.json`) with `.corrupt`
/// quarantine recovery. Never persists monitor names, serial numbers, or EDID bytes.
@MainActor
public final class FileMonitorBrightnessStore: MonitorBrightnessStore {
    public let fileURL: URL

    public init(fileURL: URL) {
        self.fileURL = fileURL
    }

    public var corruptBackupURL: URL {
        URL(filePath: fileURL.path(percentEncoded: false) + MonitorBrightnessMetrics.corruptSuffix)
    }

    public func load() -> MonitorBrightnessConfig {
        let fm = FileManager.default
        guard fm.fileExists(atPath: fileURL.path(percentEncoded: false)) else {
            return MonitorBrightnessConfig()
        }
        guard let data = try? Data(contentsOf: fileURL),
            let decoded = try? JSONDecoder().decode(MonitorBrightnessConfig.self, from: data)
        else {
            quarantineCorruptFile()
            return MonitorBrightnessConfig()
        }
        return MonitorBrightnessConfig(
            syncAllDisplays: decoded.syncAllDisplays,
            brightnessBySlot: decoded.brightnessBySlot
        )
    }

    public func save(_ config: MonitorBrightnessConfig) {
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
public final class MemoryMonitorBrightnessStore: MonitorBrightnessStore {
    public var config: MonitorBrightnessConfig
    public private(set) var saveCount: Int = 0

    public init(config: MonitorBrightnessConfig = MonitorBrightnessConfig()) {
        self.config = config
    }

    public func load() -> MonitorBrightnessConfig {
        config
    }

    public func save(_ config: MonitorBrightnessConfig) {
        self.config = config
        saveCount += 1
    }
}
