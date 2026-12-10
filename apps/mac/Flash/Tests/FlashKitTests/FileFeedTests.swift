import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

private let root = "/var/folders/x/T/flash-feed"

private struct FeedOptions {
    var scheduler: ManualScheduler = ManualScheduler()
    var blocked: [String] = []
    var skip: [String] = []
    var stat: FakeDiskStat = FakeDiskStat()
    var access: DiskAccess? = nil
    var log: RecordingLogSink = RecordingLogSink()
}

@MainActor
private func feed(_ core: FakeCore, _ source: FakeFileEventSource, options: FeedOptions = FeedOptions()) -> FileFeed {
    FileFeed(
        core: core,
        rules: FeedRules(spelling: RootSpelling(roots: [root]) { $0 }, blocked: options.blocked, skip: options.skip),
        source: source, scheduler: options.scheduler,
        services: FeedServices(
            stat: options.stat, volumeAllowed: { _ in true }, access: options.access, log: options.log, lines: nil))
}

@MainActor
@Suite struct FileFeedTests {
    @Test func streamFlagsAndLatency() {
        let source = FakeFileEventSource()
        let f = feed(FakeCore(), source)
        #expect(f.start(sinceWhen: streamSinceNow, children: { _ in [] }))
        let request = source.state.withLock { $0.requests.last }
        #expect(request?.latency == .seconds(2))
        #expect(request?.paths == [root])
        #expect(request?.sinceWhen == streamSinceNow)
        f.close()
    }

    @Test func exclusionsAreOrderedAndCappedAtEight() {
        let rules = FeedRules(
            spelling: RootSpelling(roots: [root]) { $0 }, blocked: [root + "/Desktop"], skip: ["Library", ".Trash"])
        let children = ["Library", ".Trash", ".a", ".b", ".c", ".d", ".e", ".f", ".g", "Plain"]
        let list = FileFeed.exclusions(rules, roots: [root], children: { _ in children })
        #expect(list.count == 8)
        #expect(Array(list.prefix(3)) == [root + "/Desktop", root + "/Library", root + "/.Trash"])
        #expect(!list.contains(root + "/Plain"))
    }

    @Test func nestedExclusionsAreDroppedBeforeTheCap() {
        let rules = FeedRules(
            spelling: RootSpelling(roots: [root]) { $0 }, blocked: [root + "/Library/CloudStorage"], skip: ["Library"])
        let list = FileFeed.exclusions(rules, roots: [root], children: { _ in ["Library"] })
        #expect(list == [root + "/Library"])
    }

    @Test func exclusionFailureStillStarts() {
        let source = FakeFileEventSource()
        source.state.withLock { $0.exclusionsRefused = true }
        let log = RecordingLogSink()
        let f = feed(FakeCore(), source, options: FeedOptions(skip: ["Library"], log: log))
        #expect(f.start(sinceWhen: streamSinceNow, children: { _ in ["Library"] }))
        #expect(f.isRunning)
        #expect(log.lines.contains { $0.contains("exclusion") })
        f.close()
    }

    @Test func restartKeepsTheLatestId() {
        let source = FakeFileEventSource()
        let f = feed(FakeCore(), source)
        f.start(sinceWhen: 40, children: { _ in [] })
        let first = source.state.withLock { $0.streams[0] }
        first.latest.withLock { $0 = 77 }
        f.restart()
        #expect(source.state.withLock { $0.requests.last?.sinceWhen } == 77)
        #expect(first.log.withLock { $0 } == ["flush", "latest", "stop", "drained"], "flush before the read")
        // A stream that delivered nothing still answers SinceNow: the system's id is taken before
        // the old stream stops.
        let second = source.state.withLock { $0.streams[1] }
        second.latest.withLock { $0 = streamSinceNow }
        source.state.withLock { $0.currentID = 900 }
        f.restart()
        #expect(source.state.withLock { $0.requests.last?.sinceWhen } == 900)
        // An event the system numbers after the flush started reaches neither the old stream nor
        // a new one that starts after its id: the current id is read before the flush.
        let third = source.state.withLock { $0.streams[2] }
        third.latest.withLock { $0 = streamSinceNow }
        source.state.withLock { $0.currentID = 1000 }
        third.duringFlush.withLock { $0 = { source.state.withLock { $0.currentID = 1010 } } }
        f.restart()
        #expect(source.state.withLock { $0.requests.last?.sinceWhen } == 1000)
        f.close()
    }

    @Test func stopIsFollowedByAQueueDrain() {
        let source = FakeFileEventSource()
        let f = feed(FakeCore(), source)
        f.start(sinceWhen: streamSinceNow, children: { _ in [] })
        let stream = source.state.withLock { $0.streams[0] }
        f.close()
        #expect(stream.log.withLock { $0 }.suffix(2) == ["stop", "drained"])
    }

