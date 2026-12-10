import AppKit
import FlashCore
import Foundation

/// Performs ⌘K row actions on listed open-window rows (`minimizeWindow`, `fullScreenWindow`,
/// `closeWindow`, and `hideApp` for `open_windows:<token>`).
@MainActor
public final class WindowActions {
    /// Poll interval after pressing a window's close button before deciding whether it closed.
    public static let closePollInterval: Duration = .milliseconds(100)
    /// Maximum wait for a closing window to disappear (apps prompting to save keep the window).
    public static let closeWaitTimeout: Duration = .seconds(2)

    private let session: NavigationSession<WindowSessionTable>
    private let access: WindowAccess
    private let appActions: AppActionPerformer
    private let scheduler: Scheduler
    private let hideHandingOver: @MainActor (pid_t) -> Void
    private let strategyProvider: @MainActor () -> ActivationStrategy
    private let frontPIDProvider: @MainActor () -> pid_t
    private let recordMode: Bool
    private let targetFileURL: URL?
    private let log: LogSink
    private let timingLine: (@Sendable (String) -> Void)?
    private let queue: DispatchQueue
    private var closePollWork: (any ScheduledWork)?
    private var handoverWork: (any ScheduledWork)?

    /// Called on main with a user-facing status line (nil clears).
    public var onStatus: (@MainActor (String?) -> Void)?
    /// Called on main when the window list should be refreshed (after Minimize, Close, or gone).
    public var onRefresh: (@MainActor () -> Void)?

    public init(
        session: NavigationSession<WindowSessionTable>,
        access: WindowAccess = SystemWindowAccess(),
        appActions: AppActionPerformer,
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
        queue: DispatchQueue = SystemWindowAccess.sharedQueue
    ) {
        self.session = session
        self.access = access
        self.appActions = appActions
        self.scheduler = scheduler
        self.hideHandingOver = hideHandingOver
        self.strategyProvider = strategy
        self.frontPIDProvider = frontPID
        self.recordMode = recordMode
        self.targetFileURL = targetFileURL
        self.log = log
        self.timingLine = timingLine
        self.queue = queue
    }

    /// Cancels any pending close poll or handover wait (called on scope leave or shutdown).
    public func cancelPending() {
        closePollWork?.cancel()
        closePollWork = nil
        handoverWork?.cancel()
        handoverWork = nil
    }

    /// Extracts the opaque window token from an `"open_windows:<token>"` item key.
    public static func token(fromItemKey itemKey: String) -> String? {
        guard itemKey.hasPrefix("open_windows:") else { return nil }
        let token = String(itemKey.dropFirst("open_windows:".count))
        return token.isEmpty ? nil : token
    }

