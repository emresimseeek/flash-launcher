import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

private let home = "/Users/flash-test"

@Suite struct DiskAccessTests {
    @Test func probeOrderAndOutcomes() {
        let open = FakeTargets([.open, .open, .missing])
        #expect(DiskAccess(targets: open).state() == .granted)
        #expect(open.checked.withLock { $0 } == [0, 1, 2], "every target, in order")
        #expect(DiskAccess(targets: FakeTargets([.open, .eperm, .open])).state() == .denied)
        #expect(DiskAccess(targets: FakeTargets([.missing, .missing, .missing])).state() == .unknown)
    }

    @Test func unknownIsTreatedAsDenied() {
        #expect(!AccessState.unknown.isGranted)
        let list = BlockedList.classify(access: .unknown, home: home, roots: [home], volumes: FakeVolumes(), mounts: [])
            .blocked
        #expect(list.contains(home + "/Desktop"))
    }

    @Test func probeNeverTouchesProtectedFolders() {
        let targets = SystemProbeTargets(home: home)
        // The targets are data other apps keep, never a folder the user grants one by one.
        let mirror = String(describing: Mirror(reflecting: targets).children.map(\.value))
        for folder in ["Desktop", "Documents", "Downloads"] {
            #expect(!mirror.contains(home + "/" + folder))
        }
        #expect(mirror.contains(home + "/Library/Safari"))
    }

    @Test func deniedOverrideMakesNoProbeSyscall() {
        let access = DiskAccess(targets: nil)
        #expect(access.state(fresh: true) == .denied)
        #expect(access.probes == 0)
        #expect(access.lastOutcomes.isEmpty)
    }

    @Test func probeIsCachedForASecond() {
        let targets = FakeTargets([.open])
        let clock = ClockBox()
        let access = DiskAccess(targets: targets, now: { clock.now })
        _ = access.state()
        _ = access.state()
        #expect(targets.checked.withLock { $0.count } == 1)
        clock.now += 1_500_000_000
        _ = access.state()
        #expect(targets.checked.withLock { $0.count } == 2)
    }

    @Test func blockedListPerState() {
        let protected = protectedFolders(home: home)
        // Without access the protected folders are blocked whatever the roots are.
        let denied = BlockedList.classify(
            access: .denied, home: home, roots: ["/var/folders/x/T/tree"], volumes: FakeVolumes(), mounts: []
        ).blocked
        #expect(denied == protected)
        // A root that is a link into a cloud folder, read as text only.
        var volumes = FakeVolumes()
        volumes.links[home + "/Dropbox"] = "Library/CloudStorage/Dropbox"
        let linked = BlockedList.classify(
            access: .denied, home: home, roots: [home + "/Dropbox"], volumes: volumes, mounts: []
        ).blocked
        #expect(linked.contains(home + "/Dropbox"))
        // An external disk that is not flagged removable is still not internal.
        volumes.facts["/Volumes/Ext"] = VolumeFacts(isLocal: true, isInternal: false)
        let external = BlockedList.classify(
            access: .denied, home: home, roots: ["/Volumes/Ext"], volumes: volumes, mounts: []
        ).blocked
        #expect(external.contains("/Volumes/Ext"))
        // A network root and a network mount inside a root: blocked with access too.
        volumes.facts["/Volumes/Share"] = VolumeFacts(isLocal: false, isInternal: nil)
        let mounts = [(path: home + "/mnt", facts: VolumeFacts(isLocal: false, isInternal: nil))]
        let granted = BlockedList.classify(
            access: .granted, home: home, roots: ["/Volumes/Share", "/Volumes/Ext", home], volumes: volumes,
            mounts: mounts
        ).blocked
        #expect(granted == ["/Volumes/Share", home + "/mnt"])
    }

    @Test func mountedVolumesInsideRootsAreBlocked() {
        let mounts = [
            (path: home + "/usb", facts: VolumeFacts(isLocal: true, isInternal: false)),
            (path: "/", facts: VolumeFacts(isLocal: true, isInternal: true)),
        ]
        let denied = BlockedList.classify(
            access: .denied, home: home, roots: [home], volumes: FakeVolumes(), mounts: mounts
        ).blocked
        #expect(denied.contains(home + "/usb"))
        #expect(!denied.contains("/"))
        let granted = BlockedList.classify(
            access: .granted, home: home, roots: [home], volumes: FakeVolumes(), mounts: mounts
        ).blocked
        #expect(granted.isEmpty, "a local disk with access is walked")
    }

