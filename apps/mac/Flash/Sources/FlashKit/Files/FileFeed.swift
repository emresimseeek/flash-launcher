import FlashCore
import Foundation

/// The latency the stream batches events over: a new file is findable about 2 to 3 s after it
/// appears, and a larger value gives "more effective temporal coalescing, resulting in fewer
/// callbacks" (FSEvents.h), as the app catalog's watcher already uses.
public let fileStreamLatency: Duration = .seconds(2)

/// The core's limits for one batch (records and path text), so a large callback is split.
let maxBatchRecords = CoreLimits.fileBatchMaxChanges
let maxBatchText = CoreLimits.fileBatchMaxTextBytes

/// Services shared between `FileFeed` and its background `FeedQueueState`.
public struct FeedServices: Sendable {
    public var stat: DiskStat
    public var volumeAllowed: @Sendable (String) -> Bool
    public var access: DiskAccess?
    public var log: LogSink
    public var lines: ProbeLines?
    public var now: @Sendable () -> UInt64

    public init(
        stat: DiskStat, volumeAllowed: @escaping @Sendable (String) -> Bool, access: DiskAccess?, log: LogSink,
        lines: ProbeLines?, now: @escaping @Sendable () -> UInt64 = { uptimeNanoseconds() }
    ) {
        self.stat = stat
        self.volumeAllowed = volumeAllowed
        self.access = access
        self.log = log
        self.lines = lines
        self.now = now
    }
}

/// The part of the feed the stream callback reads on its queue. Every field is guarded by the lock.
final class FeedQueueState: @unchecked Sendable {
    /// Minimum interval (30 s in nanoseconds) between empty-batch cursor heartbeats.
    private static let cursorHeartbeatIntervalNs: UInt64 = 30_000_000_000

    // @unchecked: every field below is read and written under `lock` only.
    private let lock = NSLock()
    private var core: CoreClient?
    private var rules: FeedRules
    private var protected: [String] = []
    private var lastSentNs: UInt64 = 0
    private var minute = FeedCounts()
    private var minuteLogThrottle: CountLogThrottle
    let stat: DiskStat
    let volumeAllowed: @Sendable (String) -> Bool
    let access: DiskAccess?
    let log: LogSink
    let lines: ProbeLines?
    let now: @Sendable () -> UInt64
    // Hands what the callback found to main.
    private var noticeSink: (@Sendable (FeedNotice) -> Void)?

    init(core: CoreClient, rules: FeedRules, services: FeedServices) {
        self.core = core
        self.rules = rules
        self.stat = services.stat
        self.volumeAllowed = services.volumeAllowed
        self.access = services.access
        self.log = services.log
        self.lines = services.lines
        self.now = services.now
        self.minuteLogThrottle = CountLogThrottle(startedAtNs: services.now())
    }

    func setNoticeSink(_ sink: @escaping @Sendable (FeedNotice) -> Void) {
        lock.withLock { noticeSink = sink }
    }

    private func onNotice(_ notice: FeedNotice) {
        lock.withLock { noticeSink }?(notice)
    }

    func update(rules: FeedRules, protected: [String]) {
        lock.withLock {
            self.rules = rules
            self.protected = protected
        }
    }

    /// Work that runs after this finds no core and sends nothing.
    func close() {
        lock.withLock { core = nil }
    }

    var isClosed: Bool { lock.withLock { core == nil } }

    func handle(_ events: [RawFileEvent]) {
        let started = now()
        guard
            let (core, current, protected) = lock.withLock({ () -> (CoreClient, FeedRules, [String])? in
                guard let core = self.core else { return nil }
                return (core, self.rules, self.protected)
            })
        else { return }
        var rules = current
        // Access can be taken back while Flash runs: a path inside a protected folder is checked
        // against a fresh probe before anything there is statted.
        if let access, !protected.isEmpty,
            events.contains(where: { event in
                event.path.flatMap { rules.spelling.rewrite($0) }.map { p in protected.contains { isAtOrBelow(p, $0) } }
                    == true
            })
        {
            if !access.state().isGranted {
                rules.blocked += protected
                lock.withLock { self.rules.blocked = rules.blocked }
                onNotice(.accessRevoked)
            }
        }
        let mapped = FileEventMapper.map(events, rules: rules, stat: stat, volumeAllowed: volumeAllowed)
        let t = now()
        var sendCursor = false
        if mapped.changes.isEmpty {
            // The core records the cursor of an empty batch too; sending one now and then keeps the
            // persisted cursor close to the stream, so a resume replays less.
            sendCursor = mapped.cursor != 0 && t &- lock.withLock({ lastSentNs }) >= Self.cursorHeartbeatIntervalNs
        }
        if !mapped.changes.isEmpty || sendCursor {
            send(mapped.changes, cursor: mapped.cursor, core: core)
            lock.withLock { lastSentNs = t }
        }
        let sent = now()
        lines?.write("\(mapped.counts.line) t_cb=\(started) t_sent=\(sent)")
        logMinute(mapped.counts, at: sent)
        if mapped.isHistoryDone { onNotice(.historyDone(events: mapped.counts.events)) }
        if mapped.needsResumeClear { onNotice(.idsWrapped) }
        if mapped.needsStreamRebuild { onNotice(.rootChanged) }
        if mapped.needsBlockedRefresh { onNotice(.volumesChanged) }
        if !mapped.owedRoots.isEmpty { onNotice(.rootsOwed(mapped.owedRoots)) }
    }

