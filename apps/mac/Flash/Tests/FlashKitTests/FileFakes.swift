import AppKit
import FlashCore
import Foundation
import Synchronization
import Testing
import UniformTypeIdentifiers

@testable import FlashKit

/// A disk of known entries; every stat is recorded, so a test can prove which paths were touched.
final class FakeDiskStat: DiskStat, @unchecked Sendable {
    // @unchecked: both fields are guarded by their own mutex.
    let entries = Mutex<[String: DiskEntry]>([:])
    let asked = Mutex<[String]>([])
    /// A stat below one of these fails the test: the path is one the app must never touch.
    let forbidden: [String]

    init(_ entries: [String: DiskEntry] = [:], forbidden: [String] = []) {
        self.entries.withLock { $0 = entries }
        self.forbidden = forbidden
    }

    func lstat(_ path: String) -> DiskEntry? {
        asked.withLock { $0.append(path) }
        for folder in forbidden where path == folder || path.hasPrefix(folder + "/") {
            Issue.record("statted a forbidden path")
        }
        return entries.withLock { $0[path] }
    }

    func set(_ path: String, _ entry: DiskEntry?) {
        entries.withLock { $0[path] = entry }
    }
}

let file = DiskEntry()
let folder = DiskEntry(isDirectory: true)

/// A stream source that never opens a stream; it records requests and lets a test deliver events.
final class FakeFileEventSource: FileEventSource, @unchecked Sendable {
    // @unchecked: every field is guarded by the mutex.
    struct State {
        var requests: [StreamRequest] = []
        var handlers: [@Sendable ([RawFileEvent]) -> Void] = []
        var streams: [FakeStream] = []
        var failStarts = 0
        var exclusionsRefused = false
        var currentID: UInt64 = 500
        var uuids: [dev_t: String] = [:]
    }

    let state = Mutex(State())
    /// Where a stream's stop is recorded next to other events (a core being freed), when set.
    let order: OrderLog?

    init(order: OrderLog? = nil) {
        self.order = order
    }

    func start(
        _ request: StreamRequest, queue: DispatchQueue, onEvents: @escaping @Sendable ([RawFileEvent]) -> Void
    ) -> (stream: FileEventStream, exclusionsSet: Bool)? {
        state.withLock { s -> (stream: FileEventStream, exclusionsSet: Bool)? in
            s.requests.append(request)
            if s.failStarts > 0 {
                s.failStarts -= 1
                return nil
            }
            let stream = FakeStream(queue: queue, since: request.sinceWhen, order: order)
            s.streams.append(stream)
            s.handlers.append { events in onEvents(events) }
            return (stream, !s.exclusionsRefused)
        }
    }

    /// Delivers `events` on the stream's queue, off the calling thread as the system delivers them,
    /// and waits for the callback to finish.
    func deliver(_ events: [RawFileEvent], queue: DispatchQueue) {
        let handler = state.withLock { $0.handlers.last }
        let done = DispatchSemaphore(value: 0)
        queue.async {
            handler?(events)
            done.signal()
        }
        done.wait()
    }

    func currentEventId() -> UInt64 { state.withLock { $0.currentID } }

    func historyID(device: dev_t) -> String? { state.withLock { $0.uuids[device] } }
}

final class FakeStream: FileEventStream, @unchecked Sendable {
    // @unchecked: every field is guarded by the mutex.
    let queue: DispatchQueue
    let log = Mutex<[String]>([])
    let latest: Mutex<UInt64>
    let order: OrderLog?

    init(queue: DispatchQueue, since: UInt64, order: OrderLog? = nil) {
        self.queue = queue
        latest = Mutex(since)
        self.order = order
    }

    /// Runs inside the flush: what the system does while the stream delivers what it held.
    let duringFlush = Mutex<(@Sendable () -> Void)?>(nil)

    func flushSync() {
        log.withLock { $0.append("flush") }
        duringFlush.withLock { $0 }?()
    }

    var latestEventId: UInt64 {
        log.withLock { $0.append("latest") }
        return latest.withLock { $0 }
    }

    func stop() {
        log.withLock { $0.append("stop") }
        // The real stream drains its queue after the stop; the fake records that it got there.
        queue.sync {}
        log.withLock { $0.append("drained") }
        order?.append("stream stopped and drained")
    }
}

/// The logic tests read the fake mount list on main and answer at once.
let mountsAtOnce: FileServices.ReadMounts = { volumes, done in done(volumes.mounts()) }

/// A mount read that answers only when the test says so, as the utility queue answers later.
@MainActor
final class PendingMounts {
    private var waiting: [(VolumeReads, @MainActor @Sendable (FileServices.Mounts) -> Void)] = []