    @Test func overrideNeedsTimingFile() {
        let plain = DataPaths.resolve(
            arguments: ["Flash", "--fda-override", "denied", "--files", "off"],
            defaults: DataPaths(dataFolder: URL(filePath: "/d"), cache: URL(filePath: "/c")))
        #expect(!plain.switches.isFullDiskAccessDenied)
        #expect(plain.switches.isFilesOn, "a normal launch always searches files")
        let timed = DataPaths.resolve(
            arguments: ["Flash", "--timing-file", "/t", "--fda-override", "denied", "--files", "on"],
            defaults: DataPaths(dataFolder: URL(filePath: "/d"), cache: URL(filePath: "/c")))
        #expect(timed.switches.isFullDiskAccessDenied)
        #expect(timed.switches.isFilesOn)
        let quiet = DataPaths.resolve(
            arguments: ["Flash", "--timing-file", "/t"],
            defaults: DataPaths(dataFolder: URL(filePath: "/d"), cache: URL(filePath: "/c")))
        #expect(!quiet.switches.isFilesOn, "a test launch scans nothing unless it asks")
    }

    @Test func paneNamesFullDiskAccessByVersion() {
        for minor in [0, 2] {
            let names = PaneNames.forVersion(
                OperatingSystemVersion(majorVersion: 27, minorVersion: minor, patchVersion: 0))
            #expect(names.fullDiskAccessName == "Full Disk Access")
            #expect(names.fullDiskAccessURL.absoluteString.hasSuffix("?Privacy_AllFiles"))
            #expect(names.fullDiskAccessSteps.contains("press +"))
        }
        let later = PaneNames.forVersion(OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0))
        #expect(later.fullDiskAccessName == "Privacy & Security settings")
        #expect(!later.fullDiskAccessURL.absoluteString.contains("?"))
        #expect(!later.fullDiskAccessSteps.contains("press +"))
    }
}

/// A clock the tests move by hand.
final class ClockBox: @unchecked Sendable {
    // @unchecked: only the test thread touches it.
    var now: UInt64 = 1_000_000_000
}

@MainActor
@Suite struct ScanSchedulerTests {
    final class Count {
        var scans = 0
    }

    func scheduler() -> (ScanScheduler, ManualScheduler, Count) {
        let manual = ManualScheduler()
        let count = Count()
        return (ScanScheduler(scheduler: manual) { count.scans += 1 }, manual, count)
    }

    @Test func firstScanFiveSecondsAfterSettle() {
        let (s, manual, count) = scheduler()
        s.startUpSettled(status: IndexStatus(state: .empty))
        manual.advance(by: .milliseconds(4900))
        #expect(count.scans == 0)
        manual.advance(by: .milliseconds(200))
        #expect(count.scans == 1)
    }

    @Test func staleScansTwoSecondsAfterTheLastTrigger() {
        let (s, manual, count) = scheduler()
        s.startUpSettled(status: IndexStatus(state: .ready))
        s.settingsChanged()
        manual.advance(by: .seconds(1))
        s.settingsChanged()
        manual.advance(by: .milliseconds(1900))
        #expect(count.scans == 0, "the second trigger restarted the wait")
        manual.advance(by: .milliseconds(200))
        #expect(count.scans == 1)
        s.statusChanged(IndexStatus(state: .ready, isStale: true))
        manual.advance(by: .seconds(2))
        #expect(count.scans == 2)
    }

    // Start-up can settle before the index has loaded; an index that then loads EMPTY (never
    // scanned, nothing discarded) still gets its first scan.
    @Test func firstScanAfterALoadThatEndsAfterSettle() {
        let (s, manual, count) = scheduler()
        s.startUpSettled(status: IndexStatus(state: .loading))
        s.statusChanged(IndexStatus(state: .empty))
        manual.advance(by: .milliseconds(4900))
        #expect(count.scans == 0)
        manual.advance(by: .milliseconds(200))
        #expect(count.scans == 1)
        // A load that ends READY owes nothing.
        let (ready, readyClock, readyCount) = scheduler()
        ready.startUpSettled(status: IndexStatus(state: .loading))
        ready.statusChanged(IndexStatus(state: .ready))
        readyClock.advance(by: .seconds(30))
        #expect(readyCount.scans == 0)
    }

