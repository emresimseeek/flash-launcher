import AppKit
import Darwin
import QuartzCore

/// The clock every timing number uses, in the app and in the real-app tests: CLOCK_UPTIME_RAW is
/// `mach_absolute_time()` in nanoseconds, one clock for every process (`man clock_gettime`).
public func uptimeNanoseconds() -> UInt64 {
    clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
}

/// The timing-mode log the real-app tests read (`--timing-file`). Off in a normal
/// launch: then every call returns at once and no display link exists.
@MainActor
public final class TimingProbe {
    private nonisolated let writer: ProbeWriter?
    private var pendingFrames: [FrameWaiter] = []

    public var isEnabled: Bool { writer != nil }

    public init(file: URL?) {
        guard let file else {
            writer = nil
            return
        }
        FileManager.default.createFile(atPath: file.path(percentEncoded: false), contents: nil)
        writer = (try? FileHandle(forWritingTo: file)).map { handle in
            ProbeWriter { data in
                _ = try? handle.seekToEnd()
                try? handle.write(contentsOf: data)
            }
        }
    }

    /// Tests hand in the sink the queue writes through.
    init(sink: @escaping @Sendable (Data) -> Void) {
        writer = ProbeWriter(sink: sink)
    }

    /// Writes lines from any thread, so a queue's timing lines never wait for the main thread; nil
    /// when timing mode is off.
    public nonisolated var lines: ProbeLines? { writer.map(ProbeLines.init) }

    /// Appends one line. Lines hold numbers and fixed words only, never names or typed text.
    public func write(_ line: String) {
        writer?.append(Data((line + "\n").utf8))
    }

    /// Returns once every line written before it is in the file: quit, and tests that read the
    /// file right after writing it.
    public func flush() {
        writer?.flush()
    }

    /// Calls `done` with the first display-link callback after now for `view`, then invalidates the
    /// link. Its `targetTimestamp` is when the next frame displays, which is not always the frame
    /// that holds the change: the first tick can land inside AppKit's deferred update flush, so the
    /// change may show in that frame or the one after. A reading can be one frame early, which is
    /// why the gates read medians over many keys.
    public func afterNextFrame(
        of view: NSView,
        _ done: @escaping @MainActor (_ target: UInt64, _ timestamp: UInt64, _ duration: UInt64) -> Void
    ) {
        guard isEnabled else { return }
        let waiter = FrameWaiter { [weak self] waiter, target, timestamp, duration in
            self?.pendingFrames.removeAll { $0 === waiter }
            done(target, timestamp, duration)
        }
        pendingFrames.append(waiter)
        waiter.start(on: view)
    }

    public var pendingFrameCount: Int { pendingFrames.count }

    /// Drops every waiter that has not had its frame: a view ordered out gets no display-link
    /// callback, and a waiter kept until the next show would write that show's frame under an
    /// old line.
    public func cancelPendingFrames() {
        for waiter in pendingFrames {
            waiter.cancel()
        }
        pendingFrames.removeAll()
    }
}

/// Calls back once the next frame of a view is drawn. Injected, so the logic tests, which put no
/// window on screen, draw their frames by hand.
@MainActor
public protocol FrameSignal: AnyObject {
    @discardableResult
    func afterNextFrame(of view: NSView, _ done: @escaping @MainActor () -> Void) -> any ScheduledWork
}

/// The view's display link, invalidated after its first callback. A view that is hidden or on no
/// display gets none (NSView.h), so callers bound their wait.
@MainActor
public final class DisplayLinkFrames: FrameSignal {
    private var pending: [FrameWaiter] = []

    public init() {}

    @discardableResult
    public func afterNextFrame(of view: NSView, _ done: @escaping @MainActor () -> Void) -> any ScheduledWork {
        let waiter = FrameWaiter { [weak self] waiter, _, _, _ in
            self?.pending.removeAll { $0 === waiter }
            done()
        }
        pending.append(waiter)
        waiter.onCancel = { [weak self] waiter in self?.pending.removeAll { $0 === waiter } }
        waiter.start(on: view)
        return waiter
    }
}

/// The display link's target: CADisplayLink calls an Objective-C selector, so this is an NSObject.
@MainActor
final class FrameWaiter: NSObject, ScheduledWork {
    private let done: @MainActor (FrameWaiter, UInt64, UInt64, UInt64) -> Void
    private var link: CADisplayLink?

    init(done: @escaping @MainActor (FrameWaiter, UInt64, UInt64, UInt64) -> Void) {
        self.done = done
    }

    func start(on view: NSView) {
        let link = view.displayLink(target: self, selector: #selector(tick(_:)))
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    var onCancel: (@MainActor (FrameWaiter) -> Void)?

    func cancel() {
        link?.invalidate()
        link = nil
        onCancel?(self)
        onCancel = nil
    }

    @objc private func tick(_ link: CADisplayLink) {
        link.invalidate()
        self.link = nil
        // CADisplayLink times are "Mach host time converted to seconds", the base of CLOCK_UPTIME_RAW.
        done(self, nanoseconds(link.targetTimestamp), nanoseconds(link.timestamp), nanoseconds(link.duration))
    }

    private func nanoseconds(_ seconds: CFTimeInterval) -> UInt64 {
        seconds > 0 ? UInt64((seconds * 1e9).rounded()) : 0
    }
}

/// The timing log as seen from a background queue.
public struct ProbeLines: Sendable {
    let writer: ProbeWriter

    /// Appends one line; numbers and fixed words only.
    public func write(_ line: String) {
        writer.append(Data((line + "\n").utf8))
    }
}

/// The probe's file writes, on one serial queue off the caller's thread. Under a busy disk one
/// `write(2)` on main took 100-300 ms under the load test, and a line written while the panel became
/// key held the show that long. Serial keeps the lines in call order; user-initiated, so the lines
/// land soon enough for the real-app tests that wait for them.
final class ProbeWriter: Sendable {
    private let queue = DispatchQueue(label: "flash.timing", qos: .userInitiated)
    private let sink: @Sendable (Data) -> Void

    init(sink: @escaping @Sendable (Data) -> Void) {
        self.sink = sink
    }

    func append(_ data: Data) {
        queue.async { [sink] in sink(data) }
    }

    func flush() {
        queue.sync {}
    }
}
