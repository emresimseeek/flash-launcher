import AppKit
import FlashCore
import Foundation

/// Outcome of one Switch Windows list read.
public struct WindowReadSummary: Equatable, Sendable {
    public let appsRead: Int
    public let windowsFound: Int
    public let appsSkipped: Int
    public let feedCount: Int
    public let firstFeedMs: Int
    public let readMs: Int
}

/// Reads open windows of regular apps off the main thread through `WindowAccess` and feeds them
/// into the core while the Switch Windows scope is open.
@MainActor
public final class WindowList {
    /// Whole-read deadline so a hung app is skipped instead of stalling the scope.
    public nonisolated static let readDeadline: Duration = .seconds(2)
    /// Time after which partial results are fed so rows appear promptly even if a later app hangs.
    public nonisolated static let firstFeedAfter: Duration = .milliseconds(100)
    /// Maximum UTF-8 bytes per window title accepted by the core (`MAX_APP_STRING_BYTES`).
    public nonisolated static let maxTitleBytes: Int = 4096
    /// Maximum open window records accepted in one feed.
    public nonisolated static let maxRecords: Int = 512

    public let session: NavigationSession<WindowSessionTable>
    private let access: WindowAccess
    private let runningApps: RunningApps
    private let orderProvider: OnScreenOrderProvider
    private let screensProvider: @MainActor () -> [WindowScreen]
    private let feedFn: @Sendable ([OpenWindowRecord]) throws(FlashError) -> Void
    private let recordMode: Bool
    private let targetFileURL: URL?
    private let log: LogSink
    private let timingLine: (@Sendable (String) -> Void)?
    private let queue: DispatchQueue
    private let now: @Sendable () -> ContinuousClock.Instant

    /// True while a list read is currently in flight.
    public private(set) var isReading = false
    /// Called on main when a read starts or finishes so the launcher updates its empty state.
    public var onReadStateChanged: (@MainActor (_ isReading: Bool, _ summary: WindowReadSummary?) -> Void)?
    /// Called on main when some apps did not answer before the deadline.
    public var onStatus: (@MainActor (String) -> Void)?

    public init(
        session: NavigationSession<WindowSessionTable> = NavigationSession(makeEmpty: { WindowSessionTable() }),
        access: WindowAccess = SystemWindowAccess(),
        runningApps: RunningApps = SystemRunningApps(),
        orderProvider: OnScreenOrderProvider = SystemOnScreenOrderProvider(),
        screens: @escaping @MainActor () -> [WindowScreen] = {
            ScreenCoordinates.flipToAX(screens: NSScreen.screens.map { ($0.frame, $0.visibleFrame) })
        },
        feed: @escaping @Sendable ([OpenWindowRecord]) throws(FlashError) -> Void,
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
        self.orderProvider = orderProvider
        self.screensProvider = screens
        self.feedFn = feed
        self.recordMode = recordMode
        self.targetFileURL = targetFileURL
        self.log = log
        self.timingLine = timingLine
        self.queue = queue
        self.now = now
    }

    /// True when the process currently holds the Accessibility grant.
    public func isTrusted() -> Bool {
        access.isTrusted()
    }

    /// Opens a fresh session and starts reading open windows ordered relative to `frontPID`.
    public func enterAndRead(frontPID: pid_t) {
        let generation = session.open()
        startRead(generation: generation, frontPID: frontPID)
    }

    /// Starts a re-read inside the open session, keeping existing tokens stable.
    public func reRead(frontPID: pid_t) {
        guard let generation = session.beginReRead() else { return }
        startRead(generation: generation, frontPID: frontPID)
    }

    /// Closes the session, cancels any running read, drops the token table, and sends an empty feed.
    public func leave() {
        isReading = false
        let feedFn = self.feedFn
        session.close {
            try? feedFn([])
        }
    }

