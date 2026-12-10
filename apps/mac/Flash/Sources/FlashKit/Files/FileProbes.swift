import CoreServices
import Foundation

/// Which spelling an event path uses, for the probe's counts; never the path itself.
enum PathClass: String, CaseIterable {
    case configured
    case privateVar = "private_var"
    case dataVolume = "system_volumes_data"
    case other, slash
}

func pathClass(_ path: String, configured: [String]) -> PathClass {
    if path == "/" { return .slash }
    if configured.contains(where: { isAtOrBelow(path, $0) }) { return .configured }
    if path.hasPrefix("/private/var/") { return .privateVar }
    if path.hasPrefix("/System/Volumes/Data/") { return .dataVolume }
    return .other
}

/// Timing-mode probes of how FSEvents behaves on this Mac, each writing counts and flag numbers
/// only. Nothing is statted or read; the files it creates live in the scratch folder it is given.
@MainActor
enum FileProbes {
    /// Short latency for the scratch probe so each step's events land in its own callback.
    private static let scratchLatency: Duration = .milliseconds(300)
    /// Pause between scratch file operations so FSEvents coalescing does not merge steps.
    private static let stepPause: Duration = .milliseconds(700)
    /// Pause after `flushSync` before stopping the scratch stream.
    private static let flushPause: Duration = .milliseconds(500)
    /// Latency for the read-only live and history probes.
    private static let watchLatency: Duration = .seconds(1)
    /// Duration of the live read-only watch window.
    private static let liveWatchDuration: Duration = .seconds(10)
    /// History lookback window (one hour) for the history replay probe.
    private static let historyLookback: Duration = .seconds(3600)
    /// Polling attempts and interval while waiting for the history-done event.
    private static let historyPollAttempts = 60
    private static let historyPollInterval: Duration = .milliseconds(500)

    /// Duration of the cloud watch window while the owner optionally triggers a download.
    private static let cloudWatchDuration: Duration = .seconds(60)
    /// Fixed non-existent child name looked up inside a dataless folder during the cloud probe.
    private static let absentProbeChild = "flash-probe-absent"

    /// Creates, renames, modifies and removes one file and one folder under `scratch`, spelled as
    /// given, and records how the events arrive; then watches the home folder and /Applications
    /// read-only, live and from an hour of history, counting only which spelling the paths use.
    static func fsevents(scratch: URL, home: String, probe: TimingProbe, done: @escaping @MainActor () -> Void) {
        let root = trimmedPath(scratch.path(percentEncoded: false))
        let source = SystemFileEventSource()
        let queue = DispatchQueue(label: "flash.files.probe", qos: .utility)
        let collected = ProbeEvents()
        let request = StreamRequest(paths: [root], sinceWhen: streamSinceNow, latency: scratchLatency, exclusions: [])
        guard let (stream, _) = source.start(request, queue: queue, onEvents: { collected.add($0) }) else {
            probe.write("probe fsevents stream=failed")
            done()
            return
        }
        let device: dev_t = withMaterializationOff {
            var rootStat = stat()
            return lstat(root, &rootStat) == 0 ? rootStat.st_dev : 0
        }
        probe.write("probe fsevents uuid=\(source.historyID(device: device) == nil ? "null" : "present")")
        Task { @MainActor in
            let files = FileManager.default
            let file = URL(filePath: root).appending(path: "probe-file.txt")
            let moved = URL(filePath: root).appending(path: "probe-moved.txt")
            let folder = URL(filePath: root).appending(path: "probe-folder")
            let folderMoved = URL(filePath: root).appending(path: "probe-folder-moved")
            let steps: [() throws -> Void] = [
                { try Data().write(to: file) },
                { try files.moveItem(at: file, to: moved) },
                { try Data("x".utf8).write(to: moved) },
                { try files.removeItem(at: moved) },
                { try files.createDirectory(at: folder, withIntermediateDirectories: false) },
                { try files.moveItem(at: folder, to: folderMoved) },
                { try files.removeItem(at: folderMoved) },
            ]
            for step in steps {
                try? step()
                try? await Task.sleep(for: stepPause)
            }
            stream.flushSync()
            try? await Task.sleep(for: flushPause)
            stream.stop()
            for line in collected.lines(configured: [root]) { probe.write(line) }
            watchReadOnly(home: home, source: source, probe: probe, done: done)
        }
    }

