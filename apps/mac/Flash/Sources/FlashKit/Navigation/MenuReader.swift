import AppKit
import FlashCore
import Foundation

/// One listed menu item stored in the active Search Menu Items session table.
public struct ListedMenuEntry: Sendable {
    public let token: String
    public let handle: MenuHandle
    public let pid: pid_t
    public let title: String

    public init(token: String, handle: MenuHandle, pid: pid_t, title: String) {
        self.token = token
        self.handle = handle
        self.pid = pid
        self.title = title
    }
}

/// Per-scope-session token table mapping opaque `m<n>` tokens to AX menu item handles.
public struct MenuSessionTable: Sendable {
    private var byToken: [String: ListedMenuEntry] = [:]
    private var nextCounter: UInt64 = 1

    public init() {}

    public var count: Int { byToken.count }

    public func entry(for token: String) -> ListedMenuEntry? {
        byToken[token]
    }

    public mutating func allocateToken() -> String {
        let token = "m\(nextCounter)"
        nextCounter &+= 1
        return token
    }

    public mutating func store(_ entries: [ListedMenuEntry]) {
        byToken.removeAll(keepingCapacity: true)
        for entry in entries {
            byToken[entry.token] = entry
        }
    }
}

/// Outcome of one Search Menu Items walk.
public struct MenuReadSummary: Equatable, Sendable {
    public let itemsRead: Int
    public let menusRead: Int
    public let cutCount: Int
    public let feedCount: Int
    public let firstFeedMs: Int
    public let readMs: Int
    public let timedOut: Bool
}

/// Walks the frontmost app's menu bar off the main thread through `MenuAccess` and feeds
/// cumulative snapshots into the core while the Search Menu Items scope is open.
@MainActor
public final class MenuReader {
    /// Whole-walk deadline so a hung or huge app gives what was read instead of stalling.
    public nonisolated static let readDeadline: Duration = .seconds(3)
    /// Minimum interval between cumulative feeds while walking top-level menus.
    public nonisolated static let feedInterval: Duration = .milliseconds(50)
    /// Maximum menu item records accepted in one feed (`MAX_MENU_ITEMS`).
    public nonisolated static let maxItems: Int = 4096
    /// Maximum menu nesting depth (menu bar plus five nested submenus, `MAX_MENU_DEPTH`).
    public nonisolated static let maxDepth: Int = 6
    /// Maximum UTF-8 bytes per menu item title (`MAX_APP_STRING_BYTES`).
    public nonisolated static let maxTitleBytes: Int = 4096
    /// Maximum UTF-8 bytes per formatted shortcut (`MAX_MENU_SHORTCUT`).
    public nonisolated static let maxShortcutBytes: Int = 64

    public let session: NavigationSession<MenuSessionTable>
    private let access: MenuAccess
    private let feedFn: @Sendable (String, [MenuItemRecord]) throws(FlashError) -> Void
    private let recordMode: Bool
    private let targetFileURL: URL?
    private let log: LogSink
    private let timingLine: (@Sendable (String) -> Void)?
    private let queue: DispatchQueue
    private let now: @Sendable () -> ContinuousClock.Instant

    /// True while a menu walk is currently in flight.
    public private(set) var isReading = false
    /// Called on main when a walk starts or finishes so the launcher updates its empty state.
    public var onReadStateChanged: (@MainActor (_ isReading: Bool, _ summary: MenuReadSummary?) -> Void)?
    /// Called on main when a walk times out before finishing every menu.
    public var onStatus: (@MainActor (String) -> Void)?

