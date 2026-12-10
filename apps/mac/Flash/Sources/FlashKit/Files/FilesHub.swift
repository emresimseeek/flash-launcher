import AppKit
import FlashCore
import Foundation

/// The OS seams of file search; the logic tests replace every one, so none of them opens a real
/// stream, probes the Library or reads a volume.
public struct FileServices: Sendable {
    public var source: FileEventSource
    public var stat: DiskStat
    /// Nil makes the probe answer denied without a single call (the timing-mode override).
    public var targets: AccessProbeTargets?
    public var volumes: VolumeReads
    public var home: String
    public var realpath: @Sendable (String) -> String?
    /// Reads the mount points and hands them back on main.
    public var readMounts: ReadMounts

    /// The mount points with their facts, as `VolumeReads.mounts` gives them.
    public typealias Mounts = [(path: String, facts: VolumeFacts)]
    public typealias ReadMounts = @MainActor (VolumeReads, @escaping @MainActor @Sendable (Mounts) -> Void) -> Void

    public init(
        source: FileEventSource, stat: DiskStat, targets: AccessProbeTargets?, volumes: VolumeReads, home: String,
        realpath: @escaping @Sendable (String) -> String? = RootSpelling.systemRealpath,
        readMounts: @escaping ReadMounts = FileServices.mountsOffMain
    ) {
        self.source = source
        self.stat = stat
        self.targets = targets
        self.volumes = volumes
        self.home = home
        self.realpath = realpath
        self.readMounts = readMounts
    }

    /// `mountedVolumeURLs` "may block if I/O is required", so it runs on a utility queue.
    public static let mountsOffMain: ReadMounts = { volumes, done in
        DispatchQueue.global(qos: .utility).async {
            let found = volumes.mounts()
            DispatchQueue.main.async {
                MainActor.assumeIsolated { done(found) }
            }
        }
    }

    public static func live() -> FileServices {
        let home = NSHomeDirectory()
        return FileServices(
            source: SystemFileEventSource(), stat: SystemDiskStat(), targets: SystemProbeTargets(home: home),
            volumes: SystemVolumeReads(), home: home)
    }
}

/// The files lines of the menu and the files scope, most serious first.
public enum FilesLine: String, Sendable, Equatable {
    case failed, stream, full, indexing, access, none

    public func text(scanned: UInt64) -> String {
        switch self {
        case .failed: "Couldn't scan your files. Flash will try again next time it opens."
        case .stream: "Live file updates are paused"
        case .full: "Too many files to watch: remove a folder in Settings > Files"
        case .indexing: "Finding your files…"
        case .access: "Files: allow Full Disk Access to search Desktop, Documents and Downloads"
        case .none: ""
        }
    }
}

/// Runtime context passed into `FilesHub`.
@MainActor
public struct FilesHubContext {
    public var scheduler: Scheduler
    public var log: LogSink
    public var probe: TimingProbe
    public var workspaceCenter: NotificationCenter
    public var isPowerLow: Bool
    public var isTimingMode: Bool
    /// Active browser/integration home when `--integration-home` overrides the user's home.
    public var integrationHome: String?

    public init(
        scheduler: Scheduler, log: LogSink, probe: TimingProbe, workspaceCenter: NotificationCenter,
        isPowerLow: Bool, isTimingMode: Bool, integrationHome: String? = nil
    ) {
        self.scheduler = scheduler
        self.log = log
        self.probe = probe
        self.workspaceCenter = workspaceCenter
        self.isPowerLow = isPowerLow
        self.isTimingMode = isTimingMode
        self.integrationHome = integrationHome
    }
}

