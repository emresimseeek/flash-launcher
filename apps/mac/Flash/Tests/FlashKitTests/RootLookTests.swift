import AppKit
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

/// One turn of the main queue: a feed notice posted before this call has run once it returns.
@MainActor
private func mainTurn() async {
    await withCheckedContinuation { (done: CheckedContinuation<Void, Never>) in
        DispatchQueue.main.async { done.resume() }
    }
}

private func look(_ path: String) -> Rec { Rec(.rescanDirectory, path, dir: true) }

private struct LookHubOptions {
    var volumes: any VolumeReads = FakeVolumes()
    var readMounts: FileServices.ReadMounts = mountsAtOnce
    var isTimingMode: Bool = true
    var stored: StreamResume? = nil
    var listed: [IndexRoot]? = nil
    var data: URL? = nil
}

/// A started hub over `roots` with a fake core, stream, clock and volumes.
@MainActor
private struct LookHub {
    let core = FakeCore()
    let source = FakeFileEventSource()
    let scheduler = ManualScheduler()
    let log = RecordingLogSink()
    let hub: FilesHub
    let data: URL
    let scratch: Scratch?

    init(_ name: String, roots: [String], options: LookHubOptions = LookHubOptions()) {
        core.state.withLock { $0.settings["files.roots"] = TomlList.encode(roots) }
        core.files.withLock { $0.roots = options.listed }
        let services = FileServices(
            source: source, stat: FakeDiskStat(), targets: nil, volumes: options.volumes, home: "/Users/flash-test",
            realpath: { $0 }, readMounts: options.readMounts)
        // A second hub on the same folder is the next launch of the first.
        let owned = options.data == nil ? Scratch("root-look-\(name)") : nil
        self.scratch = owned
        let folder = options.data ?? owned!.url
        self.data = folder
        options.stored?.save(to: StreamResume.file(in: folder))
        hub = FilesHub(
            core: core, services: services, dataFolder: folder,
            context: FilesHubContext(
                scheduler: scheduler, log: log, probe: TimingProbe(file: nil), workspaceCenter: NotificationCenter(),
                isPowerLow: false, isTimingMode: options.isTimingMode))
        hub.start(
            power: PowerState(
                workspaceCenter: NotificationCenter(), defaultCenter: NotificationCenter(), readLowPower: { false },
                readHot: { false }))
    }

    /// The index has loaded: the stream starts as the resume table says.
    func load(_ status: IndexStatus = IndexStatus(state: .ready, cursor: 0)) {
        hub.indexProgress(status)
        hub.feed?.queue.sync {}
    }

    /// Every batch the core got, as plain records.
    func batches() -> [[Rec]] {
        hub.feed?.queue.sync {}
        return core.files.withLock { $0.batches }.map { $0.changes.map(Rec.init) }
    }

    /// The batches after the first `count`.
    func batches(after count: Int) -> [[Rec]] { Array(batches().dropFirst(count)) }

    /// A hub whose stored history matches the device of `roots[0]`, so a launch resumes from the
    /// cursor instead of rescanning everything.
    /// With `data`, the hub reuses that folder and the resume file its earlier hub left there.
    static func resuming(
        _ name: String, roots: [String], listed: [IndexRoot]? = nil, data: URL? = nil
    ) throws -> LookHub {
        var info = Darwin.stat()
        try #require(stat(roots[0], &info) == 0)
        let fresh = data == nil ? StreamResume(devices: [String(info.st_dev): "UUID-A"]) : nil
        let f = LookHub(name, roots: roots, options: LookHubOptions(stored: fresh, listed: listed, data: data))
        f.source.state.withLock { $0.uuids[info.st_dev] = "UUID-A" }
        return f
    }

    /// A RootChanged for `path`, delivered as the stream would, and the notice it raises handled.
    func rootChanged(_ path: String) async throws {
        let queue = try #require(hub.feed?.queue)
        source.deliver([RawFileEvent(path: path, flags: EventFlag.rootChanged, id: 0)], queue: queue)
        await mainTurn()
    }
}

/// Volume facts a test changes while the hub runs, as a volume remounted with other facts.
private final class ChangingVolumes: VolumeReads, @unchecked Sendable {
    // @unchecked: the facts are guarded by their mutex.
    private let known = Mutex<[String: VolumeFacts]>([:])