    // The home folder and /Applications for about 10 s, then an hour of their history.
    private static func watchReadOnly(
        home: String, source: SystemFileEventSource, probe: TimingProbe, done: @escaping @MainActor () -> Void
    ) {
        let configured = [trimmedPath(home), "/Applications"]
        let queue = DispatchQueue(label: "flash.files.probe.watch", qos: .utility)
        let live = ProbeCounts(configured: configured)
        let request = StreamRequest(paths: configured, sinceWhen: streamSinceNow, latency: watchLatency, exclusions: [])
        let started = source.start(request, queue: queue) { live.add($0) }
        Task { @MainActor in
            try? await Task.sleep(for: liveWatchDuration)
            started?.stream.flushSync()
            started?.stream.stop()
            probe.write("probe fsevents live \(live.line)")
            let device: dev_t = withMaterializationOff {
                var homeStat = stat()
                return lstat(home, &homeStat) == 0 ? homeStat.st_dev : 0
            }
            let since = FSEventsGetLastEventIdForDeviceBeforeTime(
                device, Date().timeIntervalSince1970 - historyLookback.timeInterval)
            let history = ProbeCounts(configured: configured)
            let replay = StreamRequest(paths: configured, sinceWhen: since, latency: watchLatency, exclusions: [])
            let replayed = source.start(replay, queue: queue) { history.add($0) }
            for _ in 0..<historyPollAttempts where !history.historyDone {
                try? await Task.sleep(for: historyPollInterval)
            }
            replayed?.stream.stop()
            probe.write("probe fsevents history done=\(history.historyDone ? 1 : 0) \(history.line)")
            probe.flush()
            done()
        }
    }

    /// Probes an evicted cloud file (and optional folder) strictly under the off materialization
    /// policy, then watches the file's parent folder for 60 s using `ProbeEvents`. Writes only
    /// flags, errnos and spelling classes, never paths, names or event ids.
    static func cloud(
        file: URL, folder: URL?, probe: TimingProbe, done: @escaping @MainActor () -> Void
    ) {
        let filePath = trimmedPath(file.path(percentEncoded: false))
        let fileLine = withMaterializationOff { probeCloudFile(filePath) }
        probe.write(fileLine)
        if let folder {
            let folderPath = trimmedPath(folder.path(percentEncoded: false))
            let folderLine = withMaterializationOff { probeCloudFolder(folderPath) }
            probe.write(folderLine)
        }
        let parent = trimmedPath(file.deletingLastPathComponent().path(percentEncoded: false))
        let source = SystemFileEventSource()
        let queue = DispatchQueue(label: "flash.files.probe.cloud", qos: .utility)
        let collected = ProbeEvents()
        let request = StreamRequest(
            paths: [parent], sinceWhen: streamSinceNow, latency: watchLatency, exclusions: [])
        guard let (stream, _) = source.start(request, queue: queue, onEvents: { collected.add($0) }) else {
            probe.write("cloud probe watch=failed")
            probe.flush()
            done()
            return
        }
        Task { @MainActor in
            try? await Task.sleep(for: cloudWatchDuration)
            stream.flushSync()
            try? await Task.sleep(for: flushPause)
            stream.stop()
            for line in collected.lines(configured: [parent]) { probe.write(line) }
            probe.flush()
            done()
        }
    }