    /// Minimizes the listed window; keeps the panel open and refreshes the list.
    public func minimize(token: String, done: (@MainActor (String?) -> Void)? = nil) {
        session.cancelRead()
        guard let entry = session.readTable({ $0.entry(for: token) }) else {
            reportGone(done: done)
            return
        }
        let target = loadTarget()
        if recordMode && target == nil {
            timingLine?("open_window minimize skipped")
            done?(nil)
            return
        }
        let start = ContinuousClock.now
        let access = self.access
        let recordMode = self.recordMode
        let timingLine = self.timingLine
        queue.async { [weak self] in
            if recordMode && !Self.matchesTarget(entry: entry, target: target, access: access) {
                timingLine?("open_window minimize skipped")
                Task { @MainActor in done?(nil) }
                return
            }
            let res = access.minimizeWindow(entry.handle, timeout: SystemWindowAccess.messagingTimeoutSeconds)
            let ms = Self.elapsedMs(since: start)
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.handlePressResult(action: "minimize", result: res, ms: ms, refreshOnOK: true, done: done)
                if case .success = res {
                    self.scheduleMinimizeRefresh()
                } else if case .failure(.cannotComplete) = res {
                    self.scheduleMinimizeRefresh()
                }
            }
        }
    }

    /// Presses the window's close button; keeps the panel open and polls until the window vanishes
    /// or `closeWaitTimeout` elapses, then refreshes the list.
    public func close(token: String, done: (@MainActor (String?) -> Void)? = nil) {
        session.cancelRead()
        guard let entry = session.readTable({ $0.entry(for: token) }) else {
            reportGone(done: done)
            return
        }
        let target = loadTarget()
        if recordMode && target == nil {
            timingLine?("open_window close skipped")
            done?(nil)
            return
        }
        let start = ContinuousClock.now
        let access = self.access
        let recordMode = self.recordMode
        let timingLine = self.timingLine
        queue.async { [weak self] in
            if recordMode && !Self.matchesTarget(entry: entry, target: target, access: access) {
                timingLine?("open_window close skipped")
                Task { @MainActor in done?(nil) }
                return
            }
            let res = access.pressClose(entry.handle, timeout: SystemWindowAccess.messagingTimeoutSeconds)
            let ms = Self.elapsedMs(since: start)
            Task { @MainActor [weak self] in
                guard let self else { return }
                switch res {
                case .success:
                    self.log.write(.info, "open_window close ok ms=\(ms)")
                    self.timingLine?("open_window close ok ms=\(ms)")
                    self.pollUntilClosed(entry: entry, remainingSteps: Self.maxClosePolls, done: done)
                case .failure(.cannotComplete):
                    // CannotComplete may still have delivered the press; never retry.
                    self.log.write(.info, "open_window close cannot_complete ms=\(ms)")
                    self.timingLine?("open_window close cannot_complete ms=\(ms)")
                    self.pollUntilClosed(entry: entry, remainingSteps: Self.maxClosePolls, done: done)
                case .failure(let err):
                    self.handlePressResult(
                        action: "close", result: .failure(err), ms: ms, refreshOnOK: false, done: done)
                }
            }
        }
    }

    /// Hides the panel (waiting for hand-over in mode B) and presses the window's full-screen button.
    /// In `--system-runner record` mode, records `open_window full_screen recorded` without pressing.
    public func fullScreen(token: String, done: (@MainActor (String?) -> Void)? = nil) {
        session.cancelRead()
        guard let entry = session.readTable({ $0.entry(for: token) }) else {
            reportGone(done: done)
            return
        }
        hideHandingOver(entry.pid)
        if recordMode {
            log.write(.info, "open_window full_screen recorded")
            timingLine?("open_window full_screen recorded")
            done?(nil)
            return
        }
        if strategyProvider() == .b {
            waitForHandover(entry: entry, remainingSteps: Self.maxHandoverPolls, done: done)
        } else {
            performFullScreenPress(entry: entry, done: done)
        }
    }

    /// Hides only the app instance owning the listed window (never other instances of the same bundle).
    public func hideApp(token: String, done: (@MainActor (String?) -> Void)? = nil) {
        session.cancelRead()
        guard let entry = session.readTable({ $0.entry(for: token) }) else {
            reportGone(done: done)
            return
        }
        hideHandingOver(entry.pid)
        appActions.hide(pid: entry.pid, name: entry.appName) { [weak self] err in
            if let err {
                self?.onStatus?(err)
            }
            done?(err)
        }
    }

    private static var maxClosePolls: Int { 20 }
    private static var maxHandoverPolls: Int { 50 }
    private static let handoverPollInterval: Duration = .milliseconds(10)
    /// macOS flips `kAXMinimizedAttribute` after the minimize animation (~350 ms), so one follow-up
    /// refresh catches the updated subtitle when the immediate refresh ran too early.
    private static let minimizeRefreshDelay: Duration = .milliseconds(450)

    private func scheduleMinimizeRefresh() {
        closePollWork?.cancel()
        closePollWork = scheduler.schedule(after: Self.minimizeRefreshDelay) { [weak self] in
            self?.closePollWork = nil
            self?.onRefresh?()
        }
    }

    private func pollUntilClosed(
        entry: ListedWindowEntry,
        remainingSteps: Int,
        done: (@MainActor (String?) -> Void)?
    ) {
        closePollWork?.cancel()
        if remainingSteps <= 0 {
            onRefresh?()
            done?(nil)
            return
        }
        let access = self.access
        closePollWork = scheduler.schedule(after: Self.closePollInterval) { [weak self] in
            guard let self else { return }
            self.queue.async { [weak self] in
                let stillExists = access.windowExists(entry.handle, timeout: SystemWindowAccess.listReadTimeoutSeconds)
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    if !stillExists {
                        self.onRefresh?()
                        done?(nil)
                    } else {
                        self.pollUntilClosed(entry: entry, remainingSteps: remainingSteps - 1, done: done)
                    }
                }
            }
        }
    }

    private func waitForHandover(
        entry: ListedWindowEntry,
        remainingSteps: Int,
        done: (@MainActor (String?) -> Void)?
    ) {
        handoverWork?.cancel()
        if frontPIDProvider() == entry.pid {
            performFullScreenPress(entry: entry, done: done)
            return
        }
        if remainingSteps <= 0 {
            let msg = "\(entry.appName) did not come to the front"
            onStatus?(msg)
            done?(msg)
            return
        }
        handoverWork = scheduler.schedule(after: Self.handoverPollInterval) { [weak self] in
            self?.waitForHandover(entry: entry, remainingSteps: remainingSteps - 1, done: done)
        }
    }

    private func performFullScreenPress(
        entry: ListedWindowEntry,
        done: (@MainActor (String?) -> Void)?
    ) {
        let start = ContinuousClock.now
        let access = self.access
        queue.async { [weak self] in
            let res = access.pressFullScreen(entry.handle, timeout: SystemWindowAccess.messagingTimeoutSeconds)
            let ms = Self.elapsedMs(since: start)
            Task { @MainActor [weak self] in
                self?.handlePressResult(action: "full_screen", result: res, ms: ms, refreshOnOK: false, done: done)
            }
        }
    }

    private func handlePressResult(
        action: String,
        result: Result<Void, WindowOperationError>,
        ms: Int,
        refreshOnOK: Bool,
        done: (@MainActor (String?) -> Void)?
    ) {
        switch result {
        case .success:
            log.write(.info, "open_window \(action) ok ms=\(ms)")
            timingLine?("open_window \(action) ok ms=\(ms)")
            if refreshOnOK { onRefresh?() }
            done?(nil)
        case .failure(.cannotComplete):
            log.write(.info, "open_window \(action) cannot_complete ms=\(ms)")
            timingLine?("open_window \(action) cannot_complete ms=\(ms)")
            if refreshOnOK { onRefresh?() }
            done?(nil)
        case .failure(.gone):
            log.write(.info, "open_window \(action) gone ms=\(ms)")
            timingLine?("open_window \(action) gone ms=\(ms)")
            reportGone(done: done)
        case .failure(let err):
            log.write(.info, "open_window \(action) failed ms=\(ms)")
            timingLine?("open_window \(action) failed ms=\(ms)")
            onStatus?(err.statusMessage)
            done?(err.statusMessage)
        }
    }

    private func reportGone(done: (@MainActor (String?) -> Void)?) {
        onStatus?("That window is gone")
        onRefresh?()
        done?("That window is gone")
    }

    private func loadTarget() -> WindowRecordTarget? {
        recordMode ? targetFileURL.flatMap(WindowRecordTarget.load(from:)) : nil
    }

    private nonisolated static func matchesTarget(
        entry: ListedWindowEntry,
        target: WindowRecordTarget?,
        access: WindowAccess
    ) -> Bool {
        guard let target else { return false }
        let title = access.readTitle(of: entry.handle, timeout: SystemWindowAccess.messagingTimeoutSeconds)
        return target.matches(pid: entry.pid, title: title)
    }

    private nonisolated static func elapsedMs(since start: ContinuousClock.Instant) -> Int {
        WindowMover.elapsedMilliseconds(since: start)
    }
}
