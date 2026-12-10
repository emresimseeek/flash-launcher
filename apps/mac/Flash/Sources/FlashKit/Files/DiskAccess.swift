import Darwin
import Foundation

/// Whether Flash has Full Disk Access, as far as the probe can tell. There is no API for it, so
/// `unknown` (no target exists) is handled as denied.
public enum AccessState: String, Sendable, Equatable {
    case granted, denied, unknown

    public var isGranted: Bool { self == .granted }
}

/// What one probe target did.
public enum TargetOutcome: String, Sendable, Equatable {
    case open, eperm, missing, other
}

/// The probe's targets. They are data other apps keep under Full Disk Access (Safari, Mail, Time
/// Machine), never one of the folders the user grants one by one (Desktop, Documents, Downloads):
/// opening one of those without consent is the very prompt Flash must never raise.
public protocol AccessProbeTargets: Sendable {
    var count: Int { get }
    /// Opens target `index` and closes it at once; nothing is read.
    func check(_ index: Int) -> TargetOutcome
}

public struct SystemProbeTargets: AccessProbeTargets {
    private let folders: [String]
    private let files: [String]

    public init(home: String) {
        let library = trimmedPath(home) + "/Library"
        folders = [library + "/Safari", library + "/Mail"]
        files = ["/Library/Preferences/com.apple.TimeMachine.plist"]
    }

    public var count: Int { folders.count + files.count }

    public func check(_ index: Int) -> TargetOutcome {
        if index < folders.count {
            guard let dir = opendir(folders[index]) else { return outcome(errno) }
            closedir(dir)
            return .open
        }
        let fd = open(files[index - folders.count], O_RDONLY)
        guard fd >= 0 else { return outcome(errno) }
        close(fd)
        return .open
    }

    private func outcome(_ code: Int32) -> TargetOutcome {
        switch code {
        case EPERM, EACCES: .eperm
        case ENOENT, ENOTDIR: .missing
        default: .other
        }
    }
}

/// The Full Disk Access probe, cached for a second so a burst of callers costs one probe. Safe to
/// call from any thread: the file feed asks from its queue before it stats a protected path.
public final class DiskAccess: @unchecked Sendable {
    // @unchecked: the cache is read and written under the lock only.
    private let lock = NSLock()
    private let targets: AccessProbeTargets?
    private let now: @Sendable () -> UInt64
    private var cached: (state: AccessState, at: UInt64)?
    private var outcomes: [TargetOutcome] = []
    /// Probes made (tests count them).
    public private(set) var probes = 0

    /// `targets` nil is the timing-mode denied override: the probe answers denied and makes no call.
    public init(targets: AccessProbeTargets?, now: @escaping @Sendable () -> UInt64 = { uptimeNanoseconds() }) {
        self.targets = targets
        self.now = now
    }

    /// Cache lifetime for Full Disk Access probe results (1 s in nanoseconds) so bursts of checks
    /// reuse one probe.
    private static let probeCacheLifetimeNs: UInt64 = 1_000_000_000

    /// The state, probed again when the last answer is older than a second (or `fresh`).
    public func state(fresh: Bool = false) -> AccessState {
        lock.withLock {
            let t = now()
            if !fresh, let cached, t &- cached.at < Self.probeCacheLifetimeNs { return cached.state }
            let state = probeLocked()
            cached = (state, t)
            return state
        }
    }

    /// The last outcome per target, by index (the probe log line).
    public var lastOutcomes: [TargetOutcome] { lock.withLock { outcomes } }

    // Granted only when every existing target opens: one target that happens to be readable without
    // access can never make the Mac read as granted and so lead a walk into a protected folder.
    private func probeLocked() -> AccessState {
        guard let targets else {
            outcomes = []
            return .denied
        }
        probes += 1
        outcomes = (0..<targets.count).map { targets.check($0) }
        let existing = outcomes.filter { $0 != .missing }
        if existing.isEmpty { return .unknown }
        return existing.allSatisfy { $0 == .open } ? .granted : .denied
    }
}

/// One volume fact the blocked list needs: whether a volume is local, and whether it sits on an
/// internal bus (nil when the system does not say).
public struct VolumeFacts: Sendable, Equatable {
    public var isLocal: Bool
    public var isInternal: Bool?

    public init(isLocal: Bool, isInternal: Bool?) {
        self.isLocal = isLocal
        self.isInternal = isInternal
    }
}

/// The volume and link reads behind the blocked list, faked in the logic tests.
public protocol VolumeReads: Sendable {
    /// The facts of the volume `path` lies on, or nil when they cannot be read.
    func facts(of path: String) -> VolumeFacts?
    /// Every mount point with its facts. May block on I/O, so it runs off the main thread.
    func mounts() -> [(path: String, facts: VolumeFacts)]
    /// The text of the link at `path`, or nil when it is not a link. Read as text only: resolving it
    /// would stat inside the target.
    func readlink(_ path: String) -> String?
}