    private static func isDatalessFlag(_ path: String) -> Int {
        var entry = stat()
        guard lstat(path, &entry) == 0 else { return 0 }
        return entry.st_flags & UInt32(SF_DATALESS) != 0 ? 1 : 0
    }

    private static func probeCloudFile(_ path: String) -> String {
        let before = isDatalessFlag(path)
        let readStatus: String
        let fd = open(path, O_RDONLY)
        if fd < 0 {
            readStatus = "errno \(errno)"
        } else {
            defer { close(fd) }
            var byte: UInt8 = 0
            let n = read(fd, &byte, 1)
            readStatus = n >= 0 ? "ok" : "errno \(errno)"
        }
        let after = isDatalessFlag(path)
        return "cloud probe file dataless=\(before) read=\(readStatus) after=\(after)"
    }

    private static func probeCloudFolder(_ path: String) -> String {
        let before = isDatalessFlag(path)
        let listStatus: String
        if let dir = opendir(path) {
            defer { closedir(dir) }
            errno = 0
            while readdir(dir) != nil {
                errno = 0
            }
            listStatus = errno == 0 ? "ok" : "errno \(errno)"
        } else {
            listStatus = "errno \(errno)"
        }
        var absentStat = stat()
        let absentPath = path + "/" + absentProbeChild
        let lookupStatus = lstat(absentPath, &absentStat) == 0 ? "ok" : "errno \(errno)"
        let after = isDatalessFlag(path)
        return "cloud probe folder dataless=\(before) list=\(listStatus) lookup=\(lookupStatus) after=\(after)"
    }
}

/// The probe's events, kept on its queue until the probe reads them.
final class ProbeEvents: @unchecked Sendable {
    // @unchecked: every access holds the lock.
    private let lock = NSLock()
    private var callbacks: [[RawFileEvent]] = []

    func add(_ events: [RawFileEvent]) {
        lock.withLock { callbacks.append(events) }
    }

    /// One line per event (flag bits, whether a file id came, the path's spelling class), then one
    /// line per rename pair: whether both halves came in one callback with adjacent ids.
    func lines(configured: [String]) -> [String] {
        let all = lock.withLock { callbacks }
        var out: [String] = []
        var pairsInOne = 0
        var renames = 0
        for (number, events) in all.enumerated() {
            for (index, event) in events.enumerated() {
                let spelling = event.path.map { pathClass($0, configured: configured).rawValue } ?? "invalid"
                out.append(
                    "probe fsevents event cb=\(number) flags=\(event.flags) file_id=\(event.fileID == nil ? 0 : 1) spelling=\(spelling)"
                )
                guard event.flags & EventFlag.renamed != 0 else { continue }
                renames += 1
                if index + 1 < events.count, events[index + 1].flags & EventFlag.renamed != 0,
                    events[index + 1].id > event.id,
                    event.fileID != nil, events[index + 1].fileID == event.fileID
                {
                    pairsInOne += 1
                }
            }
        }
        out.append("probe fsevents renames=\(renames) paired_in_one_callback=\(pairsInOne) callbacks=\(all.count)")
        return out
    }
}

/// Spelling-class counts of a watch, kept on its queue.
final class ProbeCounts: @unchecked Sendable {
    // @unchecked: every access holds the lock.
    private let lock = NSLock()
    private let configured: [String]
    private var counts: [PathClass: Int] = [:]
    private var done = false

    init(configured: [String]) {
        self.configured = configured
    }

    var historyDone: Bool { lock.withLock { done } }

    func add(_ events: [RawFileEvent]) {
        lock.withLock {
            for event in events {
                if event.flags & EventFlag.historyDone != 0 {
                    done = true
                    continue
                }
                guard let path = event.path else { continue }
                counts[pathClass(path, configured: configured), default: 0] += 1
            }
        }
    }

    var line: String {
        lock.withLock {
            PathClass.allCases.map { "\($0.rawValue)=\(counts[$0, default: 0])" }.joined(separator: " ")
        }
    }
}