    @Test func rebuildScansAtOnce() {
        let (s, _, count) = scheduler()
        s.rebuild()
        #expect(count.scans == 1)
    }

    @Test func firstScanWaitsForTheFilesRow() {
        let (s, manual, count) = scheduler()
        s.waitsForWelcome = true
        s.startUpSettled(status: IndexStatus(state: .empty))
        manual.advance(by: .seconds(30))
        #expect(count.scans == 0)
        s.waitsForWelcome = false
        manual.advance(by: .seconds(5))
        #expect(count.scans == 1)
    }

    @Test func noScanWhileOneRuns() {
        let (s, manual, count) = scheduler()
        s.startUpSettled(status: IndexStatus(state: .ready))
        s.statusChanged(IndexStatus(state: .scanning, isStale: true))
        manual.advance(by: .seconds(5))
        #expect(count.scans == 0)
    }
}

@MainActor
@Suite struct FilesHubTests {
    @MainActor
    struct Fixture {
        let core = FakeCore()
        let source = FakeFileEventSource()
        let scheduler = ManualScheduler()
        let log = RecordingLogSink()
        let hub: FilesHub
        let dataScratch: Scratch
        let rootScratch: Scratch?
        var data: URL { dataScratch.url }
        let workspace = NotificationCenter()
        let defaults = NotificationCenter()

        init(
            root: String? = nil, targets: AccessProbeTargets? = nil, isPowerLow: Bool = false,
            volumes: FakeVolumes = FakeVolumes(), readMounts: @escaping FileServices.ReadMounts = mountsAtOnce
        ) {
            let ownedRoot = root == nil ? makeTempScratch("hub") : nil
            rootScratch = ownedRoot
            let resolvedRoot = root ?? trimmedPath(ownedRoot!.path)
            core.state.withLock { $0.settings["files.roots"] = TomlList.encode([resolvedRoot]) }
            let services = FileServices(
                source: source, stat: FakeDiskStat(), targets: targets, volumes: volumes, home: home,
                realpath: { $0 }, readMounts: readMounts)
            dataScratch = Scratch("files-hub")
            hub = FilesHub(
                core: core, services: services, dataFolder: dataScratch.url,
                context: FilesHubContext(
                    scheduler: scheduler, log: log, probe: TimingProbe(file: nil), workspaceCenter: workspace,
                    isPowerLow: isPowerLow, isTimingMode: true))
        }

        func power(lowPower: Bool = false, hot: Bool = false) -> PowerState {
            PowerState(
                workspaceCenter: workspace, defaultCenter: defaults, readLowPower: { lowPower }, readHot: { hot })
        }
    }

    @Test func blockedListSetBeforeFirstScan() {
        let f = Fixture()
        f.hub.start(power: f.power())
        let order = f.core.files.withLock { $0.order }
        #expect(order.first == "blocked", "the list goes in before anything else")
        #expect(order.contains("priority"))
        #expect(!order.contains("scan"))
        #expect(f.core.files.withLock { $0.blocked.last } == protectedFolders(home: home))
    }

    @Test func streamStartsBeforeTheFirstScan() {
        let f = Fixture()
        f.hub.start(power: f.power())
        f.hub.indexProgress(IndexStatus(state: .empty))
        #expect(f.source.state.withLock { $0.requests.count } == 1, "the stream runs before any scan")
        f.hub.scans.startUpSettled(status: IndexStatus(state: .empty))
        f.scheduler.advance(by: .seconds(5))
        #expect(f.core.files.withLock { $0.scans } == 1)
        f.hub.close()
    }

    @Test func resumeTableRows() {
        let f = Fixture()
        f.hub.start(power: f.power())
        f.hub.indexProgress(IndexStatus(state: .ready, cursor: 0))
        // No stored history ids: from now on, with one full rescan.
        #expect(f.source.state.withLock { $0.requests.last?.sinceWhen } == streamSinceNow)
        f.hub.feed?.queue.sync {}
        #expect(f.core.files.withLock { $0.batches.last?.changes.first?.kind } == .rescanAll)
        f.hub.close()
    }

