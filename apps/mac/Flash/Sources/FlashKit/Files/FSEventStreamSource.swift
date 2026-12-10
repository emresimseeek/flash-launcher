import CoreServices
import Foundation

/// The stream id that means "from now on" (`kFSEventStreamEventIdSinceNow`).
public let streamSinceNow = FSEventStreamEventId(kFSEventStreamEventIdSinceNow)

/// One running event stream.
public protocol FileEventStream: AnyObject {
    /// Delivers every event that already happened before it returns; called from main only.
    func flushSync()
    /// The id of the last event delivered, or the `sinceWhen` it was created with when none was.
    var latestEventId: UInt64 { get }
    /// Stops, invalidates and releases the stream, then waits for a callback already running on its
    /// queue: the callback holds its target unretained, so nothing may go before that.
    func stop()
}

/// What a new stream needs.
public struct StreamRequest: Sendable, Equatable {
    public var paths: [String]
    public var sinceWhen: UInt64
    public var latency: Duration
    public var exclusions: [String]
}

/// The CoreServices calls behind the file feed, so the logic tests never open a real stream.
public protocol FileEventSource: Sendable {
    /// A started stream delivering on `queue`, or nil when it could not be created or started (the
    /// header then says to fall back to scanning). `exclusionsSet` tells whether the exclusion
    /// paths were taken.
    func start(
        _ request: StreamRequest, queue: DispatchQueue, onEvents: @escaping @Sendable ([RawFileEvent]) -> Void
    ) -> (stream: FileEventStream, exclusionsSet: Bool)?
    /// `FSEventsGetCurrentEventId()`: the newest id the system handed out.
    func currentEventId() -> UInt64
    /// `FSEventsCopyUUIDForDevice`: the id of a device's event history; nil when it has none.
    func historyID(device: dev_t) -> String?
}

/// The streams themselves.
public struct SystemFileEventSource: FileEventSource {
    public init() {}

    public func start(
        _ request: StreamRequest, queue: DispatchQueue, onEvents: @escaping @Sendable ([RawFileEvent]) -> Void
    ) -> (stream: FileEventStream, exclusionsSet: Bool)? {
        let box = CallbackBox(onEvents)
        var context = FSEventStreamContext(
            version: 0, info: Unmanaged.passUnretained(box).toOpaque(), retain: nil, release: nil,
            copyDescription: nil)
        // File-level events, so a change inside the home folder names its file rather than the home
        // folder, whose rescan would walk all of it on one thread. Extended data carries the file id
        // that pairs a rename's two events. FullHistory replays every event of the first chunk that
        // holds the resume id, so a resume skips none; applying a batch twice is harmless.
        let flags = FSEventStreamCreateFlags(
            kFSEventStreamCreateFlagUseCFTypes | kFSEventStreamCreateFlagFileEvents
                | kFSEventStreamCreateFlagUseExtendedData | kFSEventStreamCreateFlagWatchRoot
                | kFSEventStreamCreateFlagFullHistory)
        guard
            let stream = FSEventStreamCreate(
                kCFAllocatorDefault, fileCallback, &context, request.paths as CFArray, request.sinceWhen,
                request.latency.timeInterval, flags)
        else { return nil }
        let excluded =
            request.exclusions.isEmpty || FSEventStreamSetExclusionPaths(stream, request.exclusions as CFArray)
        FSEventStreamSetDispatchQueue(stream, queue)
        guard FSEventStreamStart(stream) else {
            tearDownFSEventStream(stream, isStarted: false)
            queue.sync {}
            return nil
        }
        return (SystemStream(stream: stream, queue: queue, box: box), excluded)
    }

    public func currentEventId() -> UInt64 {
        FSEventsGetCurrentEventId()
    }

    public func historyID(device: dev_t) -> String? {
        guard let uuid = FSEventsCopyUUIDForDevice(device) else { return nil }
        return CFUUIDCreateString(kCFAllocatorDefault, uuid) as String?
    }
}

/// Holds the callback for the C function; owned by the stream wrapper until after the drain.
final class CallbackBox: Sendable {
    let onEvents: @Sendable ([RawFileEvent]) -> Void

    init(_ onEvents: @escaping @Sendable ([RawFileEvent]) -> Void) {
        self.onEvents = onEvents
    }
}

final class SystemStream: FileEventStream {
    private var stream: FSEventStreamRef?
    private let queue: DispatchQueue
    private var box: CallbackBox?

    init(stream: FSEventStreamRef, queue: DispatchQueue, box: CallbackBox) {
        self.stream = stream
        self.queue = queue
        self.box = box
    }

    func flushSync() {
        guard let stream else { return }
        FSEventStreamFlushSync(stream)
    }

    var latestEventId: UInt64 {
        stream.map { FSEventStreamGetLatestEventId($0) } ?? 0
    }

    func stop() {
        guard let stream else { return }
        tearDownFSEventStream(stream, isStarted: true)
        self.stream = nil
        // A callback that had already started still uses the box; it ends before this returns.
        queue.sync {}
        box = nil
    }

    deinit {
        if let stream {
            tearDownFSEventStream(stream, isStarted: true)
        }
    }
}

private let fileCallback: FSEventStreamCallback = { _, info, count, rawEvents, flags, ids in
    guard let info else { return }
    let box = Unmanaged<CallbackBox>.fromOpaque(info).takeUnretainedValue()
    // UseCFTypes with UseExtendedData: a CFArray of CFDictionary, released by the framework after the
    // callback returns, so every value is copied out here.
    let array = Unmanaged<CFArray>.fromOpaque(rawEvents).takeUnretainedValue()
    let entries = array as? [Any] ?? []
    var events: [RawFileEvent] = []
    events.reserveCapacity(count)
    for index in 0..<min(count, entries.count) {
        let entry = entries[index] as? [String: Any]
        // The header's extended-data keys (`kFSEventStreamEventExtendedDataPathKey`, `...FileIDKey`)
        // are CFSTR macros, which Swift does not import.
        let path = entry?["path"] as? String
        let fileID = (entry?["fileID"] as? NSNumber)?.uint64Value
        events.append(RawFileEvent(path: path, flags: flags[index], id: ids[index], fileID: fileID))
    }
    box.onEvents(events)
}
