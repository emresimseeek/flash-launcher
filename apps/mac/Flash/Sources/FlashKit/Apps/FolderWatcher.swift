import CoreServices
import Foundation

/// FSEvents on the app roots: folder-level events, a 2 s latency, delivered on a
/// private serial queue. Each batch is copied before the C callback returns and handed on.
public final class FolderWatcher: @unchecked Sendable {
    // @unchecked: `stream` is written only by start() and stop(), which the app calls on the main
    // thread before and after the queue delivers; the callback reads only `onEvents`, a let.
    private var stream: FSEventStreamRef?
    private let queue = DispatchQueue(label: "flash.fsevents", qos: .utility)
    private let paths: [String]
    let onEvents: @Sendable ([FolderEvent]) -> Void
    private let startStream: (FSEventStreamRef) -> Bool

    /// `startStream` is `FSEventStreamStart` in the app; a test injects a failing one.
    public init(
        paths: [String], startStream: @escaping (FSEventStreamRef) -> Bool = { FSEventStreamStart($0) },
        onEvents: @escaping @Sendable ([FolderEvent]) -> Void
    ) {
        self.paths = paths
        self.startStream = startStream
        self.onEvents = onEvents
    }

    /// Starts watching. False means the stream could not start; the header then says "your code
    /// should fall back to performing recursive scans", which the wake rescan does.
    public func start() -> Bool {
        guard stream == nil, !paths.isEmpty else { return stream != nil }
        var context = FSEventStreamContext(
            version: 0, info: Unmanaged.passUnretained(self).toOpaque(), retain: nil, release: nil,
            copyDescription: nil)
        // No FileEvents ("significantly more events") and no NoDefer (meant for interactive use).
        let flags = FSEventStreamCreateFlags(kFSEventStreamCreateFlagUseCFTypes | kFSEventStreamCreateFlagWatchRoot)
        guard
            let created = FSEventStreamCreate(
                kCFAllocatorDefault, folderCallback, &context, paths as CFArray,
                FSEventStreamEventId(kFSEventStreamEventIdSinceNow), fileStreamLatency.timeInterval, flags)
        else { return false }
        FSEventStreamSetDispatchQueue(created, queue)
        guard startStream(created) else {
            tearDownFSEventStream(created, isStarted: false)
            return false
        }
        stream = created
        return true
    }

    /// Stop, invalidate, release: the header's order.
    public func stop() {
        guard let stream else { return }
        tearDownFSEventStream(stream, isStarted: true)
        self.stream = nil
    }

    deinit {
        stop()
    }
}

private let folderCallback: FSEventStreamCallback = { _, info, count, rawPaths, flags, _ in
    guard let info else { return }
    let watcher = Unmanaged<FolderWatcher>.fromOpaque(info).takeUnretainedValue()
    // UseCFTypes: a CFArray of CFStrings, released by the framework after the callback returns, so
    // the paths are copied into Swift strings here.
    let array = Unmanaged<CFArray>.fromOpaque(rawPaths).takeUnretainedValue()
    guard let paths = array as? [String] else { return }
    var events: [FolderEvent] = []
    for index in 0..<min(count, paths.count) {
        let flag = flags[index]
        events.append(
            FolderEvent(
                path: paths[index],
                mustScanSubDirs: flag & FSEventStreamEventFlags(kFSEventStreamEventFlagMustScanSubDirs) != 0,
                didRootChange: flag & FSEventStreamEventFlags(kFSEventStreamEventFlagRootChanged) != 0))
    }
    watcher.onEvents(events)
}