/// Everything file search does in the app: Full Disk Access and the blocked list, the FSEvents
/// feed, scan scheduling, priority and the status lines. Created after the core, closed before it.
@MainActor
public final class FilesHub {
    private let core: CoreClient
    private let services: FileServices
    private let scheduler: Scheduler
    private let log: LogSink
    private let probe: TimingProbe
    private let workspaceCenter: NotificationCenter
    private let resumeFile: URL
    private let isPowerLow: Bool
    private let isTimingMode: Bool
    private let integrationHome: String?
    public let access: DiskAccess
    public private(set) var accessState: AccessState = .unknown
    public private(set) var blocked: [String] = []
    /// Roots on a volume that is not local, for the settings page's label.
    public private(set) var nonLocal: [String] = []
    public private(set) var roots: [String] = []
    public private(set) var status: IndexStatus?
    public private(set) var priority: IndexPriority = .normal
    public private(set) var feed: FileFeed?
    public let scans: ScanScheduler
    private var power: PowerState?
    private var observers: [NSObjectProtocol] = []
    private var hasStarted = false
    private var settingsWork: (any ScheduledWork)?
    private var didScanFail = false
    /// The core refused the last blocked list, so it may hold an older or empty one: nothing may
    /// walk or send changes until a list is taken (fail closed).
    public private(set) var isBlockedRefused = false
    /// The mount points were read once. Until then a volume mounted inside a root is not in the
    /// blocked list, so the stream, scans and rescans wait.
    private var haveMountsBeenRead = false
    private var loadedBeforeMounts: IndexStatus?
    private var isScanWaiting = false
    private var isClosed = false
    /// Mount reads asked for and the newest one applied: reads run concurrently and one that may
    /// block on I/O can answer after a later one, whose list it must not replace.
    private var mountReadsAsked = 0
    private var mountReadApplied = 0
    private var lastLineCode: FilesLine?
    /// The process CPU clock when the running scan started (timing mode), for the scan end line.
    private var scanCPUStart: UInt64 = 0
    /// Roots were refused for this launch (timing mode, outside the temporary folder).
    public private(set) var isRefused = false
    /// Called on main after anything the menu, the settings page or the files scope shows changed.
    public var onChange: (@MainActor () -> Void)?
    /// Roots the core lists as unreachable or expired, in its spelling, for the settings page.
    public private(set) var unreachableRoots: [String] = []
    public private(set) var expiredRoots: [String] = []
    /// Roots owed one look each (in this app's spelling), sent together once the triggers of one
    /// volume change are over and the mount points are read again.
    private var owedLooks: [String] = []
    private var owedWork: (any ScheduledWork)?
    /// The mount read the owed looks wait for; nil while the window still runs.
    private var owedRead: Int?
    private var doLooksWait = false

    /// Longer than the stream's 2 s latency, so a root's RootChanged lands in the same window as the
    /// workspace notice of its mount, and a plug, pull and plug costs one look of the final state.
    static let rootLookWindow: Duration = .seconds(3)

    public init(core: CoreClient, services: FileServices, dataFolder: URL, context: FilesHubContext) {
        self.core = core
        self.services = services
        self.scheduler = context.scheduler
        self.log = context.log
        self.probe = context.probe
        self.workspaceCenter = context.workspaceCenter
        self.isPowerLow = context.isPowerLow
        self.isTimingMode = context.isTimingMode
        self.integrationHome = context.integrationHome
        resumeFile = StreamResume.file(in: dataFolder)
        access = DiskAccess(targets: services.targets)
        weak var weakSelf: FilesHub?
        scans = ScanScheduler(scheduler: context.scheduler) { weakSelf?.scanNow() }
        weakSelf = self
    }

    // MARK: start

    /// Probes access and sets the blocked list and the priority before the core's first scan or
    /// batch can happen; the stream starts once the index has loaded and the mount points are read.
    /// The protected folders go in at once, so a row below one is never opened in between; the
    /// mount points, read off main, join the list before anything walks.
    public func start(power: PowerState) {
        self.power = power
        loadRoots()
        refreshAccess(fresh: true, restart: false)
        applyPriority()
        for name in [NSWorkspace.didMountNotification, NSWorkspace.didUnmountNotification] {
            observers.append(
                workspaceCenter.addObserver(forName: name, object: nil, queue: .main) { [weak self] note in
                    let volume = note.userInfo?[NSWorkspace.volumeURLUserInfoKey] as? URL
                    MainActor.assumeIsolated { self?.volumesChanged(volume) }
                })
        }
        volumesChanged(nil)
    }

    /// The roots the core expands from `[files] roots`, as the feed watches them.
    private func loadRoots() {
        roots = ((try? core.indexRoots()) ?? []).map(\.path)
        // A test launch watches and scans only scratch folders: a root outside the temporary folder
        // would be the user's own files.
        if isTimingMode {
            let temp = trimmedPath(NSTemporaryDirectory())
            let allowed = [temp, services.realpath(temp) ?? temp]
            isRefused = roots.contains { root in !allowed.contains { isAtOrBelow(root, $0) } }
            if isRefused {
                log.write(.error, "test launch with file roots outside the temporary folder: file search stays off")
            }
        }
    }