    private func startRead(generation: UInt64, frontPID: pid_t) {
        let target = recordMode ? targetFileURL.flatMap(WindowRecordTarget.load(from:)) : nil
        if recordMode && target == nil {
            isReading = false
            timingLine?("open_windows read skipped")
            log.write(.info, "open_windows read skipped")
            onReadStateChanged?(
                false,
                WindowReadSummary(appsRead: 0, windowsFound: 0, appsSkipped: 0, feedCount: 0, firstFeedMs: 0, readMs: 0)
            )
            return
        }
        let ownPID = runningApps.currentProcessIdentifier
        var apps: [RunningAppSnapshot] = []
        for app in runningApps.allRunning() {
            guard app.isRegular, !app.isTerminated, app.processIdentifier != ownPID else { continue }
            if let target, app.processIdentifier != target.pid { continue }
            let name = app.localizedName ?? app.bundleIdentifier ?? "App"
            apps.append(
                RunningAppSnapshot(
                    pid: app.processIdentifier,
                    bundleID: app.bundleIdentifier ?? "",
                    localizedName: name,
                    bundleURL: app.bundleURL,
                    isHidden: app.isHidden
                )
            )
        }
        let screens = screensProvider()
        isReading = true
        onReadStateChanged?(true, nil)

        let ctx = ReadContext(
            generation: generation,
            frontPID: frontPID,
            apps: apps,
            screens: screens,
            target: target,
            session: session,
            access: access,
            orderProvider: orderProvider,
            feedFn: feedFn,
            log: log,
            timingLine: timingLine,
            now: now
        )
        queue.async { [weak self] in
            let summary = Self.executeRead(ctx)
            Task { @MainActor [weak self] in
                guard let self else { return }
                guard !self.session.shouldStop(generation: generation) else { return }
                self.isReading = false
                self.onReadStateChanged?(false, summary)
                if summary.appsSkipped > 0 {
                    self.onStatus?("Some apps did not answer")
                }
            }
        }
    }

    private struct ReadContext: Sendable {
        let generation: UInt64
        let frontPID: pid_t
        let apps: [RunningAppSnapshot]
        let screens: [WindowScreen]
        let target: WindowRecordTarget?
        let session: NavigationSession<WindowSessionTable>
        let access: WindowAccess
        let orderProvider: OnScreenOrderProvider
        let feedFn: @Sendable ([OpenWindowRecord]) throws(FlashError) -> Void
        let log: LogSink
        let timingLine: (@Sendable (String) -> Void)?
        let now: @Sendable () -> ContinuousClock.Instant
    }

    private nonisolated static func executeRead(_ ctx: ReadContext) -> WindowReadSummary {
        let start = ctx.now()
        let onScreen = ctx.orderProvider.onScreenPIDs()
        let ordered = WindowOrder.rank(apps: ctx.apps, onScreenPIDs: onScreen, frontPID: ctx.frontPID)
        var collected: [(RunningAppSnapshot, ListedWindow)] = []
        var appsRead = 0
        var appsSkipped = 0
        var feedCount = 0
        var firstFeedMs: Int?

        for (index, app) in ordered.enumerated() {
            if ctx.session.shouldStop(generation: ctx.generation) {
                return WindowReadSummary(
                    appsRead: appsRead, windowsFound: collected.count, appsSkipped: appsSkipped,
                    feedCount: feedCount, firstFeedMs: firstFeedMs ?? 0, readMs: elapsedMs(since: start, now: ctx.now())
                )
            }
            let elapsed = start.duration(to: ctx.now())
            if elapsed >= readDeadline {
                appsSkipped += ordered.count - index
                break
            }
            switch ctx.access.listWindows(of: app.pid, timeout: SystemWindowAccess.listReadTimeoutSeconds) {
            case .success(let windows):
                appsRead += 1
                let filtered = filterAndOrder(windows: windows, app: app, target: ctx.target)
                for win in filtered where collected.count < maxRecords {
                    collected.append((app, win))
                }
            case .failure:
                appsSkipped += 1
            }
            if feedCount == 0, !collected.isEmpty, start.duration(to: ctx.now()) >= firstFeedAfter {
                if pushFeed(collected: collected, screens: ctx.screens, ctx: ctx) {
                    feedCount += 1
                    firstFeedMs = elapsedMs(since: start, now: ctx.now())
                }
            }
        }

        if !ctx.session.shouldStop(generation: ctx.generation) {
            if pushFeed(collected: collected, screens: ctx.screens, ctx: ctx) {
                feedCount += 1
                if firstFeedMs == nil {
                    firstFeedMs = elapsedMs(since: start, now: ctx.now())
                }
            }
        }
        let readMs = elapsedMs(since: start, now: ctx.now())
        let firstMs = firstFeedMs ?? readMs
        ctx.log.write(
            .info,
            "open_windows read apps=\(appsRead) windows=\(collected.count) skipped=\(appsSkipped) fed=\(feedCount) read_ms=\(readMs)"
        )
        ctx.timingLine?(
            "scope_entry open_windows first_feed_ms=\(firstMs) read_ms=\(readMs) windows=\(collected.count) apps=\(appsRead)"
        )
        return WindowReadSummary(
            appsRead: appsRead,
            windowsFound: collected.count,
            appsSkipped: appsSkipped,
            feedCount: feedCount,
            firstFeedMs: firstMs,
            readMs: readMs
        )
    }

