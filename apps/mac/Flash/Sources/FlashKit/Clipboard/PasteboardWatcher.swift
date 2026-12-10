import AppKit
import Foundation

/// The change counts of Flash's own pasteboard writes: a temporary paste's text and the restore that
/// follows it. The watcher skips both.
@MainActor
public protocol OwnPasteboardWrites: AnyObject {
    func isOwnWrite(_ changeCount: Int) -> Bool
    /// True when `changeCount` is an own write that stays on the clipboard (e.g. concealed copy).
    func isStayingOwnWrite(_ changeCount: Int) -> Bool
    /// True while a selection copy route holds the pasteboard from before ⌘C until after restore.
    var holdsPasteboard: Bool { get }
}

extension OwnPasteboardWrites {
    public func isStayingOwnWrite(_ changeCount: Int) -> Bool { false }
    public var holdsPasteboard: Bool { false }
}

/// The clipboard sources and privacy state a `PasteboardWatcher` reads.
@MainActor
public struct PasteboardWatcherInputs {
    public var source: ClipboardSource
    public var privacy: PasteboardPrivacy
    public var history: ActivationHistory
    public var frontmost: @MainActor () -> String?

    public init(
        source: ClipboardSource, privacy: PasteboardPrivacy, history: ActivationHistory,
        frontmost: @escaping @MainActor () -> String?
    ) {
        self.source = source
        self.privacy = privacy
        self.history = history
        self.frontmost = frontmost
    }
}

/// Timers, logging, probing and clock used by a `PasteboardWatcher`.
@MainActor
public struct PasteboardWatcherRuntime {
    public var timers: RepeatingTimers
    public var probe: TimingProbe?
    public var log: LogSink
    public var clock: () -> UInt64

    public init(
        timers: RepeatingTimers, probe: TimingProbe?, log: LogSink,
        clock: @escaping () -> UInt64 = uptimeNanoseconds
    ) {
        self.timers = timers
        self.probe = probe
        self.log = log
        self.clock = clock
    }
}

/// macOS has no copy notification (`NSPasteboard.h` declares none), so the watcher polls the change
/// count, which "increments each time the pasteboard ownership changes", and reads nothing else
/// while it stays the same.
@MainActor
public final class PasteboardWatcher {
    public static let interval: Duration = .milliseconds(500)
    public static let tolerance: Duration = .milliseconds(100)
    /// Low Power Mode halves the wake-ups.
    public static let lowPowerInterval: Duration = .seconds(1)
    public static let lowPowerTolerance: Duration = .milliseconds(200)
    /// Maximum time a template render waits for an in-flight capture from `checkNow()`.
    public static let templateCaptureWait: Duration = .milliseconds(500)
    /// The timing-mode tick window, in nanoseconds.
    static let tickWindowNs: UInt64 = 30_000_000_000

    private let source: ClipboardSource
    public let privacy: PasteboardPrivacy
    private let history: ActivationHistory
    private let frontmost: @MainActor () -> String?
    private let timers: RepeatingTimers
    private let capture: (ClipCandidate) -> Void
    private let probe: TimingProbe?
    private let log: LogSink
    private let clock: () -> UInt64
    public weak var own: OwnPasteboardWrites?

    /// Lowercased bundle ids from `clipboard.ignored_apps`.
    public var ignored: Set<String> = []
    public private(set) var isRunning = false
    public private(set) var isPaused = false
    public private(set) var isLowPower = false
    public private(set) var currentInterval: Duration = PasteboardWatcher.interval
    private var timer: (any ScheduledWork)?
    private var lastCount = 0
    private var isLastUserCopyRecorded = false
    private struct CaptureWaiter {
        let fire: @MainActor () -> Void
        let cancel: @MainActor () -> Void
    }

    private var pendingCaptureCount: Int?
    private var pendingCaptureWaiters: [CaptureWaiter] = []
    private var skips: [ClipSkip: Int] = [:]

    /// True when the user's current clipboard is not known to be in clipboard history.
    public var isClipboardUnrecorded: Bool {
        !isRunning || privacy.state != .recording || !isLastUserCopyRecorded
    }
    private var skipLogThrottle = CountLogThrottle()
    private var ticks = 0
    private var windowStartNs: UInt64 = 0

    public init(
        inputs: PasteboardWatcherInputs, runtime: PasteboardWatcherRuntime,
        capture: @escaping (ClipCandidate) -> Void
    ) {
        self.source = inputs.source
        self.privacy = inputs.privacy
        self.history = inputs.history
        self.frontmost = inputs.frontmost
        self.timers = runtime.timers
        self.capture = capture
        self.probe = runtime.probe
        self.log = runtime.log
        self.clock = runtime.clock
    }

    /// Records the current count only: what was on the clipboard before Flash started is never read.
    public func start(lowPower: Bool) {
        guard !isRunning else { return }
        isRunning = true
        self.isLowPower = lowPower
        lastCount = source.changeCount
        // An app already in front at start gets no activation notice, yet a copy made in it counts.
        history.activated(frontmost())
        privacy.observe(source.accessBehavior)
        windowStartNs = clock()
        schedule()
    }

    public func stop() {
        isRunning = false
        timer?.cancel()
        timer = nil
        pendingCaptureCount = nil
        let waiters = pendingCaptureWaiters
        pendingCaptureWaiters.removeAll()
        for waiter in waiters {
            waiter.cancel()
        }
    }