    @Test func startFailureRetriesFiveTimes() {
        let source = FakeFileEventSource()
        source.state.withLock { $0.failStarts = 100 }
        let scheduler = ManualScheduler()
        let f = feed(FakeCore(), source, options: FeedOptions(scheduler: scheduler))
        var retries = 0
        f.onRetry = {
            retries += 1
            f.start(sinceWhen: streamSinceNow, children: { _ in [] })
        }
        #expect(!f.start(sinceWhen: streamSinceNow, children: { _ in [] }))
        for _ in 0..<10 { scheduler.advance(by: .seconds(60)) }
        #expect(retries == 5)
        #expect(f.hasFailed)
        f.close()
    }

    @Test func coreCallsRunOffMain() {
        let core = FakeCore()
        let source = FakeFileEventSource()
        let stat = FakeDiskStat([root + "/a.txt": file])
        let f = feed(core, source, options: FeedOptions(stat: stat))
        f.start(sinceWhen: streamSinceNow, children: { _ in [] })
        source.deliver([RawFileEvent(path: root + "/a.txt", flags: EventFlag.created, id: 5)], queue: f.queue)
        let batches = core.files.withLock { $0.batches }
        #expect(batches.count == 1)
        #expect(batches.first?.onMain == false)
        #expect(batches.first?.cursor == 5)
        f.close()
    }

    @Test func largeCallbackSplitsAtTheLimits() {
        let core = FakeCore()
        let source = FakeFileEventSource()
        let stat = FakeDiskStat()
        let f = feed(core, source, options: FeedOptions(stat: stat))
        f.start(sinceWhen: streamSinceNow, children: { _ in [] })
        let events = (0..<(maxBatchRecords + 10)).map {
            RawFileEvent(path: root + "/f\($0)", flags: EventFlag.removed, id: UInt64($0 + 1))
        }
        source.deliver(events, queue: f.queue)
        let batches = core.files.withLock { $0.batches }
        #expect(batches.map(\.changes.count) == [maxBatchRecords, 10])
        #expect(batches.map(\.cursor) == [0, UInt64(maxBatchRecords + 10)], "only the last part moves the cursor")
        f.close()
    }

    @Test func cursorIsTheLargestIdAndOnlyOnTheLastPart() {
        let core = FakeCore()
        let source = FakeFileEventSource()
        let f = feed(core, source)
        f.start(sinceWhen: streamSinceNow, children: { _ in [] })
        // The largest id comes first, so a cursor taken from the last event would replay too much
        // and one put on the first part would mark the second as applied before it is.
        let count = maxBatchRecords + 10
        let events = (0..<count).map {
            RawFileEvent(path: root + "/f\($0)", flags: EventFlag.removed, id: UInt64(count - $0 + 100))
        }
        source.deliver(events, queue: f.queue)
        let batches = core.files.withLock { $0.batches }
        #expect(batches.map(\.changes.count) == [maxBatchRecords, 10])
        #expect(batches.map(\.cursor) == [0, UInt64(count + 100)])
        f.close()
    }

    @Test func closeDropsTheCoreReference() {
        let core = FakeCore()
        let source = FakeFileEventSource()
        let f = feed(core, source, options: FeedOptions(stat: FakeDiskStat([root + "/a": file])))
        f.start(sinceWhen: streamSinceNow, children: { _ in [] })
        let queue = f.queue
        f.close()
        source.deliver([RawFileEvent(path: root + "/a", flags: EventFlag.created, id: 3)], queue: queue)
        #expect(core.files.withLock { $0.batches }.isEmpty)
    }

    @Test func revocationReprobesBeforeAnyStat() {
        let core = FakeCore()
        let source = FakeFileEventSource()
        let protected = root + "/Desktop"
        let stat = FakeDiskStat(forbidden: [protected])
        let targets = FakeTargets([.eperm])
        let access = DiskAccess(targets: targets)
        let f = feed(core, source, options: FeedOptions(stat: stat, access: access))
        f.update(rules: f.rules, protected: [protected])
        f.start(sinceWhen: streamSinceNow, children: { _ in [] })
        source.deliver([RawFileEvent(path: protected + "/a.txt", flags: EventFlag.created, id: 3)], queue: f.queue)
        #expect(targets.checked.withLock { $0 } == [0], "probed once, before the stat")
        #expect(core.files.withLock { $0.batches }.allSatisfy { $0.changes.isEmpty })
        f.close()
    }

