import AppKit
import Foundation

/// `[auto_quit]` as the monitor uses it.
public struct AutoQuitSettings: Equatable, Sendable {
    public static let defaultIdleMinutes = 30
    static let nanosPerMinute: UInt64 = 60_000_000_000

    public var isEnabled: Bool
    public var idleMinutes: Int
    public var excludedApps: Set<String>
    /// Minutes per bundle id; unreadable values fall back to `idleMinutes`.
    public var appTimeouts: [String: Int]

    public init(
        isEnabled: Bool = false, idleMinutes: Int = defaultIdleMinutes, excludedApps: Set<String> = [],
        appTimeouts: [String: Int] = [:]
    ) {
        self.isEnabled = isEnabled
        self.idleMinutes = idleMinutes
        self.excludedApps = excludedApps
        self.appTimeouts = appTimeouts
    }

    public init(core: CoreClient) {
        let timeouts = core.stringMapSetting("auto_quit.app_timeouts").compactMapValues {
            Int($0.trimmingCharacters(in: .whitespaces)).flatMap { $0 > 0 ? $0 : nil }
        }
        self.init(
            isEnabled: core.boolSetting("auto_quit.enabled") ?? false,
            idleMinutes: core.intSetting("auto_quit.idle_minutes") ?? Self.defaultIdleMinutes,
            excludedApps: Set(core.stringListSetting("auto_quit.excluded_apps")),
            appTimeouts: timeouts)
    }

    public func timeoutNanos(for bundleID: String) -> UInt64 {
        let minutes = max(1, appTimeouts[bundleID] ?? idleMinutes)
        return UInt64(minutes) * Self.nanosPerMinute
    }
}

/// One running app as the monitor sees it.
public struct IdleAppCandidate: Equatable, Sendable {
    public var bundleID: String
    public var pid: pid_t
    public var isRegular: Bool

    public init(bundleID: String, pid: pid_t, isRegular: Bool = true) {
        self.bundleID = bundleID
        self.pid = pid
        self.isRegular = isRegular
    }
}

/// Running apps and the gentle quit; the workspace in the app, a fake in the tests.
@MainActor
public protocol RunningAppsSource: AnyObject {
    func runningApps() -> [IdleAppCandidate]
    func frontmostBundleID() -> String?
    /// A normal quit request, so unsaved documents still ask.
    @discardableResult
    func terminate(pid: pid_t) -> Bool
}

@MainActor
public final class WorkspaceRunningApps: RunningAppsSource {
    public init() {}

    public func runningApps() -> [IdleAppCandidate] {
        NSWorkspace.shared.runningApplications.compactMap { app in
            guard let id = app.bundleIdentifier, !app.isTerminated else { return nil }
            return IdleAppCandidate(
                bundleID: id, pid: app.processIdentifier, isRegular: app.activationPolicy == .regular)
        }
    }

    public func frontmostBundleID() -> String? {
        NSWorkspace.shared.frontmostApplication?.bundleIdentifier
    }

    public func terminate(pid: pid_t) -> Bool {
        NSRunningApplication(processIdentifier: pid)?.terminate() ?? false
    }
}

/// The pure rule: which apps have been idle past their timeout.
public enum IdleAppPlanner {
    public static let neverQuit: Set<String> = ["com.apple.finder", "com.apple.loginwindow", "com.apple.dock"]

    public static func appsToQuit(
        apps: [IdleAppCandidate], lastActive: [String: UInt64], now: UInt64, settings: AutoQuitSettings,
        ownBundleID: String?, ownPID: pid_t, frontmost: String?
    ) -> [IdleAppCandidate] {
        guard settings.isEnabled else { return [] }
        return apps.filter { app in
            guard app.isRegular, app.pid != ownPID, app.bundleID != ownBundleID, app.bundleID != frontmost,
                !neverQuit.contains(app.bundleID), !settings.excludedApps.contains(app.bundleID),
                let seen = lastActive[app.bundleID], now >= seen
            else { return false }
            return now - seen >= settings.timeoutNanos(for: app.bundleID)
        }
    }
}

/// Quits regular apps left in the background past their idle timeout. Activations come from the
/// watcher hub; a coarse tick exists only while Auto-Quit is on. Idle time uses the uptime clock,
/// which stops during sleep, so waking the Mac never quits everything at once.
@MainActor
public final class IdleAppMonitor {
    public static let tick: Duration = .seconds(60)

    public private(set) var settings = AutoQuitSettings()
    /// Last time each app was in front, or first seen (an app never activated since enabling starts
    /// its clock then, not at zero).
    public private(set) var lastActive: [String: UInt64] = [:]
    public private(set) var quitCount = 0

    private let source: RunningAppsSource
    private let scheduler: Scheduler
    private let clock: () -> UInt64
    private let ownBundleID: String?
    private let ownPID: pid_t
    private let log: LogSink
    private var tickWork: (any ScheduledWork)?

    public init(
        source: RunningAppsSource, scheduler: Scheduler, log: LogSink,
        clock: @escaping () -> UInt64 = uptimeNanoseconds,
        ownBundleID: String? = Bundle.main.bundleIdentifier, ownPID: pid_t = getpid()
    ) {
        self.source = source
        self.scheduler = scheduler
        self.log = log
        self.clock = clock
        self.ownBundleID = ownBundleID
        self.ownPID = ownPID
    }

    public var isTicking: Bool { tickWork != nil }

    public func apply(_ next: AutoQuitSettings) {
        let wasEnabled = settings.isEnabled
        settings = next
        if next.isEnabled, !wasEnabled {
            lastActive = [:]
            seen(source.runningApps())
            scheduleTick()
        } else if !next.isEnabled {
            stop()
        }
    }

    public func activated(_ bundleID: String?) {
        guard settings.isEnabled, let bundleID else { return }
        lastActive[bundleID] = clock()
    }

    public func stop() {
        tickWork?.cancel()
        tickWork = nil
        lastActive = [:]
    }

    /// One pass; public for the tests and for a manual check.
    public func check() {
        guard settings.isEnabled else { return }
        let apps = source.runningApps()
        let now = clock()
        let front = source.frontmostBundleID()
        if let front { lastActive[front] = now }
        seen(apps)
        let running = Set(apps.map(\.bundleID))
        lastActive = lastActive.filter { running.contains($0.key) }
        let idle = IdleAppPlanner.appsToQuit(
            apps: apps, lastActive: lastActive, now: now, settings: settings, ownBundleID: ownBundleID,
            ownPID: ownPID, frontmost: front)
        for app in idle {
            if source.terminate(pid: app.pid) { quitCount += 1 }
            // Restart the clock: an app that refuses (a save sheet) is asked again only after a full timeout.
            lastActive[app.bundleID] = now
        }
        if !idle.isEmpty {
            log.write(.info, "auto_quit: asked \(idle.count) idle app(s) to quit")
        }
    }

    private func seen(_ apps: [IdleAppCandidate]) {
        let now = clock()
        for app in apps where app.isRegular && lastActive[app.bundleID] == nil {
            lastActive[app.bundleID] = now
        }
    }

    private func scheduleTick() {
        tickWork?.cancel()
        tickWork = scheduler.schedule(after: Self.tick, tolerance: .seconds(10)) { [weak self] in
            guard let self, self.settings.isEnabled else { return }
            self.check()
            self.scheduleTick()
        }
    }
}