    /// The roots the blocked list does not cover: the only ones resolved, statted or watched.
    private var watchedRoots: [String] {
        roots.filter { root in !blocked.contains { isAtOrBelow(root, $0) } }
    }

    private func rules() -> FeedRules {
        let skip = (try? core.setting("files.skip")).flatMap(TomlList.decode) ?? []
        let skipsHidden = core.boolSetting("files.skip_hidden") ?? true
        return FeedRules(
            spelling: RootSpelling(roots: watchedRoots, realpath: services.realpath), blocked: blocked, skip: skip,
            skipsHidden: skipsHidden)
    }

    private func updateResume(_ mutate: (inout StreamResume) -> Void) {
        var resume = StreamResume.load(from: resumeFile) ?? StreamResume()
        mutate(&resume)
        resume.save(to: resumeFile)
    }

    private func refreshFeedRules() {
        feed?.update(rules: rules(), protected: accessState.isGranted ? protectedFolders(home: services.home) : [])
    }

    private func sendChanges(_ changes: [FileChange]) {
        let core = self.core
        feed?.queue.async {
            _ = try? core.filesChanged(changes, cursor: 0)
        }
    }

    /// The first status after the load: start the stream as the resume table says.
    private func indexLoaded(_ status: IndexStatus) {
        guard !hasStarted, !isRefused else { return }
        guard mayWalk else {
            loadedBeforeMounts = status
            return
        }
        hasStarted = true
        let listed = (try? core.indexRoots()) ?? []
        let away = listed.filter { $0.state == .unreachable || $0.state == .expired }.map(\.path)
        let stored = StreamResume.load(from: resumeFile)
        // A stick that came back while Flash was closed has a device the table never saw; its root
        // gets its own look below, so it must not cost a full rescan here.
        let devices = deviceIDs(leavingOut: away)
        let matches = stored?.matches(devices) == true
        var since = streamSinceNow
        var rescanAll = false
        if status.state == .ready {
            if matches, status.cursor != 0 {
                since = status.cursor
            } else if matches, let id = stored?.scanStartEventId {
                since = id
            } else {
                rescanAll = true
            }
        }
        startFeed(since: since)
        // Looks owed before the stream existed (a notice while the index loaded) and looks a quit
        // cut off inside their window (stored) go out now, after the resume match.
        let owed = (stored?.owedRoots ?? []) + owedLooks
        owedLooks = []
        doLooksWait = false
        clearStoredLooks()
        if rescanAll {
            // The full scan looks at every root itself.
            sendRescanAll()
            return
        }
        // Once per launch: a root that was away at the last look, and one pulled while Flash was
        // closed (still READ, so its rows would stay searchable), are looked at again.
        let failing = watchedRoots.filter { root in
            withMaterializationOff {
                var entry = Darwin.stat()
                return stat(root, &entry) != 0
            }
        }
        sendRootLooks(away + failing + owed)
    }

    private func clearStoredLooks() {
        guard StreamResume.load(from: resumeFile)?.owedRoots != nil else { return }
        updateResume { $0.owedRoots = nil }
    }

    private func startFeed(since: UInt64) {
        let feed =
            self.feed
            ?? FileFeed(
                core: core, rules: rules(), source: services.source, scheduler: scheduler,
                services: FeedServices(
                    stat: services.stat,
                    volumeAllowed: { [volumes = services.volumes] path in
                        volumes.facts(of: path).map { $0.isLocal && $0.isInternal == true } ?? false
                    }, access: access, log: log, lines: probe.lines))
        if self.feed == nil {
            feed.onNotice = { [weak self] notice in self?.notice(notice) }
            feed.onRetry = { [weak self] in self?.retryFeed() }
            feed.timing = { [probe] line in probe.write(line) }
            self.feed = feed
        }
        refreshFeedRules()
        feed.start(sinceWhen: since)
        let devices = deviceIDs().compactMapValues { $0 }
        updateResume { $0.devices = devices }
        changed()
    }

    // A retry resumes as a launch does: from the core's cursor when the history is the same, else
    // from now with one full rescan.
    private func retryFeed() {
        guard mayWalk else { return }
        let status = try? core.indexStatus()
        let matches = StreamResume.load(from: resumeFile)?.matches(deviceIDs()) == true
        if let cursor = status?.cursor, cursor != 0, matches {
            startFeed(since: cursor)
        } else {
            startFeed(since: streamSinceNow)
            sendRescanAll()
        }
    }