    @Test func noTimerWhileIdle() {
        let scheduler = ManualScheduler()
        let f = feed(FakeCore(), FakeFileEventSource(), options: FeedOptions(scheduler: scheduler))
        f.start(sinceWhen: streamSinceNow, children: { _ in [] })
        #expect(scheduler.pending == 0, "a running stream schedules nothing")
        f.close()
    }
}

@Suite struct StreamResumeTests {
    @Test func resumeFileLivesInTheDataFolder() throws {
        let scratch = Scratch("resume-file")
        let one = scratch.url.appending(path: "one")
        let two = scratch.url.appending(path: "two")
        StreamResume(devices: ["1": "A"], scanStartEventId: 9).save(to: StreamResume.file(in: one))
        #expect(StreamResume.load(from: StreamResume.file(in: one))?.scanStartEventId == 9)
        #expect(StreamResume.load(from: StreamResume.file(in: two)) == nil, "each data folder keeps its own")
        #expect(StreamResume.file(in: one).deletingLastPathComponent().lastPathComponent == "app")
    }

    @MainActor
    @Test func uuidMismatchStartsSinceNowAndRescans() throws {
        let stored = StreamResume(devices: ["1": "A"])
        #expect(stored.matches(["1": "A"]))
        #expect(!stored.matches(["1": "B"]))
        #expect(!stored.matches(["1": nil]), "a device without history never matches")
        #expect(!stored.matches([:]))
        // A ready index with a cursor resumes from it only on the same history; another history
        // on the root's device starts from now and rescans everything once.
        for (uuid, resumes) in [("UUID-A", true), ("UUID-B", false)] {
            let hub = try ResumeHub("uuid-\(resumes)", stored: "UUID-A", now: uuid)
            hub.hub.indexProgress(IndexStatus(state: .ready, cursor: 900))
            hub.hub.feed?.queue.sync {}
            let since = hub.source.state.withLock { $0.requests.last?.sinceWhen }
            let rescans = hub.core.files.withLock { $0.batches }.filter { $0.changes.first?.kind == .rescanAll }
            #expect(since == (resumes ? 900 : streamSinceNow), "\(uuid)")
            #expect(rescans.count == (resumes ? 0 : 1), "\(uuid)")
            hub.hub.close()
        }
    }
}

@MainActor
@Suite struct FilesPrivacyTests {
    @Test func noPathOrNameIsLogged() {
        let log = RecordingLogSink()
        let core = FakeCore()
        let source = FakeFileEventSource()
        source.state.withLock { $0.exclusionsRefused = true }
        let secret = root + "/flash-secret-name"
        let f = feed(core, source, options: FeedOptions(stat: FakeDiskStat([secret + ".txt": file]), log: log))
        f.start(sinceWhen: streamSinceNow, children: { _ in ["flash-secret-dir"] })
        source.deliver(
            [
                RawFileEvent(path: secret + ".txt", flags: EventFlag.created, id: 3),
                RawFileEvent(path: "/elsewhere/flash-secret-name", flags: EventFlag.removed, id: 4),
            ], queue: f.queue)
        f.restart()
        f.close()
        let executor = ExecutorFixture()
        executor.performer.opensURLs = false
        executor.executor.diskStat = FakeDiskStat()
        executor.executor.perform(.openFile(secret + ".txt"), row: nil, origin: .panel)
        for line in log.lines + executor.log.lines {
            #expect(!line.contains("flash-secret"), "\(line)")
            #expect(!line.contains(root), "\(line)")
        }
    }
}

/// A hub over a scratch root that exists on disk, whose resume file names `stored` as the root
/// device's history while the source now answers `now`.
@MainActor
struct ResumeHub {
    let core = FakeCore()
    let source = FakeFileEventSource()
    let scheduler = ManualScheduler()
    let hub: FilesHub
    let rootScratch: Scratch
    let dataScratch: Scratch

    init(_ name: String, stored: String, now: String) throws {
        rootScratch = makeTempScratch(name)
        let root = trimmedPath(rootScratch.path)
        var info = stat()
        try #require(lstat(root, &info) == 0)
        let device = info.st_dev
        source.state.withLock { $0.uuids[device] = now }
        dataScratch = Scratch("resume-hub-\(name)")
        StreamResume(devices: [String(device): stored]).save(to: StreamResume.file(in: dataScratch.url))
        core.state.withLock { $0.settings["files.roots"] = TomlList.encode([root]) }
        let services = FileServices(
            source: source, stat: FakeDiskStat(), targets: nil, volumes: FakeVolumes(), home: "/Users/flash-test",
            realpath: { $0 }, readMounts: mountsAtOnce)
        hub = FilesHub(
            core: core, services: services, dataFolder: dataScratch.url,
            context: FilesHubContext(
                scheduler: scheduler, log: RecordingLogSink(), probe: TimingProbe(file: nil),
                workspaceCenter: NotificationCenter(), isPowerLow: false, isTimingMode: true))
        hub.start(
            power: PowerState(
                workspaceCenter: NotificationCenter(), defaultCenter: NotificationCenter(), readLowPower: { false },
                readHot: { false }))
    }
}

