import Darwin
import Synchronization

/// Thread-scope I/O policy calls for dataless cloud files, behind a protocol so tests can record
/// get/set sequences and inject failures without mutating pool threads.
public protocol MaterializationPolicy: Sendable {
    func get() -> Int32
    func set(_ policy: Int32) -> Int32
}

/// Calls `getiopolicy_np` / `setiopolicy_np` at thread scope for dataless file materialization.
public struct SystemMaterializationPolicy: MaterializationPolicy {
    public init() {}

    public func get() -> Int32 {
        getiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD)
    }

    public func set(_ policy: Int32) -> Int32 {
        setiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_THREAD, policy)
    }
}

/// Counts failed dataless-policy calls and logs once per launch so repeated errors do not flood logs.
public final class MaterializationFailureLog: Sendable {
    public static let shared = MaterializationFailureLog()

    private struct State {
        var count = 0
        var hasLogged = false
    }

    private let state = Mutex(State())

    public init() {}

    public var count: Int {
        state.withLock { $0.count }
    }

    func record(log: LogSink) {
        let shouldLog = state.withLock { state -> Bool in
            state.count += 1
            guard !state.hasLogged else { return false }
            state.hasLogged = true
            return true
        }
        if shouldLog {
            log.write(.warn, "a thread's cloud-file policy could not be set (kind=dataless)")
        }
    }
}

/// Runs `body` with thread-scope dataless materialization disabled, then restores the previous
/// policy. Dispatch queues execute on a shared thread pool, so restoring prevents leaking OFF to
/// unrelated work and re-applying ensures the policy follows work across pool threads.
public func withMaterializationOff<T>(
    _ policy: MaterializationPolicy = SystemMaterializationPolicy(),
    log: LogSink = CoreLogSink(),
    failures: MaterializationFailureLog = .shared,
    _ body: () -> T
) -> T {
    let previous = policy.get()
    let restoreTo: Int32
    if previous == IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT
        || previous == IOPOL_MATERIALIZE_DATALESS_FILES_OFF
        || previous == IOPOL_MATERIALIZE_DATALESS_FILES_ON
    {
        restoreTo = previous
    } else {
        // An error (-1) or undocumented value falls back to DEFAULT so the thread follows the
        // process policy again.
        failures.record(log: log)
        restoreTo = IOPOL_MATERIALIZE_DATALESS_FILES_DEFAULT
    }
    if policy.set(IOPOL_MATERIALIZE_DATALESS_FILES_OFF) != 0 {
        failures.record(log: log)
    }
    defer {
        if policy.set(restoreTo) != 0 {
            failures.record(log: log)
        }
    }
    return body()
}

/// What `lstat` says about one path: the entry itself, never what a link points to.
public struct DiskEntry: Equatable, Sendable {
    public var isDirectory: Bool
    public var isLink: Bool
    /// The file's data lives in the cloud only (`SF_DATALESS`); reading it would start a download.
    public var isDataless: Bool

    public init(isDirectory: Bool = false, isLink: Bool = false, isDataless: Bool = false) {
        self.isDirectory = isDirectory
        self.isLink = isLink
        self.isDataless = isDataless
    }
}

/// The one way the file feed and the actions look at the disk, so the logic tests can see every
/// path that would be touched.
public protocol DiskStat: Sendable {
    /// The entry at `path`, or nil when nothing is there.
    func lstat(_ path: String) -> DiskEntry?
}

/// `lstat(2)` directly: no link is followed and no attribute dictionary is built, which matters
/// because the feed stats every changed path.
public struct SystemDiskStat: DiskStat {
    private let policy: MaterializationPolicy
    private let log: LogSink
    private let failures: MaterializationFailureLog

    public init(
        policy: MaterializationPolicy = SystemMaterializationPolicy(),
        log: LogSink = CoreLogSink(),
        failures: MaterializationFailureLog = .shared
    ) {
        self.policy = policy
        self.log = log
        self.failures = failures
    }

    public func lstat(_ path: String) -> DiskEntry? {
        withMaterializationOff(policy, log: log, failures: failures) {
            var entry = stat()
            guard Darwin.lstat(path, &entry) == 0 else { return nil }
            let type = entry.st_mode & S_IFMT
            return DiskEntry(
                isDirectory: type == S_IFDIR, isLink: type == S_IFLNK,
                isDataless: entry.st_flags & UInt32(SF_DATALESS) != 0)
        }
    }
}