    /// The history id per device of the roots, keyed by the device number as text. A root that is
    /// a link is walked and watched where it leads, so its device is the target's.
    private func deviceIDs(leavingOut away: [String] = []) -> [String: String?] {
        var out: [String: String?] = [:]
        for root in watchedRoots where !away.contains(where: { folderKey($0) == folderKey(root) }) {
            let device: dev_t? = withMaterializationOff {
                var entry = Darwin.stat()
                return stat(root, &entry) == 0 ? entry.st_dev : nil
            }
            guard let device else { continue }
            out[String(device)] = services.source.historyID(device: device)
        }
        return out
    }

    private func sendRescanAll() {
        guard mayWalk else { return }
        sendChanges([FileChange(kind: .rescanAll)])
    }

    // MARK: access and the blocked list

    /// Probes again (on activation, on a timer while a page that shows it is visible); a change
    /// sets a new blocked list and restarts the stream with its exclusions.
    public func refreshAccess(fresh: Bool = false, restart: Bool = true) {
        let state = access.state(fresh: fresh)
        let changedAccess = state != accessState
        accessState = state
        let found = BlockedList.classify(
            access: state, home: services.home, roots: roots, volumes: services.volumes, mounts: mounts)
        nonLocal = found.nonLocal
        var next = found.blocked
        if !state.isGranted, let integrationHome, folderKey(integrationHome) != folderKey(services.home),
            integrationHome != "/"
        {
            var seen = Set(next.map(folderKey))
            for path in protectedFolders(home: integrationHome) where seen.insert(folderKey(path)).inserted {
                next.append(path)
            }
        }
        // A refused list is offered again on every refresh until the core takes one.
        if next != blocked || isBlockedRefused || !hasStarted && blocked.isEmpty && changedAccess {
            // A stream that starts inside the call (a list taken after a refusal) has the new
            // rules already.
            let wasRunning = feed?.isRunning == true
            setBlocked(next)
            if restart, wasRunning, let feed, feed.isRunning {
                refreshFeedRules()
                feed.restart()
            }
        } else if changedAccess {
            changed()
        }
        if changedAccess {
            log.write(.info, "full disk access \(state.rawValue)")
        }
    }

    private var mounts: FileServices.Mounts = []

    private func setBlocked(_ list: [String]) {
        blocked = list
        let wasRefused = isBlockedRefused
        do {
            try core.setBlockedPaths(list)
            isBlockedRefused = false
        } catch {
            // The app still checks its own list before every open and preview; the core's walk
            // and events are what must stop.
            isBlockedRefused = true
            // Also cancels a start retry that is waiting: recovery starts the stream itself.
            feed?.stop()
            if !wasRefused {
                log.write(.error, "the blocked folders were refused: \(error.kind); file search waits")
            }
        }
        if wasRefused, !isBlockedRefused { resumeWaitingWork() }
        // The call may set or clear STALE; act on the status as it is now.
        if let status = try? core.indexStatus() {
            self.status = status
            if hasStarted { scans.statusChanged(status) }
        }
        changed()
    }

    // Also read at launch: a volume already mounted inside a root raises no notice, and it must be
    // blocked before anything walks.
    func volumesChanged(_ volume: URL?) {
        let roots = self.roots
        let path = volume?.path(percentEncoded: false)
        // The roots on that volume: the core keeps an absent root's entries hidden and merges them
        // back on one walk, so each is owed one look instead of a full rescan.
        if let path {
            oweLooks(roots.filter { isAtOrBelow($0, path) })
        }
        mountReadsAsked += 1
        let read = mountReadsAsked
        services.readMounts(services.volumes) { [weak self] found in
            guard let self, !self.isClosed else { return }
            if read > self.mountReadApplied {
                self.mountReadApplied = read
                self.mounts = found
                self.refreshAccess()
                if !self.haveMountsBeenRead {
                    self.haveMountsBeenRead = true
                    self.resumeWaitingWork()
                }
                if let owed = self.owedRead, read >= owed {
                    self.owedRead = nil
                    self.sendOwedLooks()
                }
            }
            guard let path else { return }
            if roots.contains(where: { isAtOrBelow($0, path) }) {
                self.restartFeed()
            } else if roots.contains(where: { isAtOrBelow(path, $0) }) {
                // A volume mounted inside a root is not the root's own volume: the core keeps no
                // state for it, so a full rescan still brings the index in line.
                self.restartFeed()
                self.sendRescanAll()
            }
        }
    }