    public init(
        session: NavigationSession<MenuSessionTable> = NavigationSession(makeEmpty: { MenuSessionTable() }),
        access: MenuAccess = SystemMenuAccess(),
        feed: @escaping @Sendable (String, [MenuItemRecord]) throws(FlashError) -> Void,
        recordMode: Bool = false,
        targetFileURL: URL? = nil,
        log: LogSink,
        timingLine: (@Sendable (String) -> Void)? = nil,
        queue: DispatchQueue = SystemWindowAccess.sharedQueue,
        now: @escaping @Sendable () -> ContinuousClock.Instant = { ContinuousClock.now }
    ) {
        self.session = session
        self.access = access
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

    /// Opens a fresh session and starts walking `pid`'s menu bar.
    public func enterAndRead(pid: pid_t, iconKey: String) {
        let generation = session.open()
        let target = recordMode ? targetFileURL.flatMap(WindowRecordTarget.load(from:)) : nil
        if recordMode && (target == nil || target?.pid != pid) {
            isReading = false
            timingLine?("menu_items read skipped")
            log.write(.info, "menu_items read skipped")
            onReadStateChanged?(
                false,
                MenuReadSummary(
                    itemsRead: 0, menusRead: 0, cutCount: 0, feedCount: 0, firstFeedMs: 0, readMs: 0, timedOut: false
                )
            )
            return
        }
        isReading = true
        onReadStateChanged?(true, nil)

        let ctx = WalkContext(
            generation: generation,
            pid: pid,
            iconKey: iconKey,
            target: target,
            session: session,
            access: access,
            feedFn: feedFn,
            log: log,
            timingLine: timingLine,
            now: now
        )
        queue.async { [weak self] in
            let summary = MenuReader.runWalk(ctx)
            Task { @MainActor [weak self] in
                guard let self else { return }
                if !self.session.shouldStop(generation: generation) {
                    self.isReading = false
                    self.onReadStateChanged?(false, summary)
                    if let summary, summary.timedOut {
                        self.onStatus?("Some menus took too long to read")
                    }
                }
            }
        }
    }

    /// Closes the session, cancels any running walk, drops the token table, and sends an empty feed.
    public func leave() {
        isReading = false
        let feedFn = self.feedFn
        session.close {
            try? feedFn("", [])
        }
    }

    private struct WalkContext: Sendable {
        let generation: UInt64
        let pid: pid_t
        let iconKey: String
        let target: WindowRecordTarget?
        let session: NavigationSession<MenuSessionTable>
        let access: MenuAccess
        let feedFn: @Sendable (String, [MenuItemRecord]) throws(FlashError) -> Void
        let log: LogSink
        let timingLine: (@Sendable (String) -> Void)?
        let now: @Sendable () -> ContinuousClock.Instant
    }

    private struct WalkState {
        var records: [MenuItemRecord] = []
        var entries: [ListedMenuEntry] = []
        var nextToken: UInt64 = 1
        var menusRead: Int = 0
        var cutCount: Int = 0
        var feedCount: Int = 0
        var firstFeedMs: Int?
        var lastFeedAt: ContinuousClock.Instant?
        var lastFedCount: Int = -1
        var timedOut: Bool = false

        mutating func allocToken() -> String {
            let token = "m\(nextToken)"
            nextToken &+= 1
            return token
        }
    }

    private nonisolated static func runWalk(_ ctx: WalkContext) -> MenuReadSummary? {
        let start = ctx.now()
        let timeout = SystemWindowAccess.listReadTimeoutSeconds
        if let target = ctx.target {
            let title = ctx.access.focusedWindowTitle(of: ctx.pid, timeout: timeout)
            guard let title, target.matches(pid: ctx.pid, title: title) else {
                ctx.timingLine?("menu_items read skipped")
                ctx.log.write(.info, "menu_items read skipped")
                return MenuReadSummary(
                    itemsRead: 0, menusRead: 0, cutCount: 0, feedCount: 0, firstFeedMs: 0, readMs: 0, timedOut: false
                )
            }
        }
        guard !ctx.session.shouldStop(generation: ctx.generation) else { return nil }

        let barItems = ctx.access.menuBarItems(of: ctx.pid, timeout: timeout)
        // Skip index 0 (the Apple menu): Flash handles system commands directly through its own
        // commands and recording runner.
        let appBarItems = barItems.count > 1 ? Array(barItems.dropFirst()) : []
        var state = WalkState()

        for barItem in appBarItems {
            if ctx.session.shouldStop(generation: ctx.generation) {
                return nil
            }
            if ctx.now() - start >= readDeadline {
                state.timedOut = true
                break
            }
            if state.records.count >= maxItems {
                state.cutCount += 1
                continue
            }
            guard let info = ctx.access.readMenuBarItem(barItem, timeout: timeout) else {
                continue
            }
            let title = WindowOrder.truncateUTF8(info.title, maxBytes: maxTitleBytes)
            guard !title.isEmpty else { continue }
            let parentIdx = UInt32(state.records.count)
            let token = state.allocToken()
            state.records.append(MenuItemRecord(token: token, title: title, flags: [.submenu]))
            state.menusRead += 1

            if let menu = info.menu {
                walkMenu(
                    menu,
                    parentIndex: parentIdx,
                    depth: 2,
                    ctx: ctx,
                    start: start,
                    timeout: timeout,
                    state: &state
                )
            }
            if ctx.session.shouldStop(generation: ctx.generation) {
                return nil
            }
            let nowInstant = ctx.now()
            let intervalPassed = state.lastFeedAt.map { nowInstant - $0 >= feedInterval } ?? true
            if intervalPassed && state.records.count != state.lastFedCount {
                if !commitCumulative(ctx: ctx, start: start, state: &state) {
                    return nil
                }
            }
        }

        if state.records.count != state.lastFedCount || state.feedCount == 0 {
            if !commitCumulative(ctx: ctx, start: start, state: &state) {
                return nil
            }
        }

        let readMs = elapsedMs(since: start, now: ctx.now())
        let firstMs = state.firstFeedMs ?? readMs
        ctx.log.write(
            .info,
            "menu_items read items=\(state.records.count) menus=\(state.menusRead) cut=\(state.cutCount) first_feed_ms=\(firstMs) read_ms=\(readMs)"
        )
        ctx.timingLine?(
            "scope_entry menu_items first_feed_ms=\(firstMs) read_ms=\(readMs) items=\(state.records.count)"
        )
        return MenuReadSummary(
            itemsRead: state.records.count,
            menusRead: state.menusRead,
            cutCount: state.cutCount,
            feedCount: state.feedCount,
            firstFeedMs: firstMs,
            readMs: readMs,
            timedOut: state.timedOut
        )
    }

    private nonisolated static func walkMenu(
        _ menu: MenuHandle,
        parentIndex: UInt32,
        depth: Int,
        ctx: WalkContext,
        start: ContinuousClock.Instant,
        timeout: Float,
        state: inout WalkState
    ) {
        let children = ctx.access.menuChildren(of: menu, timeout: timeout)
        for child in children {
            if ctx.session.shouldStop(generation: ctx.generation) {
                return
            }
            if ctx.now() - start >= readDeadline {
                state.timedOut = true
                return
            }
            if state.records.count >= maxItems {
                state.cutCount += 1
                continue
            }
            guard let attrs = ctx.access.readMenuItem(child, timeout: timeout) else {
                continue
            }
            let title = WindowOrder.truncateUTF8(attrs.title, maxBytes: maxTitleBytes)
            guard !title.isEmpty else { continue }

            if let submenu = attrs.submenu {
                if depth >= maxDepth {
                    state.cutCount += 1
                    continue
                }
                let subIdx = UInt32(state.records.count)
                let token = state.allocToken()
                state.records.append(
                    MenuItemRecord(token: token, title: title, parent: parentIndex, flags: [.submenu])
                )
                walkMenu(
                    submenu,
                    parentIndex: subIdx,
                    depth: depth + 1,
                    ctx: ctx,
                    start: start,
                    timeout: timeout,
                    state: &state
                )
            } else {
                var flags: MenuItemFlags = []
                if !attrs.isEnabled {
                    flags.insert(.disabled)
                }
                if let mark = attrs.markChar, !mark.isEmpty {
                    flags.insert(.checked)
                }
                let shortcut = WindowOrder.truncateUTF8(
                    MenuShortcutText.format(
                        cmdChar: attrs.cmdChar,
                        glyph: attrs.cmdGlyph,
                        modifiers: attrs.cmdModifiers
                    ),
                    maxBytes: maxShortcutBytes
                )
                let token = state.allocToken()
                state.records.append(
                    MenuItemRecord(
                        token: token,
                        title: title,
                        shortcut: shortcut,
                        parent: parentIndex,
                        flags: flags
                    )
                )
                state.entries.append(ListedMenuEntry(token: token, handle: child, pid: ctx.pid, title: title))
            }
        }
    }

    private nonisolated static func commitCumulative(
        ctx: WalkContext,
        start: ContinuousClock.Instant,
        state: inout WalkState
    ) -> Bool {
        let records = state.records
        let entries = state.entries
        let iconKey = ctx.iconKey
        let committed = ctx.session.commitFeed(
            generation: ctx.generation,
            update: { table in
                table.store(entries)
            },
            feed: { _ in
                try? ctx.feedFn(iconKey, records)
            }
        )
        guard committed else { return false }
        let nowInstant = ctx.now()
        state.feedCount += 1
        state.lastFeedAt = nowInstant
        state.lastFedCount = records.count
        if state.firstFeedMs == nil {
            state.firstFeedMs = elapsedMs(since: start, now: nowInstant)
        }
        return true
    }

    private nonisolated static func elapsedMs(
        since start: ContinuousClock.Instant,
        now: ContinuousClock.Instant
    ) -> Int {
        WindowMover.elapsedMilliseconds(since: start, to: now)
    }
}
