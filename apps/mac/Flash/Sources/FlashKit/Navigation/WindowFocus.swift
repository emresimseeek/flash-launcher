import AppKit
import FlashCore
import Foundation

/// Which activation route brings a window's owning process forward after raising the window.
public enum FocusRoute: Equatable, Sendable {
    /// Uses `openPath` when only one instance of the bundle runs, otherwise `activatePID` with
    /// `axFrontmost` fallback.
    case auto
    /// `NSWorkspace.openApplication(at:configuration:)` with `activates = true` (single-instance only).
    case openPath
    /// `NSRunningApplication.activate(options: [])` on the window's exact pid.
    case activatePID
    /// `AXUIElementSetAttributeValue(app, kAXFrontmostAttribute, kCFBooleanTrue)` on the window's exact pid.
    case axFrontmost
}

/// Outcome of focusing one window row.
public enum WindowFocusOutcome: Equatable, Sendable {
    case focused
    case gone
    case skipped
    case notRunning
    case failed(String)
}

/// Brings a listed window to the front: hides the panel, unminimizes and raises the window on the
/// serial AX queue, unhides its app if needed, and activates the owning process.
@MainActor
public final class WindowFocus {
    /// Deadline for the target app and focused window to settle after focus.
    public static let settleDeadline: Duration = .seconds(1)

    private let session: NavigationSession<WindowSessionTable>
    private let access: WindowAccess
    private let runningApps: RunningApps
    private let openApplication: @MainActor (URL) -> Bool
    private let hideForOpening: @MainActor (pid_t) -> Void
    private let recordMode: Bool
    private let targetFileURL: URL?
    private let route: FocusRoute
    private let log: LogSink
    private let timingLine: (@Sendable (String) -> Void)?
    private let queue: DispatchQueue

    /// Called on main when focusing fails with a user-facing status message.
    public var onStatus: (@MainActor (String) -> Void)?
    /// Called on main when the window is gone so the scope can refresh.
    public var onWindowGone: (@MainActor () -> Void)?

    public init(
        session: NavigationSession<WindowSessionTable>,
        access: WindowAccess = SystemWindowAccess(),
        runningApps: RunningApps = SystemRunningApps(),
        openApplication: @escaping @MainActor (URL) -> Bool,
        hideForOpening: @escaping @MainActor (pid_t) -> Void,
        recordMode: Bool = false,
        targetFileURL: URL? = nil,
        route: FocusRoute = .auto,
        log: LogSink,
        timingLine: (@Sendable (String) -> Void)? = nil,
        queue: DispatchQueue = SystemWindowAccess.sharedQueue
    ) {
        self.session = session
        self.access = access
        self.runningApps = runningApps
        self.openApplication = openApplication
        self.hideForOpening = hideForOpening
        self.recordMode = recordMode
        self.targetFileURL = targetFileURL
        self.route = route
        self.log = log
        self.timingLine = timingLine
        self.queue = queue
    }

    /// Focuses the window identified by `token`.
    public func focus(
        token: String,
        completion: (@MainActor (WindowFocusOutcome) -> Void)? = nil
    ) {
        session.cancelRead()
        guard let entry = session.readTable({ $0.entry(for: token) }) else {
            onStatus?("That window is gone")
            onWindowGone?()
            completion?(.gone)
            return
        }
        let target = recordMode ? targetFileURL.flatMap(WindowRecordTarget.load(from:)) : nil
        if recordMode && target == nil {
            timingLine?("open_window focus skipped")
            completion?(.skipped)
            return
        }
        let start = ContinuousClock.now
        hideForOpening(entry.pid)

        let access = self.access
        let recordMode = self.recordMode
        let route = self.route
        let log = self.log
        let timingLine = self.timingLine

        queue.async { [weak self] in
            if recordMode {
                let currentTitle = access.readTitle(
                    of: entry.handle, timeout: SystemWindowAccess.messagingTimeoutSeconds)
                guard let target, target.matches(pid: entry.pid, title: currentTitle) else {
                    timingLine?("open_window focus skipped")
                    Task { @MainActor [weak self] in
                        let _ = self
                        completion?(.skipped)
                    }
                    return
                }
            }
            let raiseResult = access.raiseWindow(
                entry.handle,
                unminimize: entry.isMinimized,
                timeout: SystemWindowAccess.messagingTimeoutSeconds
            )
            if case .failure(let err) = raiseResult {
                let ms = Self.elapsedMs(since: start)
                log.write(.info, "open_window focus failed ms=\(ms)")
                timingLine?("open_window focus failed ms=\(ms)")
                Task { @MainActor [weak self] in
                    if err == .gone {
                        self?.onStatus?("That window is gone")
                        self?.onWindowGone?()
                        completion?(.gone)
                    } else {
                        self?.onStatus?(err.statusMessage)
                        completion?(.failed(err.statusMessage))
                    }
                }
                return
            }

            Task { @MainActor [weak self] in
                guard let self else { return }
                self.activateApp(entry: entry, route: route, start: start, completion: completion)
            }
        }
    }