    // Split only at the core's own limits; earlier parts carry no cursor, so a cut never marks
    // events as applied that are not.
    private func send(_ changes: [FileChange], cursor: UInt64, core: CoreClient) {
        var part: [FileChange] = []
        var text = 0
        var parts: [[FileChange]] = []
        for change in changes {
            let size = change.path.utf8.count + change.oldPath.utf8.count
            if !part.isEmpty, part.count >= maxBatchRecords || text + size > maxBatchText {
                parts.append(part)
                part = []
                text = 0
            }
            part.append(change)
            text += size
        }
        parts.append(part)
        for (index, batch) in parts.enumerated() {
            let last = index == parts.count - 1
            do {
                try core.filesChanged(batch, cursor: last ? cursor : 0)
            } catch {
                log.write(.warn, "a file change batch was refused: \(error.kind)")
            }
        }
    }

    private func logMinute(_ counts: FeedCounts, at t: UInt64) {
        let line: String? = lock.withLock {
            minute.add(counts)
            guard minuteLogThrottle.shouldLog(at: t) else { return nil }
            defer { minute = FeedCounts() }
            return minute.line
        }
        if let line { log.write(.info, line) }
    }
}

/// What a callback found that the feed acts on, on main.
public enum FeedNotice: Sendable, Equatable {
    case historyDone(events: Int)
    case idsWrapped
    case rootChanged
    case volumesChanged
    /// Roots owed one look each (a root that changed, or its own volume came or went).
    case rootsOwed([String])
    case accessRevoked
}

/// The FSEvents feed into the core: one stream over the watched roots on a private serial queue;
/// the callback maps, stats and calls the core on that queue and never touches main per event.
/// Idle, nothing runs: no timer, it wakes only when the system delivers.
@MainActor
public final class FileFeed {
    /// FSEvents caps exclusion paths at 8 per stream (`FSEventStreamSetExclusionPaths`).
    private static let maxExclusionPaths = 8
    /// Maximum automatic stream-start retries per launch before reporting failure.
    private static let maxStartRetries = 5
    /// Backoff before retrying a failed FSEvents stream start.
    private static let retryDelay: Duration = .seconds(60)

    public let queue = DispatchQueue(label: "flash.files.events", qos: .utility)
    private let source: FileEventSource
    private let state: FeedQueueState
    private let scheduler: Scheduler
    private let log: LogSink
    private var stream: FileEventStream?
    private var request: StreamRequest?
    private var retries = 0
    private var retryWork: (any ScheduledWork)?
    public private(set) var rules: FeedRules
    public private(set) var watched: [String] = []
    /// Called on main for what a callback found.
    public var onNotice: (@MainActor (FeedNotice) -> Void)?
    /// A start that failed five times: the menu says changes are not watched.
    public private(set) var hasFailed = false
    /// Called after a failed start's retry, so its owner resumes as a launch would.
    public var onRetry: (@MainActor () -> Void)?
    /// Lines for the timing log, written on main.
    public var timing: (@MainActor (String) -> Void)?

    public init(
        core: CoreClient, rules: FeedRules, source: FileEventSource, scheduler: Scheduler, services: FeedServices
    ) {
        self.source = source
        self.scheduler = scheduler
        self.log = services.log
        self.rules = rules
        state = FeedQueueState(core: core, rules: rules, services: services)
        state.setNoticeSink { [weak self] notice in
            DispatchQueue.main.async {
                MainActor.assumeIsolated { self?.onNotice?(notice) }
            }
        }
    }

    public var isRunning: Bool { stream != nil }

    /// Replaces the rules the next events are mapped with; the stream is restarted by the caller
    /// when the watched folders or the exclusions change.
    public func update(rules: FeedRules, protected: [String]) {
        self.rules = rules
        state.update(rules: rules, protected: protected)
    }

    /// The roots that are watched: every root the blocked list does not cover.
    static func watchedRoots(_ rules: FeedRules) -> [String] {
        rules.spelling.roots.map(\.configured).filter { !rules.isBlocked($0) }
    }