    /// Sleep, display sleep and a session switch stop the timer; waking runs one check at once, so a
    /// copy made just before sleep or in another session is picked up.
    public func setPaused(_ paused: Bool) {
        guard isRunning, paused != self.isPaused else { return }
        self.isPaused = paused
        timer?.cancel()
        timer = nil
        if paused {
            probe?.write("watch state=paused interval_ms=0")
        } else {
            checkNow()
            schedule()
        }
    }

    public func setLowPower(_ on: Bool) {
        guard on != isLowPower else { return }
        isLowPower = on
        guard isRunning, !isPaused else { return }
        timer?.cancel()
        schedule()
    }

    private func schedule() {
        guard isRunning, !isPaused else { return }
        currentInterval = isLowPower ? Self.lowPowerInterval : Self.interval
        let tolerance = isLowPower ? Self.lowPowerTolerance : Self.tolerance
        timer = timers.start(interval: currentInterval, tolerance: tolerance) { [weak self] in self?.tick() }
        probe?.write("watch state=running interval_ms=\(currentInterval.wholeMilliseconds)")
    }

    func tick() {
        ticks += 1
        let now = clock()
        if probe != nil, now - windowStartNs >= Self.tickWindowNs {
            probe?.write("watch ticks=\(ticks) window_ms=\((now - windowStartNs) / 1_000_000)")
            ticks = 0
            windowStartNs = now
        }
        checkNow()
    }

    /// One check now: the clipboard scope opening and every temporary paste's save call it first, so
    /// a copy made a moment ago is listed and never lost behind Flash's own write.
    public func checkNow() {
        guard isRunning else { return }
        if own?.holdsPasteboard == true { return }
        // Drained on every check, moved count or not: an app left long before a copy must not count.
        let activated = history.drain()
        let count = source.changeCount
        guard count != lastCount else { return }
        lastCount = count
        let seen = clock()
        if own?.isStayingOwnWrite(count) == true {
            isLastUserCopyRecorded = false
            pendingCaptureCount = nil
            drainPendingWaiters()
            noteSkip(.own, seen: seen)
            return
        }
        if own?.isOwnWrite(count) == true {
            noteSkip(.own, seen: seen)
            return
        }
        isLastUserCopyRecorded = false
        pendingCaptureCount = nil
        drainPendingWaiters()
        // Read at run time on each moved count, before anything else: a property, no content.
        let before = source.accessBehavior
        privacy.observe(before)
        guard privacy.state == .recording else { return }
        let context = PasteboardReader.ReadContext(
            ignored: ignored, frontmost: frontmost(), activated: activated, seenAtNs: seen)
        let outcome = PasteboardReader.read(source, context: context, clock: clock)
        switch outcome {
        case .skip(let reason):
            noteSkip(reason, seen: seen)
        case .capture(var candidate):
            if privacy.readIsExperiment(before) {
                privacy.recordExperiment(before: before, readAfter: { source.accessBehavior }, probe: probe)
                guard privacy.state == .recording else { return }
            }
            candidate.changeCount = count
            pendingCaptureCount = count
            capture(candidate)
        }
    }

    /// Reports the completion of a `ClipCapture` job back to main so `isClipboardUnrecorded`
    /// reflects whether the user's latest copy entered history, and wakes any pending render wait.
    public func noteCaptureDone(_ done: ClipCapture.Done) {
        if done.candidate.changeCount == lastCount, done.skipped == nil, done.errorKind == nil {
            isLastUserCopyRecorded = true
        }
        if pendingCaptureCount == done.candidate.changeCount {
            pendingCaptureCount = nil
            drainPendingWaiters()
        }
    }

    /// Runs `checkNow()` and invokes `done(isClipboardUnrecorded)` once any capture started by this
    /// check finishes or `deadline` elapses, whichever comes first, without blocking main.
    public func prepareForTemplateRender(
        scheduler: Scheduler,
        deadline: Duration = PasteboardWatcher.templateCaptureWait,
        done: @escaping @MainActor (_ clipboardUnrecorded: Bool) -> Void
    ) {
        checkNow()
        guard pendingCaptureCount != nil else {
            done(isClipboardUnrecorded)
            return
        }
        var fired = false
        var timeoutWork: (any ScheduledWork)?
        let finish: @MainActor () -> Void = { [weak self] in
            guard !fired else { return }
            fired = true
            timeoutWork?.cancel()
            timeoutWork = nil
            done(self?.isClipboardUnrecorded ?? true)
        }
        let cancel: @MainActor () -> Void = {
            fired = true
            timeoutWork?.cancel()
            timeoutWork = nil
        }
        pendingCaptureWaiters.append(CaptureWaiter(fire: finish, cancel: cancel))
        timeoutWork = scheduler.schedule(after: deadline) {
            finish()
        }
    }

    private func drainPendingWaiters() {
        let waiters = pendingCaptureWaiters
        pendingCaptureWaiters.removeAll()
        for waiter in waiters {
            waiter.fire()
        }
    }

    private func noteSkip(_ reason: ClipSkip, seen: UInt64) {
        skips[reason, default: 0] += 1
        probe?.write("clip t_seen=\(seen) t_read=0 t_done=0 kind=- bytes=0 skipped=\(reason.rawValue)")
        guard skipLogThrottle.shouldLog(at: clock()) else { return }
        let parts = ClipSkip.allCases.compactMap { reason in skips[reason].map { "\(reason.rawValue)=\($0)" } }
        log.write(.info, "clipboard: skipped \(parts.joined(separator: " "))")
        skips.removeAll()
    }
}
