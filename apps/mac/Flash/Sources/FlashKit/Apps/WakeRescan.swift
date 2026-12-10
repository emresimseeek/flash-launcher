import AppKit

/// The safety net behind FSEvents: on wake and when the session
/// becomes active again, wait 5 s, then rescan once. A second trigger inside the wait is merged.
@MainActor
public final class WakeRescan {
    private let scheduler: Scheduler
    private let notificationCenter: NotificationCenter
    private let rescan: @MainActor () -> Void
    private var pending: (any ScheduledWork)?
    private var observers: [NSObjectProtocol] = []
    public static let delay: Duration = .seconds(5)

    /// `notificationCenter` must be `NSWorkspace.shared.notificationCenter` in the app: Apple says
    /// workspace notifications are posted there only.
    public init(scheduler: Scheduler, notificationCenter: NotificationCenter, rescan: @escaping @MainActor () -> Void) {
        self.scheduler = scheduler
        self.notificationCenter = notificationCenter
        self.rescan = rescan
        for name in [NSWorkspace.didWakeNotification, NSWorkspace.sessionDidBecomeActiveNotification] {
            observers.append(
                notificationCenter.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { self?.trigger() }
                })
        }
    }

    public func trigger() {
        guard pending == nil else { return }
        pending = scheduler.schedule(after: Self.delay) { [weak self] in
            guard let self else { return }
            self.pending = nil
            self.rescan()
        }
    }

    public func stop() {
        pending?.cancel()
        pending = nil
        for observer in observers {
            notificationCenter.removeObserver(observer)
        }
        observers.removeAll()
    }
}