public struct SystemVolumeReads: VolumeReads {
    public init() {}

    private static let keys: [URLResourceKey] = [.volumeIsLocalKey, .volumeIsInternalKey]

    public func facts(of path: String) -> VolumeFacts? {
        withMaterializationOff {
            guard let values = try? URL(filePath: path).resourceValues(forKeys: Set(Self.keys)) else { return nil }
            return VolumeFacts(isLocal: values.volumeIsLocal ?? false, isInternal: values.volumeIsInternal)
        }
    }

    public func mounts() -> [(path: String, facts: VolumeFacts)] {
        withMaterializationOff {
            let urls =
                FileManager.default.mountedVolumeURLs(includingResourceValuesForKeys: Self.keys, options: []) ?? []
            return urls.compactMap { url in
                guard let values = try? url.resourceValues(forKeys: Set(Self.keys)) else { return nil }
                return (
                    trimmedPath(url.path(percentEncoded: false)),
                    VolumeFacts(isLocal: values.volumeIsLocal ?? false, isInternal: values.volumeIsInternal)
                )
            }
        }
    }

    public func readlink(_ path: String) -> String? {
        var buffer = [CChar](repeating: 0, count: Int(PATH_MAX) + 1)
        let length = Darwin.readlink(path, &buffer, Int(PATH_MAX))
        guard length > 0 else { return nil }
        return String(decoding: buffer[0..<length].map { UInt8(bitPattern: $0) }, as: UTF8.self)
    }
}

/// The folders macOS guards with its own consent prompts: listing one without Full Disk Access
/// raises that prompt, so without access they are always blocked, whatever the roots are.
public func protectedFolders(home: String) -> [String] {
    let h = trimmedPath(home)
    return [
        h + "/Desktop", h + "/Documents", h + "/Downloads", h + "/Library/Mobile Documents",
        h + "/Library/CloudStorage", h + "/Library/Containers", h + "/Library/Group Containers",
        h + "/Library/Safari",
    ]
}

/// The paths the core must never read, for one access state.
public enum BlockedList {
    /// Maximum symlink hops followed textually when checking whether a root leads into a protected
    /// folder; bounds symlink loops.
    private static let maxLinkHops = 8

    /// The blocked list and, from the same volume reads, the roots on a volume that is not local
    /// (the settings page labels those apart from the ones that need access).
    public static func classify(
        access: AccessState, home: String, roots: [String], volumes: VolumeReads,
        mounts: [(path: String, facts: VolumeFacts)]
    ) -> (blocked: [String], nonLocal: [String]) {
        var out: [String] = []
        var nonLocal: [String] = []
        let protected = protectedFolders(home: home)
        if !access.isGranted { out += protected }
        for root in roots {
            // Already covered, and its volume facts are never read: that would touch the folder.
            if !access.isGranted, protected.contains(where: { isAtOrBelow(root, $0) }) { continue }
            let facts = volumes.facts(of: root)
            if facts?.isLocal == false {
                out.append(root)
                nonLocal.append(root)
                continue
            }
            guard !access.isGranted else { continue }
            if facts?.isInternal != true, facts != nil {
                out.append(root)
                continue
            }
            if let target = linkTarget(root, volumes: volumes), protected.contains(where: { isAtOrBelow(target, $0) }) {
                out.append(root)
            }
        }
        for mount in mounts where mount.path != "/" {
            guard roots.contains(where: { isAtOrBelow(mount.path, $0) && folderKey(mount.path) != folderKey($0) })
            else { continue }
            if !mount.facts.isLocal || (!access.isGranted && mount.facts.isInternal != true) {
                out.append(mount.path)
            }
        }
        var seen = Set<String>()
        return (out.filter { seen.insert(folderKey($0)).inserted }, nonLocal)
    }

    /// Where a chain of links starting at `path` ends, read as text (at most eight hops); nil when
    /// `path` is no link.
    static func linkTarget(_ path: String, volumes: VolumeReads) -> String? {
        var current = path
        var followed = false
        for _ in 0..<Self.maxLinkHops {
            guard let text = volumes.readlink(current) else { break }
            followed = true
            if text.hasPrefix("/") {
                current = textual(text)
            } else {
                let parent = current.split(separator: "/").dropLast().joined(separator: "/")
                current = textual("/" + parent + "/" + text)
            }
        }
        return followed ? current : nil
    }

    // "." and ".." resolved on the text alone: `standardizingPath` may resolve links on the way,
    // which reads the disk inside the target.
    static func textual(_ path: String) -> String {
        var parts: [Substring] = []
        for part in path.split(separator: "/") {
            switch part {
            case ".": continue
            case "..": _ = parts.popLast()
            default: parts.append(part)
            }
        }
        return "/" + parts.joined(separator: "/")
    }
}
