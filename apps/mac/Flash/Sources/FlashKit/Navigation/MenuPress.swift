import AppKit
import FlashCore
import Foundation

/// Runs a selected menu item (`PRESS_MENU_ITEM`) in the target app: cancels any in-flight walk,
/// re-checks that the item is still enabled, hides Flash, waits for focus hand-over in mode B, and
/// performs `kAXPressAction`.
@MainActor
public final class MenuPress {
    /// Poll interval while waiting for mode B activation hand-over.
    public static let handoverPollInterval: Duration = .milliseconds(10)

    private let session: NavigationSession<MenuSessionTable>
    private let access: MenuAccess
    private let runningApps: RunningApps
    private let scheduler: Scheduler
    private let hideHandingOver: @MainActor (pid_t) -> Void
    private let strategyProvider: @MainActor () -> ActivationStrategy
    private let frontPIDProvider: @MainActor () -> pid_t
    private let recordMode: Bool
    private let targetFileURL: URL?
    private let log: LogSink
    private let timingLine: (@Sendable (String) -> Void)?
    private let queue: DispatchQueue
    private let now: @Sendable () -> ContinuousClock.Instant
    private var pendingWork: (any ScheduledWork)?
    private var isPressInFlight = false

    /// Called on main with a user-facing status line when a press cannot run or fails.
    public var onStatus: (@MainActor (String) -> Void)?

    public init(
        session: NavigationSession<MenuSessionTable>,
        access: MenuAccess = SystemMenuAccess(),
        runningApps: RunningApps = SystemRunningApps(),
        scheduler: Scheduler,
        hideHandingOver: @escaping @MainActor (pid_t) -> Void,
        strategy: @escaping @MainActor () -> ActivationStrategy = { shippedStrategy },
        frontPID: @escaping @MainActor () -> pid_t = {
            NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0
        },
        recordMode: Bool = false,
        targetFileURL: URL? = nil,
        log: LogSink,
        timingLine: (@Sendable (String) -> Void)? = nil,
        queue: DispatchQueue = SystemWindowAccess.sharedQueue,
        now: @escaping @Sendable () -> ContinuousClock.Instant = { ContinuousClock.now }
    ) {
        self.session = session
        self.access = access
        self.runningApps = runningApps
        self.scheduler = scheduler
        self.hideHandingOver = hideHandingOver
        self.strategyProvider = strategy
        self.frontPIDProvider = frontPID
        self.recordMode = recordMode
        self.targetFileURL = targetFileURL
        self.log = log
        self.timingLine = timingLine
        self.queue = queue
        self.now = now
    }

    /// Cancels any pending scheduled press or handover poll.
    public func cancelPending() {
        pendingWork?.cancel()
        pendingWork = nil
        isPressInFlight = false
    }

    /// Runs the menu item identified by `token`.
    public func press(token: String, done: (@MainActor (String?) -> Void)? = nil) {
        guard !isPressInFlight else { return }
        session.cancelRead()
        guard let entry = session.readTable({ $0.entry(for: token) }) else {
            finish("That menu item is gone", done: done)
            return
        }
        guard let app = runningApps.instance(for: entry.pid), !app.isTerminated else {
            finish("That app is no longer running", done: done)
            return
        }
        let appName = app.localizedName ?? "That app"
        let target = recordMode ? targetFileURL.flatMap(WindowRecordTarget.load(from:)) : nil
        if recordMode && (target == nil || target?.pid != entry.pid) {
            timingLine?("menu_item press skipped")
            log.write(.info, "menu_item press skipped")
            done?(nil)
            return
        }

        isPressInFlight = true
        let start = now()
        let access = self.access
        let timingLine = self.timingLine
        let log = self.log
        let listTimeout = SystemWindowAccess.listReadTimeoutSeconds
        queue.async { [weak self] in
            if let target {
                let title = access.focusedWindowTitle(of: entry.pid, timeout: listTimeout)
                guard let title, target.matches(pid: entry.pid, title: title) else {
                    timingLine?("menu_item press skipped")
                    log.write(.info, "menu_item press skipped")
                    Task { @MainActor [weak self] in
                        self?.isPressInFlight = false
                        done?(nil)
                    }
                    return
                }
            }
            let enabled = access.isMenuItemEnabled(entry.handle, timeout: listTimeout)
            Task { @MainActor [weak self] in
                guard let self else { return }
                guard self.session.readTable({ $0.entry(for: token) != nil }) else {
                    self.isPressInFlight = false
                    done?(nil)
                    return
                }
                switch enabled {
                case .success(false):
                    self.isPressInFlight = false
                    self.finish("\(entry.title) is not available right now", done: done)
                case .failure(.invalidUIElement):
                    self.isPressInFlight = false
                    self.finish("That menu item is gone", done: done)
                case .failure(.notResponding):
                    self.isPressInFlight = false
                    self.finish("That app isn't responding", done: done)
                case .failure(.other):
                    self.isPressInFlight = false
                    self.finish("Could not run \(entry.title)", done: done)
                case .success(true):
                    self.hideAndPress(entry: entry, appName: appName, start: start, done: done)
                }
            }
        }
    }

