import FlashCore
import Foundation

/// When the app asks the core for a scan. The core never scans on its own, and a scan asked for
/// while one runs replaces it, so every trigger waits for its quiet period and lands as one call.
@MainActor
public final class ScanScheduler {
    /// The first scan waits this long after start-up settles, so it never overlaps launch work.
    public static let firstScanDelay = Duration.seconds(5)
    /// Several `[files]` edits or blocked-list changes in a row become one scan.
    public static let staleDelay = Duration.seconds(2)

    private let scheduler: Scheduler
    private let scan: @MainActor () -> Void
    private var pending: (any ScheduledWork)?
    private var isSettled = false
    private var isFirstScanOwed = false
    /// Start-up settled while the index was still loading: the load's end decides the first scan.
    private var isLoadPending = false
    /// True while the welcome window shows its files row unanswered: a user who grants access then
    /// gets one full scan instead of a blocked one followed by a second.
    public var waitsForWelcome = false {
        didSet {
            if oldValue, !waitsForWelcome, isFirstScanOwed { scheduleFirst() }
        }
    }
    public private(set) var isScanning = false

    /// `scan` stores the scan-start event id, probes access afresh and calls the core.
    public init(scheduler: Scheduler, scan: @escaping @MainActor () -> Void) {
        self.scheduler = scheduler
        self.scan = scan
    }

    /// Start-up is over (the app catalog's first sync); an empty index now gets its first scan.
    public func startUpSettled(status: IndexStatus) {
        isSettled = true
        if status.state == .loading {
            isLoadPending = true
        } else if status.state == .empty {
            isFirstScanOwed = true
            scheduleFirst()
        } else if status.isStale {
            scheduleStale()
        }
    }

    private func scheduleFirst() {
        guard isSettled, isFirstScanOwed, !waitsForWelcome else { return }
        schedule(after: Self.firstScanDelay)
    }

    /// Every status the core posts: a stale index is scanned 2 s after the last trigger, a deleted
    /// one is scanned as a first scan.
    public func statusChanged(_ status: IndexStatus) {
        isScanning = status.state == .scanning
        if isLoadPending, status.state != .loading {
            isLoadPending = false
            if status.state == .empty, !isFirstScanOwed {
                isFirstScanOwed = true
                scheduleFirst()
                return
            }
        }
        if status.state == .empty, status.wasDiscarded, !isFirstScanOwed {
            isFirstScanOwed = true
            scheduleFirst()
            return
        }
        if status.state == .ready, isFirstScanOwed {
            isFirstScanOwed = false
        }
        guard isSettled, status.isStale, !isScanning else { return }
        scheduleStale()
    }

    /// A `[files]` change or a new blocked list: the index goes stale, scan once things are quiet.
    public func settingsChanged() {
        guard isSettled else { return }
        scheduleStale()
    }

    private func scheduleStale() {
        schedule(after: Self.staleDelay)
    }

    /// "Rebuild Index": at once.
    public func rebuild() {
        pending?.cancel()
        pending = nil
        scan()
    }

    private func schedule(after delay: Duration) {
        pending?.cancel()
        pending = scheduler.schedule(after: delay) { [weak self] in
            guard let self else { return }
            self.pending = nil
            self.scan()
        }
    }

    public func cancel() {
        pending?.cancel()
        pending = nil
    }
}