    /// Adds `roots` to the looks owed and restarts the window: the looks go out once no trigger
    /// came for its length.
    func oweLooks(_ roots: [String]) {
        guard !roots.isEmpty, !isClosed else { return }
        for root in roots where !owedLooks.contains(where: { folderKey($0) == folderKey(root) }) {
            owedLooks.append(root)
        }
        // The stream's history already moved past the trigger, so a quit inside the window must not
        // lose the look: the next launch sends what is stored here.
        let owed = owedLooks
        updateResume { $0.owedRoots = owed }
        owedWork?.cancel()
        // A read asked for by the window this trigger restarts must not send the new roots early.
        owedRead = nil
        owedWork = scheduler.schedule(after: Self.rootLookWindow) { [weak self] in
            guard let self, !self.isClosed else { return }
            self.owedWork = nil
            // One more mount read, so the blocked list that read gives is in the core before any
            // root is probed: a returning volume without access is blocked first and never read.
            self.owedRead = self.mountReadsAsked + 1
            self.volumesChanged(nil)
        }
    }

    private func sendOwedLooks() {
        // Before the stream started there is no queue to send on, and the device table must stay
        // as the last run left it until the launch has matched it: the launch sends these itself.
        guard mayWalk, hasStarted else {
            doLooksWait = true
            return
        }
        let owed = owedLooks
        owedLooks = []
        sendRootLooks(owed)
        // A remount may give the volume a new device number; without this the next launch's
        // resume match would fail and cost a full rescan.
        let devices = deviceIDs().compactMapValues { $0 }
        updateResume {
            $0.devices = devices
            $0.owedRoots = nil
        }
    }

    /// One batch of RESCAN_DIR, one per root, each in the core's spelling.
    private func sendRootLooks(_ owed: [String]) {
        guard !owed.isEmpty, mayWalk else { return }
        let listed = (try? core.indexRoots()) ?? []
        var paths: [String] = []
        for root in owed {
            guard let match = listed.first(where: { folderKey($0.path) == folderKey(root) }) else {
                continue
            }
            guard match.state != .blocked, !isBlocked(match.path),
                !paths.contains(where: { folderKey($0) == folderKey(match.path) })
            else { continue }
            paths.append(match.path)
        }
        guard !paths.isEmpty else { return }
        sendChanges(paths.map { FileChange(kind: .rescanDirectory, isDirectory: true, path: $0) })
    }

    /// The core holds the blocked list the app computed, mount points included: only then may the
    /// stream run, a scan start or a rescan go out.
    private var mayWalk: Bool { haveMountsBeenRead && !isBlockedRefused }

    private func restartFeed() {
        guard mayWalk else { return }
        feed?.restart()
    }

    // What waited for the mount points or for a list the core takes: the stream's start, a scan.
    private func resumeWaitingWork() {
        guard mayWalk else { return }
        if let status = loadedBeforeMounts {
            loadedBeforeMounts = nil
            indexLoaded(status)
        } else if hasStarted, let feed, !feed.isRunning {
            // A stream stopped by a refusal, or one whose start failed and whose retry the refusal
            // cancelled: started again as a retry starts it.
            retryFeed()
        }
        if isScanWaiting {
            isScanWaiting = false
            scanNow()
        }
        if doLooksWait {
            doLooksWait = false
            sendOwedLooks()
        }
    }

    /// A file the user tried to open is gone: one Removed change so its row goes at once.
    public func fileGone(_ path: String) {
        sendChanges([FileChange(kind: .removed, path: path)])
    }

    /// True when `path` lies at or below a blocked path: nothing there may be touched.
    public func isBlocked(_ path: String) -> Bool {
        blocked.contains { isAtOrBelow(path, $0) }
    }

    // MARK: scans and priority

