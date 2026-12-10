import Foundation

/// A pending piece of delayed work.
@MainActor
public protocol ScheduledWork: AnyObject {
    func cancel()
}

/// Runs work later on the main actor. Injected, so the logic tests drive the 500 ms Enter wait,
/// the 5 s wake delay and the 30 s Spotlight timeout with a manual clock.
@MainActor
public protocol Scheduler: AnyObject {
    @discardableResult
    func schedule(after delay: Duration, _ work: @escaping @MainActor () -> Void) -> any ScheduledWork
    @discardableResult
    func schedule(
        after delay: Duration, tolerance: Duration?, _ work: @escaping @MainActor () -> Void
    ) -> any ScheduledWork
}

extension Scheduler {
    @discardableResult
    public func schedule(
        after delay: Duration, tolerance: Duration?, _ work: @escaping @MainActor () -> Void
    ) -> any ScheduledWork {
        schedule(after: delay, work)
    }
}

/// The production scheduler: one main-actor task per piece of work.
@MainActor
public final class MainScheduler: Scheduler {
    public init() {}

    @discardableResult
    public func schedule(after delay: Duration, _ work: @escaping @MainActor () -> Void) -> any ScheduledWork {
        schedule(after: delay, tolerance: nil, work)
    }

    @discardableResult
    public func schedule(
        after delay: Duration, tolerance: Duration?, _ work: @escaping @MainActor () -> Void
    ) -> any ScheduledWork {
        let item = TaskWork()
        // The task holds the item until it ends, so a caller may drop the returned handle.
        item.task = Task { @MainActor in
            try? await Task.sleep(for: delay, tolerance: tolerance)
            guard !item.cancelled else { return }
            work()
        }
        return item
    }
}

@MainActor
private final class TaskWork: ScheduledWork {
    var task: Task<Void, Never>?
    var cancelled = false

    func cancel() {
        cancelled = true
        task?.cancel()
    }
}

/// A repeating main-run-loop timer; a manual one in the tests.
@MainActor
public protocol RepeatingTimers: AnyObject {
    func start(interval: Duration, tolerance: Duration, _ tick: @escaping @MainActor () -> Void) -> any ScheduledWork
}

/// `Timer` on the main run loop in the common modes, so it keeps firing while a menu is open (a copy
/// made from a context menu is still seen). The tolerance is "at least 10% of the interval", which
/// the header says has "significant positive impact on the power usage".
@MainActor
public final class MainRunLoopTimers: RepeatingTimers {
    public init() {}

    public func start(interval: Duration, tolerance: Duration, _ tick: @escaping @MainActor () -> Void)
        -> any ScheduledWork
    {
        let timer = Timer(timeInterval: interval.timeInterval, repeats: true) { _ in
            MainActor.assumeIsolated { tick() }
        }
        timer.tolerance = tolerance.timeInterval
        RunLoop.main.add(timer, forMode: .common)
        return TimerWork(timer)
    }
}

/// "you should always call the invalidate() method from the same thread on which the timer was
/// installed": main, as both are main-actor isolated.
@MainActor
final class TimerWork: ScheduledWork {
    private let timer: Timer

    init(_ timer: Timer) {
        self.timer = timer
    }

    func cancel() { timer.invalidate() }
}

extension Duration {
    /// Seconds as `TimeInterval`, for the APIs that take one.
    public var timeInterval: TimeInterval {
        let parts = components
        return TimeInterval(parts.seconds) + TimeInterval(parts.attoseconds / 1_000_000_000)
            / TimeInterval(NSEC_PER_SEC)
    }

    public var wholeMilliseconds: Int64 {
        Int64((self / .milliseconds(1)).rounded(.down))
    }
}