    @Test func lowPowerOrSeriousThermalSetsLow() {
        for (low, hot, want) in [(false, false, IndexPriority.normal), (true, false, .low), (false, true, .low)] {
            let f = Fixture()
            f.hub.start(power: f.power(lowPower: low, hot: hot))
            #expect(f.core.files.withLock { $0.priorities.last } == want)
            f.hub.close()
        }
        let forced = Fixture(isPowerLow: true)
        forced.hub.start(power: forced.power())
        #expect(forced.core.files.withLock { $0.priorities.last } == .low)
        forced.hub.close()
    }

    @Test func rootsOutsideTheTemporaryFolderAreRefusedInTestMode() {
        let f = Fixture(root: "/Users/flash-test")
        f.hub.start(power: f.power())
        f.hub.indexProgress(IndexStatus(state: .empty))
        #expect(f.hub.isRefused)
        #expect(f.source.state.withLock { $0.requests }.isEmpty)
        f.hub.scans.startUpSettled(status: IndexStatus(state: .empty))
        f.scheduler.advance(by: .seconds(10))
        #expect(f.core.files.withLock { $0.scans } == 0)
    }

    @Test func blockedRootIsNeverResolvedStattedOrWatched() {
        let inside = home + "/Documents/flash-tree"
        let core = FakeCore()
        core.state.withLock { $0.settings["files.roots"] = TomlList.encode([inside]) }
        let resolved = Mutex<[String]>([])
        let source = FakeFileEventSource()
        let services = FileServices(
            source: source, stat: FakeDiskStat(forbidden: [home + "/Documents"]), targets: nil,
            volumes: FakeVolumes(), home: home,
            realpath: { path in
                resolved.withLock { $0.append(path) }
                return path
            }, readMounts: mountsAtOnce)
        let dataScratch = Scratch("hub-blocked")
        let hub = FilesHub(
            core: core, services: services, dataFolder: dataScratch.url,
            context: FilesHubContext(
                scheduler: ManualScheduler(), log: RecordingLogSink(), probe: TimingProbe(file: nil),
                workspaceCenter: NotificationCenter(), isPowerLow: false, isTimingMode: false))
        hub.start(power: PowerState(workspaceCenter: NotificationCenter(), defaultCenter: NotificationCenter()))
        hub.indexProgress(IndexStatus(state: .empty))
        #expect(hub.isBlocked(inside))
        #expect(!resolved.withLock { $0 }.contains { $0.hasPrefix(home + "/Documents") })
        #expect(source.state.withLock { $0.requests }.isEmpty, "nothing is watched")
        hub.close()
    }

    @Test func grantClearsBlockedAndRestartsStream() {
        let targets = FakeTargets([.eperm])
        let f = Fixture(targets: targets)
        f.hub.start(power: f.power())
        f.hub.indexProgress(IndexStatus(state: .ready, cursor: 0))
        #expect(!f.hub.accessState.isGranted)
        #expect(f.hub.blocked == protectedFolders(home: home))
        let requestsBefore = f.source.state.withLock { $0.requests.count }
        targets.set([.open])
        f.hub.refreshAccess(fresh: true)
        #expect(f.hub.accessState.isGranted)
        #expect(f.hub.blocked.isEmpty)
        #expect(f.core.files.withLock { $0.blocked.last } == [])
        #expect(f.source.state.withLock { $0.requests.count } == requestsBefore + 1)
        f.hub.close()
    }