@MainActor
@Suite struct FilesRetryAndSettingsTests {
    // A failed start is tried again after 60 s and resumes as a launch would: from the core's
    // cursor while the history is the same, else from now with one full rescan.
    @Test func retryResumesFromTheCoreCursorOrRescans() throws {
        for (uuid, resumes) in [("UUID-A", true), ("UUID-B", false)] {
            let f = try ResumeHub("retry-\(resumes)", stored: "UUID-A", now: "UUID-A")
            f.source.state.withLock { $0.failStarts = 1 }
            f.hub.indexProgress(IndexStatus(state: .empty))
            #expect(f.hub.feed?.isRunning == false)
            #expect(f.hub.lines.first == .stream)
            f.core.files.withLock { $0.status = IndexStatus(state: .ready, cursor: 4242) }
            f.source.state.withLock { $0.uuids = $0.uuids.mapValues { _ in uuid } }
            f.scheduler.advance(by: .seconds(59))
            #expect(f.source.state.withLock { $0.requests.count } == 1, "no retry before 60 s")
            f.scheduler.advance(by: .seconds(1))
            f.hub.feed?.queue.sync {}
            let requests = f.source.state.withLock { $0.requests }
            let rescans = f.core.files.withLock { $0.batches }.filter { $0.changes.first?.kind == .rescanAll }
            #expect(requests.count == 2, "\(uuid)")
            #expect(requests.last?.sinceWhen == (resumes ? 4242 : streamSinceNow), "\(uuid)")
            #expect(rescans.count == (resumes ? 0 : 1), "\(uuid)")
            #expect(f.hub.feed?.isRunning == true)
            f.hub.close()
        }
    }

    // Edits come in bursts (a hand edit saved twice, a page writing two keys): the stream restarts
    // once, two seconds after the last change, from where the old one ended.
    @Test func settingsChangeRestartsOnceAfterTwoSeconds() throws {
        let f = try ResumeHub("settings-restart", stored: "UUID-A", now: "UUID-A")
        f.hub.indexProgress(IndexStatus(state: .empty))
        #expect(f.source.state.withLock { $0.requests.count } == 1)
        f.hub.settingsChanged()
        f.scheduler.advance(by: .seconds(1))
        f.hub.settingsChanged()
        f.scheduler.advance(by: .milliseconds(1900))
        #expect(f.source.state.withLock { $0.requests.count } == 1, "the second change restarted the wait")
        f.scheduler.advance(by: .milliseconds(200))
        let requests = f.source.state.withLock { $0.requests }
        #expect(requests.count == 2, "one restart for both changes")
        let first = try #require(f.source.state.withLock { $0.streams.first })
        #expect(first.log.withLock { $0 }.contains("stop"), "the old stream went first")
        #expect(requests.last?.sinceWhen != streamSinceNow, "the restart resumes, it does not start from now")
        f.scheduler.advance(by: .seconds(10))
        #expect(f.source.state.withLock { $0.requests.count } == 2)
        f.hub.close()
    }
}

@MainActor
@Suite struct FilesQuitTests {
    @Test func quitStopsTheStreamBeforeTheCoreIsFreed() async {
        let harness = DelegateHarness(scratch: Scratch("quit-files"))
        _ = harness.fakeWatchers()
        let order = OrderLog()
        let (source, root) = harness.withFiles("quit", source: FakeFileEventSource(order: order))
        // Held weakly: the delegate's release is what frees it, and the stream must stop first.
        let tracked = WeakCore()
        harness.services.makeCore = { (_, _) throws(FlashError) -> CoreClient in
            let core = FakeCore(freed: { order.append("core freed") })
            core.state.withLock { $0.settings["files.roots"] = TomlList.encode([root]) }
            tracked.core = core
            return core
        }
        let delegate = AppDelegate(services: harness.services)
        #expect(await startAndSettle(delegate))
        delegate.handle(.indexProgress(IndexStatus(state: .empty)))
        #expect(source.state.withLock { $0.requests.count } == 1, "the stream runs")
        delegate.shutdown()
        #expect(tracked.core == nil)
        #expect(order.lines == ["stream stopped and drained", "core freed"], "\(order.lines)")
    }
}