    private func scanNow() {
        guard !isRefused else { return }
        refreshAccess(fresh: true)
        guard mayWalk else {
            isScanWaiting = true
            return
        }
        let scanStart = services.source.currentEventId()
        updateResume { $0.scanStartEventId = scanStart }
        didScanFail = false
        do {
            try core.scanFiles()
            if probe.isEnabled { scanCPUStart = clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID) }
            probe.write("scan start t=\(uptimeNanoseconds())")
        } catch {
            log.write(.warn, "a file scan could not start: \(error.kind)")
        }
    }

    /// Low Power Mode, a hot Mac or the test override: background priority with one walking thread.
    public func applyPriority() {
        let low = isPowerLow || power?.isLowPower == true || power?.isHot == true
        let next: IndexPriority = low ? .low : .normal
        guard next != priority || !hasStarted else { return }
        priority = next
        try? core.setIndexPriority(next)
        probe.write("files priority=\(next == .low ? "low" : "normal")")
    }

    /// "Rebuild Index" in settings.
    public func rebuild() {
        scans.rebuild()
    }

    // MARK: events

    /// The core's progress: the first status after the load starts the stream; every one updates
    /// the lines and the scheduler.
    public func indexProgress(_ status: IndexStatus) {
        let was = self.status
        self.status = status
        probe.write(
            "index state=\(status.rawState) scanned=\(status.scanned) entries=\(status.entries) flags=\(status.rawFlags)"
        )
        if status.state != .loading, !hasStarted {
            indexLoaded(status)
        }
        // Only while a root is away, or right after the last one came back: the notes then clear.
        if status.isUnreachable || was?.isUnreachable == true || !unreachableRoots.isEmpty || !expiredRoots.isEmpty {
            let listed = (try? core.indexRoots()) ?? []
            unreachableRoots = listed.filter { $0.state == .unreachable }.map(\.path)
            expiredRoots = listed.filter { $0.state == .expired }.map(\.path)
        }
        if status.state == .ready, was?.state == .scanning {
            // The walk threads are the core's, inside this process, so the process clock covers them.
            let cpu = probe.isEnabled ? clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID) &- scanCPUStart : 0
            probe.write("scan end t=\(uptimeNanoseconds()) cpu_ns=\(cpu)")
            log.write(.info, "file scan finished: \(status.entries) entries")
        }
        scans.statusChanged(status)
        changed()
    }

    /// The settings page or a hand edit changed `[files]`: once quiet for 2 s, the roots are read
    /// again, the blocked list recomputed and the stream restarted.
    public func settingsChanged() {
        settingsWork?.cancel()
        settingsWork = scheduler.schedule(after: ScanScheduler.staleDelay) { [weak self] in
            guard let self else { return }
            self.settingsWork = nil
            self.loadRoots()
            self.refreshAccess(restart: false)
            if self.hasStarted, !self.isRefused, self.mayWalk {
                self.refreshFeedRules()
                self.feed?.restart()
            }
            self.scans.settingsChanged()
        }
    }

    /// A background error from the core while a scan ran: the scan failed.
    public func errorDuringScan() {
        if status?.state == .scanning || scans.isScanning {
            didScanFail = true
            changed()
        }
    }

    private func notice(_ notice: FeedNotice) {
        switch notice {
        case .historyDone(let events):
            probe.write("files stream history_done events=\(events)")
        case .idsWrapped:
            StreamResume().save(to: resumeFile)
        case .rootChanged:
            restartFeed()
        case .volumesChanged:
            volumesChanged(nil)
        case .rootsOwed(let roots):
            oweLooks(roots)
        case .accessRevoked:
            refreshAccess(fresh: true)
        }
    }

    // MARK: lines

    /// The index line first (failed > stream failed > full > indexing), then the access line.
    public var lines: [FilesLine] {
        var out: [FilesLine] = []
        if didScanFail || isBlockedRefused {
            out.append(.failed)
        } else if feed?.hasFailed == true {
            out.append(.stream)
        } else if status?.isTruncated == true {
            out.append(.full)
        } else if status?.state == .scanning {
            out.append(.indexing)
        }
        if !accessState.isGranted { out.append(.access) }
        return out
    }

    private func changed() {
        let code = lines.first ?? .none
        if code != lastLineCode {
            lastLineCode = code
            probe.write("status files_\(code.rawValue)")
        }
        onChange?()
    }

    // MARK: quit

    /// Stops the stream and drops the core reference; called before the core is freed.
    public func close() {
        scans.cancel()
        isClosed = true
        loadedBeforeMounts = nil
        isScanWaiting = false
        doLooksWait = false
        owedWork?.cancel()
        settingsWork?.cancel()
        for observer in observers {
            workspaceCenter.removeObserver(observer)
        }
        observers.removeAll()
        feed?.close()
    }
}
