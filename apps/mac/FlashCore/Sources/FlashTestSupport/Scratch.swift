import Foundation
import Synchronization

/// A test folder removed when the last reference goes. The first use per `(root, prefix)` in a
/// process sweeps leftovers older than `staleAgeSeconds` from a test that died.
public final class Scratch: Sendable {
    /// Leftover test folders older than 30 minutes belong to a test process that died, since one
    /// test process runs at a time in the gate.
    public static let staleAgeSeconds: TimeInterval = 30 * 60

    public let url: URL

    private static let swept = Mutex<Set<String>>([])

    public init(_ name: String, prefix: String = "", root: URL) {
        Scratch.sweepOnce(root: root, prefix: prefix)
        url = root.appending(path: "\(prefix)\(name)-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    }

    deinit {
        try? FileManager.default.removeItem(at: url)
    }

    public var path: String { url.path(percentEncoded: false) }

    public func path(_ component: String) -> URL {
        url.appending(path: component)
    }

    public func sub(_ name: String) -> String {
        let folder = url.appending(path: name)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder.path(percentEncoded: false)
    }

    private static func sweepOnce(root: URL, prefix: String) {
        let key = "\(root.path(percentEncoded: false))|\(prefix)"
        let first = swept.withLock { seen in
            seen.insert(key).inserted
        }
        guard first else { return }
        let fileManager = FileManager.default
        guard
            let entries = try? fileManager.contentsOfDirectory(
                at: root, includingPropertiesForKeys: [.contentModificationDateKey])
        else { return }
        let cutoff = Date().addingTimeInterval(-staleAgeSeconds)
        for entry in entries where prefix.isEmpty || entry.lastPathComponent.hasPrefix(prefix) {
            let modified = (try? entry.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate
            if let modified, modified < cutoff {
                try? fileManager.removeItem(at: entry)
            }
        }
    }
}