    var read: FileServices.ReadMounts {
        { [self] volumes, done in self.waiting.append((volumes, done)) }
    }

    func answer() {
        let calls = waiting
        waiting = []
        for (volumes, done) in calls { done(volumes.mounts()) }
    }

    /// Answers read `index` (in the order they were asked) with `mounts`; the others keep waiting.
    func answer(_ index: Int, with mounts: FileServices.Mounts) {
        waiting[index].1(mounts)
    }
}

/// Volume facts by path prefix, and link texts by path.
struct FakeVolumes: VolumeReads {
    var facts: [String: VolumeFacts] = [:]
    var mountList: [(path: String, facts: VolumeFacts)] = []
    var links: [String: String] = [:]

    func facts(of path: String) -> VolumeFacts? {
        facts.first { isAtOrBelow(path, $0.key) }?.value ?? VolumeFacts(isLocal: true, isInternal: true)
    }

    func mounts() -> [(path: String, facts: VolumeFacts)] { mountList }

    func readlink(_ path: String) -> String? { links[path] }
}

/// Probe targets with fixed outcomes; every check is recorded.
final class FakeTargets: AccessProbeTargets, @unchecked Sendable {
    // @unchecked: `checked` is guarded by its mutex.
    private let outcomes: Mutex<[TargetOutcome]>
    let checked = Mutex<[Int]>([])

    init(_ outcomes: [TargetOutcome]) {
        self.outcomes = Mutex(outcomes)
    }

    var count: Int { outcomes.withLock { $0.count } }

    func set(_ values: [TargetOutcome]) {
        outcomes.withLock { $0 = values }
    }

    func check(_ index: Int) -> TargetOutcome {
        checked.withLock { $0.append(index) }
        return outcomes.withLock { $0[index] }
    }
}

/// The preview panel without a window: it records what the controller asked for.
@MainActor
final class FakePreviewPanel: PreviewPanel {
    var isVisible = false
    var isKeyWindow = false
    var window: NSWindow? { nil }
    private(set) var calls: [String] = []

    func show() {
        calls.append("show")
        isVisible = true
    }

    /// Closes that leave the panel on screen, as the real one stays during its animation and
    /// takes the key when the launcher leaves.
    var closesThatStay = 0

    func close() {
        calls.append("close")
        if closesThatStay > 0 {
            closesThatStay -= 1
            return
        }
        isVisible = false
    }

    func reloadData() { calls.append("reload") }
    func updateController() { calls.append("update") }
}

/// Type icons that count their calls; there is no way here to ask for a file's own icon.
@MainActor
final class CountingTypeIcons: TypeIconSource {
    private(set) var types: [String] = []

    func icon(for type: UTType) -> NSImage {
        types.append(type.identifier)
        return NSImage(size: NSSize(width: 1, height: 1))
    }
}

/// Type icons as the workspace gives them: one image with representations up to 1024 px.
@MainActor
final class LargeTypeIcons: TypeIconSource {
    func icon(for type: UTType) -> NSImage {
        let image = NSImage(size: NSSize(width: 32, height: 32))
        for pixels in [32, 64, 256, 1024] {
            if let rep = NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8, samplesPerPixel: 4,
                hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
            {
                rep.size = NSSize(width: 32, height: 32)
                image.addRepresentation(rep)
            }
        }
        return image
    }
}

/// A `Scratch`-backed root under the temporary folder, so a timing-mode hub accepts it and its
/// folder is removed automatically on deinit.
func makeTempScratch(_ name: String) -> Scratch {
    Scratch(name, prefix: "flash-files-", root: FileManager.default.temporaryDirectory)
}

extension DelegateHarness {
    /// Turns file search on with fake OS seams over one scratch root that exists on disk, so the
    /// device read of the resume table works; the probe answers as `targets` say.
    func withFiles(
        _ name: String, root customRoot: String? = nil, targets: FakeTargets = FakeTargets([.open]),
        source: FakeFileEventSource = FakeFileEventSource(),
        volumes: FakeVolumes = FakeVolumes()
    ) -> (source: FakeFileEventSource, root: String) {
        let root: String
        if let customRoot {
            root = trimmedPath(customRoot)
        } else {
            let rootScratch = makeTempScratch(name)
            retainedScratches.append(rootScratch)
            root = trimmedPath(rootScratch.path)
        }
        core.state.withLock { $0.settings["files.roots"] = TomlList.encode([root]) }
        services.fileServices = FileServices(
            source: source, stat: FakeDiskStat(), targets: targets, volumes: volumes, home: "/Users/flash-test",
            realpath: { $0 }, readMounts: mountsAtOnce)
        return (source, root)
    }
}