    /// Up to eight folders the system filters out before delivery, in this order: the blocked paths
    /// under a root, each root's children named in the skip list, then its hidden folders; one that
    /// lies inside another is dropped first so no slot is spent twice.
    static func exclusions(_ rules: FeedRules, roots: [String], children: (String) -> [String]) -> [String] {
        var out: [String] = []
        for blocked in rules.blocked where roots.contains(where: { isAtOrBelow(blocked, $0) }) {
            out.append(blocked)
        }
        for root in roots {
            for name in children(root) where rules.skip.contains(name.lowercased()) {
                out.append(trimmedPath(root) + "/" + name)
            }
        }
        if rules.skipsHidden {
            for root in roots {
                for name in children(root).sorted() where name.hasPrefix(".") {
                    out.append(trimmedPath(root) + "/" + name)
                }
            }
        }
        var kept: [String] = []
        for path in out where !kept.contains(where: { isAtOrBelow(path, $0) }) {
            kept.removeAll { isAtOrBelow($0, path) }
            kept.append(path)
        }
        // Keep the given order among the survivors.
        let ordered = out.filter { p in kept.contains { folderKey($0) == folderKey(p) } }
        var seen = Set<String>()
        return Array(ordered.filter { seen.insert(folderKey($0)).inserted }.prefix(Self.maxExclusionPaths))
    }

    /// The folder names directly inside `root`, read once per stream start from the listing's own
    /// entry types: no child is statted, so a protected folder among them is never touched.
    public nonisolated static func childFolders(_ root: String) -> [String] {
        withMaterializationOff {
            guard let dir = opendir(root) else { return [] }
            defer { closedir(dir) }
            var names: [String] = []
            while let entry = readdir(dir) {
                guard entry.pointee.d_type == DT_DIR else { continue }
                let name = withUnsafeBytes(of: entry.pointee.d_name) { raw -> String? in
                    guard let base = raw.bindMemory(to: CChar.self).baseAddress else { return nil }
                    return String(validatingCString: base)
                }
                if let name, name != ".", name != ".." { names.append(name) }
            }
            return names
        }
    }

    /// Starts the stream from `sinceWhen`. False when it could not start; it is tried again after
    /// 60 s, at most five times per launch.
    @discardableResult
    public func start(sinceWhen: UInt64, children: (String) -> [String] = FileFeed.childFolders) -> Bool {
        stopStream()
        let roots = Self.watchedRoots(rules)
        watched = roots
        guard !roots.isEmpty, !state.isClosed else { return false }
        let excluded = Self.exclusions(rules, roots: roots, children: children)
        let request = StreamRequest(
            paths: roots, sinceWhen: sinceWhen, latency: fileStreamLatency, exclusions: excluded)
        self.request = request
        let state = self.state
        guard let (stream, exclusionsSet) = source.start(request, queue: queue, onEvents: { state.handle($0) })
        else {
            log.write(.error, "the file change stream did not start (try \(retries + 1) of \(Self.maxStartRetries))")
            scheduleRetry()
            return false
        }
        if !exclusionsSet {
            log.write(.warn, "the stream took none of its \(excluded.count) exclusion paths; the prefilter drops them")
        }
        self.stream = stream
        hasFailed = false
        timing?(
            "files stream history=\(sinceWhen == streamSinceNow ? 0 : 1) exclusions=\(excluded.count) latency_ms=\(fileStreamLatency.wholeMilliseconds)"
        )
        return true
    }

    private func scheduleRetry() {
        guard retries < Self.maxStartRetries else {
            hasFailed = true
            return
        }
        retries += 1
        hasFailed = true
        retryWork?.cancel()
        retryWork = scheduler.schedule(after: Self.retryDelay) { [weak self] in
            self?.onRetry?()
        }
    }

    /// The id the next stream resumes from, so nothing between the two is lost: every pending event
    /// is delivered first, and a stream that delivered nothing yet still answers its `sinceWhen`
    /// (SinceNow), so the system's current id is taken before the old stream stops.
    public func restartID() -> UInt64 {
        // Read before the flush: an event after the flush is neither delivered to the old stream
        // nor, with a later id as `sinceWhen`, to the new one.
        let current = source.currentEventId()
        guard let stream else { return current }
        stream.flushSync()
        let latest = stream.latestEventId
        return latest == streamSinceNow ? current : latest
    }

    /// Restarts with the current rules, from where the old stream ended.
    @discardableResult
    public func restart() -> Bool {
        start(sinceWhen: restartID())
    }

    /// Stops the stream and waits for a running callback; the core is kept, so `start` brings
    /// the stream back.
    public func stop() {
        retryWork?.cancel()
        retryWork = nil
        stopStream()
        queue.sync {}
    }

    private func stopStream() {
        stream?.stop()
        stream = nil
    }

    /// Stops the stream, waits for a running callback, then drops the core: work after this sends
    /// nothing. Called before the core is freed.
    public func close() {
        stop()
        state.close()
    }
}