    private func activateApp(
        entry: ListedWindowEntry,
        route: FocusRoute,
        start: ContinuousClock.Instant,
        completion: (@MainActor (WindowFocusOutcome) -> Void)?
    ) {
        guard let instance = runningApps.instance(for: entry.pid), !instance.isTerminated else {
            onStatus?("That app is no longer running")
            completion?(.notRunning)
            return
        }
        if instance.isHidden {
            _ = instance.unhide()
        }
        let instancesOfBundle = entry.bundleID.isEmpty ? [instance] : runningApps.instances(of: entry.bundleID)
        let chosen: FocusRoute
        switch route {
        case .auto:
            if instancesOfBundle.count == 1, entry.bundleURL != nil {
                chosen = .openPath
            } else {
                chosen = .activatePID
            }
        case .openPath:
            // Never use the bundle open path when multiple instances share the bundle id.
            chosen = instancesOfBundle.count == 1 && entry.bundleURL != nil ? .openPath : .activatePID
        case .activatePID, .axFrontmost:
            chosen = route
        }

        switch chosen {
        case .openPath:
            if let url = entry.bundleURL {
                _ = openApplication(url)
            } else {
                _ = instance.activate()
            }
            finishFocus(start: start, outcome: .focused, completion: completion)
        case .activatePID:
            let ok = instance.activate()
            if ok || route == .activatePID {
                finishFocus(start: start, outcome: .focused, completion: completion)
            } else {
                runAXFrontmost(pid: entry.pid, start: start, completion: completion)
            }
        case .axFrontmost:
            runAXFrontmost(pid: entry.pid, start: start, completion: completion)
        case .auto:
            finishFocus(start: start, outcome: .focused, completion: completion)
        }
    }

    private func runAXFrontmost(
        pid: pid_t,
        start: ContinuousClock.Instant,
        completion: (@MainActor (WindowFocusOutcome) -> Void)?
    ) {
        let access = self.access
        queue.async { [weak self] in
            let res = access.setFrontmost(pid: pid, timeout: SystemWindowAccess.messagingTimeoutSeconds)
            Task { @MainActor [weak self] in
                guard let self else { return }
                switch res {
                case .success:
                    self.finishFocus(start: start, outcome: .focused, completion: completion)
                case .failure(let err):
                    self.onStatus?(err.statusMessage)
                    self.finishFocus(start: start, outcome: .failed(err.statusMessage), completion: completion)
                }
            }
        }
    }

    private func finishFocus(
        start: ContinuousClock.Instant,
        outcome: WindowFocusOutcome,
        completion: (@MainActor (WindowFocusOutcome) -> Void)?
    ) {
        let ms = Self.elapsedMs(since: start)
        let word = outcome == .focused ? "ok" : "failed"
        log.write(.info, "open_window focus \(word) ms=\(ms)")
        timingLine?("open_window focus \(word) ms=\(ms)")
        completion?(outcome)
    }

    private nonisolated static func elapsedMs(since start: ContinuousClock.Instant) -> Int {
        WindowMover.elapsedMilliseconds(since: start)
    }
}