    private nonisolated static func filterAndOrder(
        windows: [ListedWindow],
        app: RunningAppSnapshot,
        target: WindowRecordTarget?
    ) -> [ListedWindow] {
        var normal: [ListedWindow] = []
        var minimized: [ListedWindow] = []
        for win in windows {
            if let target, !target.matches(pid: app.pid, title: win.title) {
                continue
            }
            if win.isMinimized {
                minimized.append(win)
            } else {
                normal.append(win)
            }
        }
        return normal + minimized
    }

    private nonisolated static func pushFeed(
        collected: [(RunningAppSnapshot, ListedWindow)],
        screens: [WindowScreen],
        ctx: ReadContext
    ) -> Bool {
        var builtRecords: [OpenWindowRecord] = []
        return ctx.session.commitFeed(
            generation: ctx.generation,
            update: { table in
                var entries: [ListedWindowEntry] = []
                entries.reserveCapacity(collected.count)
                builtRecords.reserveCapacity(collected.count)
                var seenTokens: Set<String> = []
                for (app, win) in collected {
                    let token = table.assignToken(for: win.handle)
                    guard seenTokens.insert(token).inserted else { continue }
                    let isFullScreen =
                        win.frame.map {
                            ScreenCoordinates.isFullScreen(window: $0, screens: screens)
                        } ?? false
                    var flags: OpenWindowFlags = []
                    if win.isMinimized { flags.insert(.minimized) }
                    if app.isHidden { flags.insert(.appHidden) }
                    if win.canMinimize { flags.insert(.canMinimize) }
                    if win.canClose { flags.insert(.canClose) }
                    if win.canFullScreen { flags.insert(.canFullScreen) }
                    if !app.isHidden { flags.insert(.canHideApp) }
                    if isFullScreen { flags.insert(.fullScreen) }

                    entries.append(
                        ListedWindowEntry(
                            token: token,
                            handle: win.handle,
                            pid: app.pid,
                            appName: app.localizedName,
                            bundleID: app.bundleID,
                            bundleURL: app.bundleURL,
                            isMinimized: win.isMinimized,
                            isFullScreen: isFullScreen
                        )
                    )
                    builtRecords.append(
                        OpenWindowRecord(
                            token: token,
                            title: WindowOrder.truncateUTF8(win.title, maxBytes: maxTitleBytes),
                            appName: WindowOrder.truncateUTF8(app.localizedName, maxBytes: maxTitleBytes),
                            iconKey: WindowOrder.truncateUTF8(app.bundleID, maxBytes: maxTitleBytes),
                            flags: flags
                        )
                    )
                }
                table.replace(with: entries)
            },
            feed: { _ in
                try? ctx.feedFn(builtRecords)
            }
        )
    }

    private nonisolated static func elapsedMs(
        since start: ContinuousClock.Instant,
        now: ContinuousClock.Instant
    ) -> Int {
        WindowMover.elapsedMilliseconds(since: start, to: now)
    }
}