    private func hideAndPress(
        entry: ListedMenuEntry,
        appName: String,
        start: ContinuousClock.Instant,
        done: (@MainActor (String?) -> Void)?
    ) {
        let strategy = strategyProvider()
        hideHandingOver(entry.pid)
        pendingWork?.cancel()
        pendingWork = nil
        switch strategy {
        case .a:
            // One main-run-loop turn after orderOut lets the target app's key window resume before
            // the menu action fires.
            pendingWork = scheduler.schedule(after: .zero) { [weak self] in
                self?.pendingWork = nil
                self?.performPress(entry: entry, start: start, done: done)
            }
        case .b:
            let deadline = now() + WindowMover.frontAppHandoverTimeout
            pollHandover(entry: entry, appName: appName, start: start, deadline: deadline, done: done)
        }
    }

    private func pollHandover(
        entry: ListedMenuEntry,
        appName: String,
        start: ContinuousClock.Instant,
        deadline: ContinuousClock.Instant,
        done: (@MainActor (String?) -> Void)?
    ) {
        if frontPIDProvider() == entry.pid {
            performPress(entry: entry, start: start, done: done)
            return
        }
        if now() >= deadline {
            isPressInFlight = false
            finish("\(appName) did not come to the front", done: done)
            return
        }
        pendingWork = scheduler.schedule(after: Self.handoverPollInterval) { [weak self] in
            self?.pendingWork = nil
            self?.pollHandover(entry: entry, appName: appName, start: start, deadline: deadline, done: done)
        }
    }

    private func performPress(
        entry: ListedMenuEntry,
        start: ContinuousClock.Instant,
        done: (@MainActor (String?) -> Void)?
    ) {
        let access = self.access
        let log = self.log
        let timingLine = self.timingLine
        let now = self.now
        let actionTimeout = SystemWindowAccess.messagingTimeoutSeconds
        queue.async { [weak self] in
            let result = access.pressMenuItem(entry.handle, timeout: actionTimeout)
            let ms = WindowMover.elapsedMilliseconds(since: start, to: now())
            let statusMessage: String?
            switch result {
            case .success(.pressed):
                log.write(.info, "menu_item press ok ms=\(ms)")
                timingLine?("menu_item press ok ms=\(ms)")
                statusMessage = nil
            case .success(.cannotComplete):
                log.write(.info, "menu_item press cannot_complete ms=\(ms)")
                timingLine?("menu_item press cannot_complete ms=\(ms)")
                statusMessage = nil
            case .failure(.invalidUIElement):
                log.write(.info, "menu_item press gone ms=\(ms)")
                timingLine?("menu_item press gone ms=\(ms)")
                statusMessage = "That menu item is gone"
            case .failure(.notResponding):
                log.write(.info, "menu_item press timeout ms=\(ms)")
                timingLine?("menu_item press timeout ms=\(ms)")
                statusMessage = "That app isn't responding"
            case .failure(.other(let code)):
                log.write(.info, "menu_item press error=\(code) ms=\(ms)")
                timingLine?("menu_item press error=\(code) ms=\(ms)")
                statusMessage = "Could not run \(entry.title)"
            }
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.isPressInFlight = false
                if let statusMessage {
                    self.onStatus?(statusMessage)
                }
                done?(statusMessage)
            }
        }
    }

    private func finish(_ message: String, done: (@MainActor (String?) -> Void)?) {
        onStatus?(message)
        done?(message)
    }
}