    // A volume already mounted inside a root is blocked before the stream, a scan or a
    // rescan can reach it; the protected folders go in at once, before the read answers.
    @Test func mountsInsideARootAreReadBeforeAnythingWalks() {
        let rootScratch = makeTempScratch("hub-mounts")
        let root = trimmedPath(rootScratch.path)
        let share = root + "/share"
        let mounts = PendingMounts()
        let f = Fixture(
            root: root,
            volumes: FakeVolumes(mountList: [(path: share, facts: VolumeFacts(isLocal: false, isInternal: false))]),
            readMounts: mounts.read)
        f.hub.start(power: f.power())
        #expect(f.core.files.withLock { $0.blocked.last } == protectedFolders(home: home))
        f.hub.indexProgress(IndexStatus(state: .ready, cursor: 0))
        f.hub.rebuild()
        #expect(f.source.state.withLock { $0.requests }.isEmpty, "no stream before the mount points are known")
        #expect(f.core.files.withLock { $0.scans } == 0)
        #expect(f.core.files.withLock { $0.batches }.isEmpty, "no rescan either")
        mounts.answer()
        #expect(f.core.files.withLock { $0.blocked.last }?.contains(share) == true)
        #expect(f.source.state.withLock { $0.requests.count } == 1)
        #expect(f.core.files.withLock { $0.scans } == 1, "the scan that waited runs")
        let order = f.core.files.withLock { $0.order }
        let lastList = order.lastIndex(of: "blocked") ?? .max
        #expect(lastList < (order.firstIndex(of: "scan") ?? -1))
        #expect(lastList < (order.firstIndex(of: "batch") ?? .max))
        f.hub.feed?.queue.sync {}
        f.hub.close()
    }

    // A list the core refuses leaves it with an older one (at launch none): nothing walks or
    // sends changes until a list is taken, and the app's own checks still hold.
    @Test func aRefusedBlockedListFailsClosed() {
        let f = Fixture()
        f.core.files.withLock { $0.refusesBlocked = true }
        f.hub.start(power: f.power())
        f.hub.indexProgress(IndexStatus(state: .ready, cursor: 0))
        f.hub.rebuild()
        #expect(f.hub.isBlockedRefused)
        #expect(f.source.state.withLock { $0.requests }.isEmpty)
        #expect(f.core.files.withLock { $0.scans } == 0)
        #expect(f.core.files.withLock { $0.batches }.isEmpty)
        #expect(f.hub.lines.first == .failed)
        #expect(f.hub.isBlocked(home + "/Documents/a.txt"), "a protected row is still never touched")
        #expect(f.log.lines.filter { $0.contains("blocked folders were refused") }.count == 1, "logged once")
        f.core.files.withLock { $0.refusesBlocked = false }
        f.hub.refreshAccess()
        #expect(!f.hub.isBlockedRefused)
        #expect(f.core.files.withLock { $0.blocked.last } == protectedFolders(home: home))
        #expect(f.source.state.withLock { $0.requests.count } == 1, "the stream starts once the list is in")
        #expect(f.core.files.withLock { $0.scans } == 1)
        #expect(f.hub.lines.first != .failed)
        f.hub.feed?.queue.sync {}
        f.hub.close()
    }

    // A refusal that comes later (a roots edit the core will not take) stops the running stream,
    // and no restart path brings it back until a list is taken.
    @Test func aLaterRefusalStopsTheStreamAndKeepsItStopped() {
        let rootScratch = makeTempScratch("hub-later")
        let root = trimmedPath(rootScratch.path)
        let shareScratch = makeTempScratch("hub-later-share")
        let share = trimmedPath(shareScratch.path)
        let f = Fixture(root: root, volumes: FakeVolumes(facts: [share: VolumeFacts(isLocal: false, isInternal: nil)]))
        f.hub.start(power: f.power())
        f.hub.indexProgress(IndexStatus(state: .ready, cursor: 0))
        #expect(f.hub.feed?.isRunning == true)
        let started = f.source.state.withLock { $0.requests.count }
        f.core.files.withLock { $0.refusesBlocked = true }
        f.core.state.withLock { $0.settings["files.roots"] = TomlList.encode([root, share]) }
        f.hub.settingsChanged()
        f.scheduler.advance(by: .seconds(2))
        #expect(f.hub.isBlockedRefused)
        #expect(f.hub.feed?.isRunning == false)
        f.scheduler.advance(by: .seconds(120))
        #expect(f.source.state.withLock { $0.requests.count } == started, "nothing started the stream again")
        #expect(f.core.files.withLock { $0.scans } == 0, "the settings change's scan waits too")
        f.core.files.withLock { $0.refusesBlocked = false }
        f.hub.refreshAccess()
        #expect(f.hub.feed?.isRunning == true)
        #expect(f.core.files.withLock { $0.blocked.last }?.contains(share) == true)
        f.hub.feed?.queue.sync {}
        f.hub.close()
    }