    func set(_ path: String, _ value: VolumeFacts) {
        known.withLock { $0[path] = value }
    }

    func facts(of path: String) -> VolumeFacts? {
        known.withLock { all in all.first { isAtOrBelow(path, $0.key) }?.value }
            ?? VolumeFacts(isLocal: true, isInternal: true)
    }

    func mounts() -> [(path: String, facts: VolumeFacts)] { [] }

    func readlink(_ path: String) -> String? { nil }
}

private func made(_ name: String, _ parts: [String]) throws -> (scratch: Scratch, base: String, roots: [String]) {
    let scratch = makeTempScratch(name)
    let base = scratch.url.path
    let roots = parts.map { base + "/" + $0 }
    for root in roots {
        try FileManager.default.createDirectory(atPath: root, withIntermediateDirectories: true)
    }
    return (scratch, base, roots)
}

@MainActor
@Suite struct RootLookTests {
    @Test func volumeUnderARootOwesALookOfThatRoot() throws {
        let (tree, volume, roots) = try made("look-volume", ["Docs", "Music"])
        _ = tree
        let f = LookHub("volume", roots: roots)
        f.load()
        let before = f.batches().count
        // A mount and then an unmount of the volume the roots live on.
        for _ in 0..<2 {
            let sent = f.batches().count
            f.hub.volumesChanged(URL(filePath: volume))
            f.scheduler.advance(by: .milliseconds(2_900))
            #expect(f.batches().count == sent, "nothing before the window ends")
            f.scheduler.advance(by: .milliseconds(100))
            #expect(f.batches(after: sent) == [[look(roots[0]), look(roots[1])]])
        }
        #expect(!f.batches(after: before).joined().contains(Rec(.rescanAll)), "never a full rescan")
        f.hub.close()
    }

    @Test func volumeInsideARootStillSendsRescanAll() throws {
        let (tree, _, roots) = try made("look-inside", ["Docs"])
        _ = tree
        let f = LookHub("inside", roots: roots)
        f.load()
        let before = f.batches().count
        f.hub.volumesChanged(URL(filePath: roots[0] + "/Mounted"))
        f.scheduler.advance(by: .seconds(5))
        #expect(f.batches(after: before) == [[Rec(.rescanAll)]])
        f.hub.close()
    }

    @Test func aRootLookWaitsForTheBlockedList() async throws {
        let (tree, volume, roots) = try made("look-waits", ["Docs", "Stick"])
        _ = tree
        for route in ["workspace", "root changed"] {
            let volumes = ChangingVolumes()
            let mounts = PendingMounts()
            let f = LookHub(
                "waits-\(route)", roots: roots, options: LookHubOptions(volumes: volumes, readMounts: mounts.read))
            mounts.answer()
            f.load()
            #expect(!f.hub.isBlocked(roots[1]))
            let before = f.batches().count
            if route == "workspace" {
                f.hub.volumesChanged(URL(filePath: volume))
                mounts.answer()
            } else {
                try await f.rootChanged(roots[0])
                try await f.rootChanged(roots[1])
            }
            f.scheduler.advance(by: .seconds(3))
            #expect(f.batches(after: before).isEmpty, "\(route): the mount read has not answered yet")
            // Only the read the window asked for blocks the stick (an external volume without Full
            // Disk Access) and a network volume mounted inside the other root.
            volumes.set(roots[1], VolumeFacts(isLocal: true, isInternal: false))
            let net = roots[0] + "/Net"
            mounts.answer(0, with: [(path: net, facts: VolumeFacts(isLocal: false, isInternal: false))])
            #expect(f.batches(after: before) == [[look(roots[0])]], "\(route): the blocked root is left out")
            let order = f.core.files.withLock { $0.order }
            let lastBlocked = try #require(order.lastIndex(of: "blocked"))
            let lastBatch = try #require(order.lastIndex(of: "batch"))
            #expect(lastBlocked < lastBatch, "\(route): the blocked list reaches the core before the look")
            let list = f.core.files.withLock { $0.blocked.last } ?? []
            #expect(list.contains(net) && list.contains(roots[1]), "\(route)")
            f.hub.close()
        }
    }

    @Test func rootChangedAndTheMountNoticeSendOneLook() async throws {
        let (tree, volume, roots) = try made("look-both", ["Docs"])
        _ = tree
        let f = LookHub("both", roots: roots)
        f.load()
        let before = f.batches().count
        f.hub.volumesChanged(URL(filePath: volume))
        f.scheduler.advance(by: .seconds(2))
        try await f.rootChanged(roots[0])
        f.scheduler.advance(by: .seconds(2))
        #expect(f.batches(after: before).isEmpty, "the second trigger restarted the window")
        f.scheduler.advance(by: .seconds(1))
        #expect(f.batches(after: before) == [[look(roots[0])]])
        f.hub.close()
    }

    @Test func aNoticeWhileLoadingIsSentAfterTheLoad() throws {
        let (tree, volume, roots) = try made("look-loading", ["Docs"])
        _ = tree
        var info = Darwin.stat()
        try #require(stat(roots[0], &info) == 0)
        // A stale entry the launch's match ignores; a save before the launch would drop it.
        let stored = StreamResume(devices: [String(info.st_dev): "UUID-A", "999": "OLD"])
        let f = LookHub("loading", roots: roots, options: LookHubOptions(stored: stored))
        f.source.state.withLock { $0.uuids[info.st_dev] = "UUID-A" }
        f.hub.volumesChanged(URL(filePath: volume))
        f.scheduler.advance(by: .seconds(3))
        #expect(f.core.files.withLock { $0.batches }.isEmpty, "no stream yet")
        let kept = StreamResume.load(from: StreamResume.file(in: f.data))
        #expect(kept?.devices["999"] == "OLD", "the device table waits for the launch")
        f.load(IndexStatus(state: .ready, cursor: 777))
        #expect(f.batches() == [[look(roots[0])]], "sent after the load")
        #expect(f.source.state.withLock { $0.requests.last?.sinceWhen } == 777, "resumed from the cursor")
        f.hub.close()
    }

    @Test func anOwedLookSurvivesAQuitInsideTheWindow() throws {
        let (tree, volume, roots) = try made("look-quit", ["Docs"])
        _ = tree
        let first = try LookHub.resuming("quit", roots: roots)
        first.load(IndexStatus(state: .ready, cursor: 777))
        let before = first.batches().count
        first.hub.volumesChanged(URL(filePath: volume))
        first.scheduler.advance(by: .seconds(1))
        first.hub.close()
        #expect(first.batches().count == before, "the quit came inside the window")
        #expect(StreamResume.load(from: StreamResume.file(in: first.data))?.owedRoots == roots)
        let next = try LookHub.resuming("quit-next", roots: roots, data: first.data)
        next.load(IndexStatus(state: .ready, cursor: 777))
        #expect(next.batches() == [[look(roots[0])]], "the next launch sends the stored look")
        #expect(StreamResume.load(from: StreamResume.file(in: next.data))?.owedRoots == nil)
        next.hub.close()
    }

    @Test func aNewTriggerIsNotSentByTheReadOfTheWindowBefore() throws {
        let (tree, base, roots) = try made("look-stale-read", ["One/Docs", "Two/Docs"])
        _ = tree
        let mounts = PendingMounts()
        let f = LookHub("stale-read", roots: roots, options: LookHubOptions(readMounts: mounts.read))
        mounts.answer()
        f.load()
        let before = f.batches().count
        f.hub.volumesChanged(URL(filePath: base + "/One"))
        mounts.answer()
        f.scheduler.advance(by: .seconds(3))
        // The window's read is still out when the second volume comes: that opens a new window.
        f.hub.volumesChanged(URL(filePath: base + "/Two"))
        mounts.answer()
        #expect(f.batches(after: before).isEmpty, "the earlier read does not send the new root early")
        f.scheduler.advance(by: .seconds(3))
        mounts.answer()
        #expect(f.batches(after: before) == [[look(roots[0]), look(roots[1])]])
        f.hub.close()
    }