    // Mount reads run concurrently, and the launch read may block on I/O: one that answers after
    // a later read never replaces that read's list.
    @Test func aSlowMountReadNeverReplacesANewerOne() {
        let rootScratch = makeTempScratch("hub-mount-order")
        let root = trimmedPath(rootScratch.path)
        let share = root + "/share"
        let mounts = PendingMounts()
        let f = Fixture(root: root, readMounts: mounts.read)
        f.hub.start(power: f.power())
        f.hub.volumesChanged(URL(filePath: share))
        mounts.answer(1, with: [(path: share, facts: VolumeFacts(isLocal: false, isInternal: false))])
        #expect(f.hub.blocked.contains(share))
        mounts.answer(0, with: [])
        #expect(f.hub.blocked.contains(share), "the older, slower read was dropped")
        #expect(f.core.files.withLock { $0.blocked.last }?.contains(share) == true)
        f.hub.feed?.queue.sync {}
        f.hub.close()
    }

    // A start that failed has its retry pending when the core refuses a list; the refusal cancels
    // the retry, and the list being taken starts the stream instead.
    @Test func aRefusalDuringAStartRetryStillStartsTheStream() {
        let rootScratch = makeTempScratch("hub-retry-refused")
        let root = trimmedPath(rootScratch.path)
        let shareScratch = makeTempScratch("hub-retry-refused-share")
        let share = trimmedPath(shareScratch.path)
        let f = Fixture(root: root, volumes: FakeVolumes(facts: [share: VolumeFacts(isLocal: false, isInternal: nil)]))
        f.source.state.withLock { $0.failStarts = 1 }
        f.hub.start(power: f.power())
        f.hub.indexProgress(IndexStatus(state: .ready, cursor: 0))
        #expect(f.hub.feed?.isRunning == false)
        f.core.files.withLock { $0.refusesBlocked = true }
        f.core.state.withLock { $0.settings["files.roots"] = TomlList.encode([root, share]) }
        f.hub.settingsChanged()
        f.scheduler.advance(by: .seconds(2))
        #expect(f.hub.isBlockedRefused)
        f.scheduler.advance(by: .seconds(120))
        #expect(f.hub.feed?.isRunning == false, "nothing starts while the list is refused")
        f.core.files.withLock { $0.refusesBlocked = false }
        f.hub.refreshAccess()
        #expect(f.hub.feed?.isRunning == true)
        f.hub.feed?.queue.sync {}
        f.hub.close()
    }

    @Test func nonLocalRootsAreReported() {
        let rootScratch = makeTempScratch("hub-share")
        let root = trimmedPath(rootScratch.path)
        let f = Fixture(root: root, volumes: FakeVolumes(facts: [root: VolumeFacts(isLocal: false, isInternal: nil)]))
        f.hub.start(power: f.power())
        #expect(f.hub.nonLocal == [root])
        #expect(f.hub.blocked.contains(root))
        f.hub.close()
    }