    @Test func aReplugInsideTheWindowSendsOneLook() throws {
        let (tree, volume, roots) = try made("look-replug", ["Docs"])
        _ = tree
        let f = LookHub("replug", roots: roots)
        f.load()
        let before = f.batches().count
        for _ in 0..<3 {
            f.hub.volumesChanged(URL(filePath: volume))
            f.scheduler.advance(by: .seconds(1))
        }
        f.scheduler.advance(by: .seconds(3))
        #expect(f.batches(after: before) == [[look(roots[0])]])
        f.hub.close()
    }

    @Test func aRootLookUsesTheCoreSpelling() async throws {
        let (tree, volume, roots) = try made("look-spelling", ["docs"])
        _ = tree
        let core = (roots[0] as NSString).deletingLastPathComponent + "/Docs"
        for route in ["workspace", "root changed"] {
            let f = LookHub(
                "spelling-\(route)", roots: roots,
                options: LookHubOptions(listed: [IndexRoot(path: core, state: .read)]))
            f.load()
            let before = f.batches().count
            if route == "workspace" {
                f.hub.volumesChanged(URL(filePath: volume))
            } else {
                try await f.rootChanged(roots[0])
            }
            f.scheduler.advance(by: .seconds(3))
            #expect(f.batches(after: before) == [[look(core)]], "\(route)")
            f.hub.close()
        }
    }

    @Test func aVolumeLookSavesTheDevices() throws {
        let (tree, volume, roots) = try made("look-devices", ["Docs"])
        _ = tree
        var info = Darwin.stat()
        try #require(stat(roots[0], &info) == 0)
        let f = LookHub("devices", roots: roots)
        f.source.state.withLock { $0.uuids[info.st_dev] = "UUID-OLD" }
        f.load()
        f.source.state.withLock { $0.uuids[info.st_dev] = "UUID-NEW" }
        f.hub.volumesChanged(URL(filePath: volume))
        f.scheduler.advance(by: .seconds(3))
        _ = f.batches()
        let saved = StreamResume.load(from: StreamResume.file(in: f.data))
        #expect(saved?.devices[String(info.st_dev)] == "UUID-NEW")
        f.hub.close()
    }

    @Test func launchRechecksUnreachableRootsOnce() throws {
        let (tree, _, roots) = try made("look-launch", ["Here", "Away", "Gone"])
        _ = tree
        let listed = [
            IndexRoot(path: roots[0], state: .read), IndexRoot(path: roots[1], state: .unreachable),
            IndexRoot(path: roots[2], state: .expired),
        ]
        let f = try LookHub.resuming("launch", roots: roots, listed: listed)
        f.load(IndexStatus(state: .ready, cursor: 777, isUnreachable: true))
        let looks = f.batches().filter { $0.contains(look(roots[1])) }
        #expect(looks == [[look(roots[1]), look(roots[2])]])
        f.hub.indexProgress(IndexStatus(state: .ready, isUnreachable: true))
        #expect(f.batches().filter { $0.contains(look(roots[1])) }.count == 1, "once per launch")
        f.hub.close()
    }

    @Test func launchRescansARootThatFailsToStat() throws {
        let (tree, base, roots) = try made("look-launch-stat", ["Here"])
        _ = tree
        let pulled = base + "/Pulled"
        let f = try LookHub.resuming("launch-stat", roots: roots + [pulled])
        f.load(IndexStatus(state: .ready, cursor: 777))
        #expect(!f.batches().joined().contains(Rec(.rescanAll)), "the history matches")
        #expect(f.batches().contains([look(pulled)]), "a root pulled while Flash was closed is looked at")
        f.hub.close()
    }

    @Test func resumeIgnoresDevicesOfUnreachableRoots() throws {
        let (tree, _, roots) = try made("look-resume", ["Here"])
        _ = tree
        // A root on another device, which the core lists as unreachable: a stick that came back
        // while Flash was closed carries a device the table never saw.
        let other = "/dev"
        var here = Darwin.stat()
        var there = Darwin.stat()
        try #require(stat(roots[0], &here) == 0 && stat(other, &there) == 0 && here.st_dev != there.st_dev)
        let stored = StreamResume(devices: [String(here.st_dev): "UUID-A"])
        let f = LookHub(
            "resume", roots: [roots[0], other],
            options: LookHubOptions(
                isTimingMode: false, stored: stored,
                listed: [IndexRoot(path: roots[0], state: .read), IndexRoot(path: other, state: .unreachable)]))
        f.source.state.withLock {
            $0.uuids[here.st_dev] = "UUID-A"
            $0.uuids[there.st_dev] = "UUID-NEW"
        }
        f.load(IndexStatus(state: .ready, cursor: 777, isUnreachable: true))
        #expect(f.source.state.withLock { $0.requests.last?.sinceWhen } == 777, "resumes from the cursor")
        #expect(!f.batches().joined().contains(Rec(.rescanAll)))
        #expect(f.batches().contains([look(other)]))
        f.hub.close()
    }

    @Test func settingsNotesAnUnreachableRoot() {
        let core = FakeCore()
        core.state.withLock { $0.settings["files.roots"] = TomlList.encode(["/Volumes/Stick/Docs", "/Data"]) }
        let model = FilesSettingsModel(core: core, home: "/Users/flash-test")
        model.snapshot = {
            FilesSnapshot(isAccessGranted: true, status: nil, blocked: [], unreachable: ["/Volumes/Stick/Docs"])
        }
        model.refresh()
        #expect(model.roots.map(\.note) == [FilesSettingsModel.unreachableNote, nil])
    }

    @Test func settingsNotesAnExpiredRoot() {
        let core = FakeCore()
        core.state.withLock { $0.settings["files.roots"] = TomlList.encode(["/Volumes/Stick/Docs"]) }
        let model = FilesSettingsModel(core: core, home: "/Users/flash-test")
        model.snapshot = {
            FilesSnapshot(isAccessGranted: true, status: nil, blocked: [], expired: ["/volumes/stick/docs"])
        }
        model.refresh()
        #expect(model.roots.map(\.note) == [FilesSettingsModel.expiredNote])
        // The blocked note comes first.
        model.snapshot = {
            FilesSnapshot(
                isAccessGranted: false, status: nil, blocked: ["/Volumes/Stick"], expired: ["/Volumes/Stick/Docs"])
        }
        model.refresh()
        #expect(model.roots.map(\.note) == [FilesSettingsModel.blockedNote])
    }
}

private let root = "/var/folders/x/T/flash-tree"
private let rules = FeedRules(spelling: RootSpelling(roots: [root]) { $0 }, blocked: [], skip: [], skipsHidden: true)

private func map(_ events: [RawFileEvent], _ stat: FakeDiskStat = FakeDiskStat()) -> MappedEvents {
    FileEventMapper.map(events, rules: rules, stat: stat, volumeAllowed: { _ in true })
}

@Suite struct RootEventTests {
    @Test func rootChangedOfARootSendsNoChange() {
        for path in [root, root + "/"] {
            let m = map([RawFileEvent(path: path, flags: EventFlag.rootChanged, id: 0)])
            #expect(m.changes.isEmpty)
            #expect(m.needsStreamRebuild)
            #expect(m.owedRoots == [root], "handed over in the configured spelling")
        }
    }

    @Test func rootChangedOfAnotherPathStaysRescanAll() {
        for path in ["/", root + "/inner", "/somewhere/else"] {
            let m = map([RawFileEvent(path: path, flags: EventFlag.rootChanged, id: 0)])
            #expect(m.changes.map(Rec.init) == [Rec(.rescanAll)], "\(path)")
            #expect(m.owedRoots.isEmpty)
        }
    }

    @Test func mountOrUnmountAtARootSendsNoChange() {
        let stat = FakeDiskStat([root + "/vol": folder])
        for flag in [EventFlag.mount, EventFlag.unmount] {
            let m = map([RawFileEvent(path: root, flags: flag, id: 4)], stat)
            #expect(m.changes.isEmpty)
            #expect(m.owedRoots == [root])
            #expect(m.needsBlockedRefresh && m.needsStreamRebuild)
        }
        let inside = map([RawFileEvent(path: root + "/vol", flags: EventFlag.mount, id: 4)], stat)
        #expect(inside.changes.map(Rec.init) == [Rec(.rescanDirectory, root + "/vol", dir: true)])
        #expect(inside.owedRoots.isEmpty)
    }
}