    // The root spellings the core folds (`..`, `.`, `//`) reach it folded, so a root typed
    // through a protected folder is blocked and a non-local one is a list the core takes.
    @Test func rootsAreFoldedOnTheTextBeforeTheBlockedList() {
        #expect(
            RootSpelling.expand(["~/x/../Documents", "//tmp/./a//b/"], home: home) == [home + "/Documents", "/tmp/a/b"])
        #expect(RootSpelling.expand(["/../.."], home: home) == ["/"])
        let blocked = BlockedList.classify(
            access: .denied, home: home, roots: RootSpelling.expand(["~/x/../Documents"], home: home),
            volumes: FakeVolumes(), mounts: []
        ).blocked
        #expect(blocked == protectedFolders(home: home), "the root is a protected folder, not a list entry of its own")
    }

    // A root that is a link is walked and watched where it leads, so its event history is the
    // target volume's: `/dev` is its own file system, unlike the scratch folder holding the link.
    @Test func historyIdsFollowARootLink() throws {
        let baseScratch = makeTempScratch("hub-link")
        let base = trimmedPath(baseScratch.path)
        try FileManager.default.createDirectory(atPath: base, withIntermediateDirectories: true)
        let link = base + "/to-dev"
        try? FileManager.default.removeItem(atPath: link)
        try FileManager.default.createSymbolicLink(atPath: link, withDestinationPath: "/dev")
        var target = stat()
        try #require(stat("/dev", &target) == 0)
        var own = stat()
        try #require(lstat(link, &own) == 0)
        try #require(own.st_dev != target.st_dev, "the scratch folder and /dev share a device")
        let f = Fixture(root: link)
        f.source.state.withLock {
            $0.uuids[target.st_dev] = "UUID-DEV"
            $0.uuids[own.st_dev] = "UUID-LINK"
        }
        f.hub.start(power: f.power())
        f.hub.indexProgress(IndexStatus(state: .empty))
        let resume = StreamResume.load(from: StreamResume.file(in: f.data))
        #expect(resume?.devices == [String(target.st_dev): "UUID-DEV"])
        f.hub.feed?.queue.sync {}
        f.hub.close()
    }

    @Test func truncatedAndFailedLines() {
        let f = Fixture()
        f.hub.start(power: f.power())
        f.hub.indexProgress(IndexStatus(state: .ready, isTruncated: true))
        #expect(f.hub.lines == [.full, .access])
        f.hub.indexProgress(IndexStatus(state: .scanning, scanned: 12))
        f.hub.errorDuringScan()
        #expect(f.hub.lines.first == .failed)
        #expect(FilesLine.indexing.text(scanned: 1234) == "Finding your files…")
        f.hub.close()
    }

    @Test func powerNoticeHopsToMain() async {
        let workspace = NotificationCenter()
        let defaults = NotificationCenter()
        let hot = HotBox()
        let power = PowerState(
            workspaceCenter: workspace, defaultCenter: defaults, readLowPower: { false }, readHot: { hot.value })
        var changes = 0
        power.onChange = { _ in
            MainActor.assertIsolated()
            changes += 1
        }
        hot.value = true
        await withCheckedContinuation { done in
            DispatchQueue.global().async {
                defaults.post(name: ProcessInfo.thermalStateDidChangeNotification, object: nil)
                done.resume()
            }
        }
        #expect(await eventually { changes == 1 })
        #expect(power.isHot)
        power.stop()
    }
}

@MainActor
@Suite struct FilesDelegateTests {
    // Every second while the Files page is shown, never on a timer otherwise.
    @Test func filesPageReprobesOnlyWhileShown() throws {
        let harness = DelegateHarness(scratch: Scratch("files-page-poll"))
        let kit = harness.fakeWatchers()
        _ = harness.withFiles("page-poll", targets: FakeTargets([.eperm]))
        let delegate = harness.start()
        let files = try #require(delegate.files)
        // Other timers run too (the welcome window's own poll), so only the page's is followed.
        let others = Set(kit.timers.live.map(ObjectIdentifier.init))
        let pagePolls = { kit.timers.live.filter { !others.contains(ObjectIdentifier($0)) } }
        delegate.openSettings(.general)
        #expect(pagePolls().isEmpty, "another page runs no poll")
        try #require(delegate.settingsModel).page = .files
        let poll = try #require(pagePolls().first)
        #expect(pagePolls().count == 1)
        #expect(poll.interval == .seconds(1))
        let probes = files.access.probes
        poll.tick?()
        #expect(files.access.probes == probes + 1, "each tick probes afresh")
        try #require(delegate.settingsModel).page = .general
        #expect(poll.isCancelled)
        delegate.openSettings(.files)
        #expect(pagePolls().count == 1)
        delegate.settingsWindow?.close()
        #expect(pagePolls().isEmpty, "a closed window runs no poll")
        delegate.shutdown()
    }

    // A root on a network volume is labelled as one on the page, not as needing access.
    @Test func filesPageLabelsNetworkRoots() throws {
        let harness = DelegateHarness(scratch: Scratch("files-page-network"))
        _ = harness.fakeWatchers()
        let rootScratch = makeTempScratch("page-network")
        let root = trimmedPath(rootScratch.path)
        _ = harness.withFiles(
            "page-network", root: root, targets: FakeTargets([.open]),
            volumes: FakeVolumes(facts: [root: VolumeFacts(isLocal: false, isInternal: nil)]))
        let delegate = harness.start()
        delegate.openSettings(.files)
        let page = try #require(delegate.settingsModel).files
        #expect(page.roots.map(\.note) == [FilesSettingsModel.networkNote])
        delegate.shutdown()
    }

    // A user who finished the welcome window before it had a files row sees it once more for
    // that row while access is off; once the row is answered, or with access on, it stays away.
    @Test func welcomeShowsOnceMoreForTheNewRow() throws {
        let harness = DelegateHarness(scratch: Scratch("welcome-files-row"))
        _ = harness.fakeWatchers()
        _ = harness.withFiles("welcome-row", targets: FakeTargets([.eperm]))
        #expect(harness.store.string(forKey: WelcomeModel.storeKey) != nil, "the window was done before")
        #expect(harness.store.string(forKey: WelcomeModel.filesShownKey) == nil)
        let first = harness.start()
        #expect(harness.ordered.filter { $0 == "flash.welcome" }.count == 1)
        try #require(first.welcomeModel).skipFiles()
        #expect(harness.store.string(forKey: WelcomeModel.filesShownKey) != nil)
        first.shutdown()
        harness.start().shutdown()
        #expect(harness.ordered.filter { $0 == "flash.welcome" }.count == 1, "the row was answered")
        let granted = DelegateHarness(scratch: Scratch("welcome-files-granted"))
        _ = granted.fakeWatchers()
        _ = granted.withFiles("welcome-granted", targets: FakeTargets([.open]))
        granted.start().shutdown()
        #expect(!granted.ordered.contains("flash.welcome"), "nothing to ask with access on")
    }

    @Test func progressUpdatesTheMenuLine() {
        let harness = DelegateHarness(scratch: Scratch("files-menu-line"))
        _ = harness.fakeWatchers()
        _ = harness.withFiles("menu-line")
        let delegate = harness.start()
        let titles = { delegate.model.menuItems.map(\.title) }
        delegate.handle(.indexProgress(IndexStatus(state: .scanning, scanned: 1200)))
        #expect(titles().contains(FilesLine.indexing.text(scanned: 1200)))
        delegate.handle(.indexProgress(IndexStatus(state: .scanning, scanned: 3400)))
        #expect(
            titles().filter { $0 == FilesLine.indexing.text(scanned: 3400) }.count == 1,
            "one line, updated in place")
        delegate.handle(.indexProgress(IndexStatus(state: .ready, entries: 3400)))
        #expect(!titles().contains { $0.hasPrefix("Finding your files") })
        delegate.shutdown()
    }
}

/// Records which notices were registered for, in order, next to the test's own reads.
final class RecordingCenter: NotificationCenter, @unchecked Sendable {
    // @unchecked: the log is guarded by its own mutex.
    let order: OrderLog

    init(order: OrderLog) {
        self.order = order
        super.init()
    }

    override func addObserver(
        forName name: NSNotification.Name?, object obj: Any?, queue: OperationQueue?,
        using block: @escaping @Sendable (Notification) -> Void
    ) -> any NSObjectProtocol {
        order.append("observe \(name?.rawValue ?? "-")")
        return super.addObserver(forName: name, object: obj, queue: queue, using: block)
    }
}

@MainActor
@Suite struct PowerStateOrderTests {
    // NSProcessInfo.h: the thermal notice reaches a process only after it read the state once.
    @Test func thermalStateReadBeforeRegistering() {
        let order = OrderLog()
        let defaults = RecordingCenter(order: order)
        let power = PowerState(
            workspaceCenter: NotificationCenter(), defaultCenter: defaults, readLowPower: { false },
            readHot: {
                order.append("read thermal")
                return true
            })
        let lines = order.lines
        let read = lines.firstIndex(of: "read thermal")
        let observed = lines.firstIndex(of: "observe \(ProcessInfo.thermalStateDidChangeNotification.rawValue)")
        #expect(read != nil && observed != nil, "\(lines)")
        #expect((read ?? .max) < (observed ?? -1), "\(lines)")
        #expect(power.isHot, "the state read at start is kept")
        power.stop()
    }
}

final class HotBox: @unchecked Sendable {
    // @unchecked: written by the test before the notice is posted, read after.
    var value = false
}
