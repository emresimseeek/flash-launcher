import AppKit
import FlashCore
import FlashTestSupport
import Foundation
import Synchronization
import Testing

@testable import FlashKit

private final class FakeMenuAccess: MenuAccess, @unchecked Sendable {
    var trusted = true
    var focusedTitleByPID: [pid_t: String] = [:]
    var barItemsByPID: [pid_t: [MenuHandle]] = [:]
    var barInfoByID: [UInt64: MenuBarItemInfo] = [:]
    var menuChildrenByID: [UInt64: [MenuHandle]] = [:]
    var itemAttrsByID: [UInt64: MenuItemAttributes] = [:]
    var enabledResults: [UInt64: Result<Bool, MenuActionError>] = [:]
    var pressResults: [UInt64: Result<MenuPressOutcome, MenuActionError>] = [:]
    var onReadBarItem: (@Sendable (UInt64) -> Void)?
    var onReadMenuItem: (@Sendable (UInt64) -> Void)?
    var onIsMenuItemEnabled: (@Sendable (UInt64) -> Void)?

    private let callsLock = Mutex<[String]>([])
    private let readItemCountLock = Mutex<Int>(0)

    var calls: [String] { callsLock.withLock { $0 } }
    var readItemCount: Int { readItemCountLock.withLock { $0 } }

    private func record(_ call: String) {
        callsLock.withLock { $0.append(call) }
    }

    func isTrusted() -> Bool { trusted }

    func focusedWindowTitle(of pid: pid_t, timeout: Float) -> String? {
        record("focused:\(pid)")
        return focusedTitleByPID[pid]
    }

    func menuBarItems(of pid: pid_t, timeout: Float) -> [MenuHandle] {
        record("bar:\(pid)")
        return barItemsByPID[pid] ?? []
    }

    func readMenuBarItem(_ item: MenuHandle, timeout: Float) -> MenuBarItemInfo? {
        record("barItem:\(item.fakeID)")
        onReadBarItem?(item.fakeID)
        return barInfoByID[item.fakeID]
    }

    func menuChildren(of menu: MenuHandle, timeout: Float) -> [MenuHandle] {
        record("children:\(menu.fakeID)")
        return menuChildrenByID[menu.fakeID] ?? []
    }

    func readMenuItem(_ item: MenuHandle, timeout: Float) -> MenuItemAttributes? {
        record("item:\(item.fakeID)")
        readItemCountLock.withLock { $0 += 1 }
        onReadMenuItem?(item.fakeID)
        return itemAttrsByID[item.fakeID]
    }

    func isMenuItemEnabled(_ item: MenuHandle, timeout: Float) -> Result<Bool, MenuActionError> {
        record("enabled:\(item.fakeID)")
        onIsMenuItemEnabled?(item.fakeID)
        return enabledResults[item.fakeID] ?? .success(true)
    }

    func pressMenuItem(_ item: MenuHandle, timeout: Float) -> Result<MenuPressOutcome, MenuActionError> {
        record("press:\(item.fakeID)")
        return pressResults[item.fakeID] ?? .success(.pressed)
    }
}

@MainActor
private final class MenuFakeApp: RunningAppHandle {
    let processIdentifier: pid_t
    let bundleIdentifier: String?
    let localizedName: String?
    let bundleURL: URL? = nil
    let isRegular: Bool = true
    let isHidden: Bool = false
    var isTerminated: Bool

    init(pid: pid_t, bundleID: String?, name: String?, terminated: Bool = false) {
        self.processIdentifier = pid
        self.bundleIdentifier = bundleID
        self.localizedName = name
        self.isTerminated = terminated
    }

    @discardableResult func terminate() -> Bool { false }
    @discardableResult func forceTerminate() -> Bool { false }
    @discardableResult func hide() -> Bool { false }
    @discardableResult func unhide() -> Bool { false }
    @discardableResult func activate() -> Bool { false }
    func observeTerminated(_ onTerminated: @escaping @MainActor () -> Void) -> AnyObject? { nil }
}

@MainActor
private final class MenuFakeRunningApps: RunningApps {
    var apps: [MenuFakeApp]
    var currentProcessIdentifier: pid_t = 999

    init(_ apps: [MenuFakeApp]) {
        self.apps = apps
    }

    func instances(of bundleID: String) -> [any RunningAppHandle] {
        apps.filter { $0.bundleIdentifier == bundleID }
    }

    func instance(for pid: pid_t) -> (any RunningAppHandle)? {
        apps.first { $0.processIdentifier == pid }
    }

    func allRunning() -> [any RunningAppHandle] { apps }
}

@Suite(.serialized)
@MainActor
struct MenuItemsTests {
    @Test func shortcutTextSpellsModifiersAndGlyphs() {
        #expect(MenuShortcutText.format(cmdChar: "n", glyph: nil, modifiers: 0) == "\u{2318}N")
        #expect(
            MenuShortcutText.format(cmdChar: "n", glyph: nil, modifiers: MenuShortcutText.modifierShift)
                == "\u{21E7}\u{2318}N"
        )
        #expect(
            MenuShortcutText.format(cmdChar: "w", glyph: nil, modifiers: MenuShortcutText.modifierOption)
                == "\u{2325}\u{2318}W"
        )
        #expect(
            MenuShortcutText.format(cmdChar: "f", glyph: nil, modifiers: MenuShortcutText.modifierControl)
                == "\u{2303}\u{2318}F"
        )
        #expect(MenuShortcutText.format(cmdChar: nil, glyph: 0x0B, modifiers: 0) == "\u{2318}\u{21A9}")
        #expect(MenuShortcutText.format(cmdChar: nil, glyph: 0x17, modifiers: 0) == "\u{2318}\u{232B}")
        #expect(
            MenuShortcutText.format(cmdChar: nil, glyph: 0x02, modifiers: MenuShortcutText.modifierNoCommand)
                == "\u{21E5}"
        )
        #expect(
            MenuShortcutText.format(cmdChar: nil, glyph: 0x62, modifiers: MenuShortcutText.modifierNoCommand)
                == "\u{21DE}"
        )
        let allMods =
            MenuShortcutText.modifierControl | MenuShortcutText.modifierOption | MenuShortcutText.modifierShift
        #expect(
            MenuShortcutText.format(cmdChar: nil, glyph: 0x7A, modifiers: allMods)
                == "\u{2303}\u{2325}\u{21E7}\u{2318}F12"
        )
        #expect(
            MenuShortcutText.format(cmdChar: nil, glyph: 0x87, modifiers: MenuShortcutText.modifierNoCommand) == "F13"
        )
        #expect(
            MenuShortcutText.format(cmdChar: nil, glyph: 0x8F, modifiers: MenuShortcutText.modifierNoCommand) == "F16"
        )
        #expect(
            MenuShortcutText.format(cmdChar: nil, glyph: 0x6F, modifiers: MenuShortcutText.modifierNoCommand) == "F1"
        )
        #expect(
            MenuShortcutText.format(cmdChar: nil, glyph: 0x66, modifiers: MenuShortcutText.modifierNoCommand)
                == "\u{2196}"
        )
        #expect(
            MenuShortcutText.format(cmdChar: nil, glyph: 0x6C, modifiers: MenuShortcutText.modifierNoCommand) == ""
        )
        #expect(MenuShortcutText.format(cmdChar: nil, glyph: nil, modifiers: 0) == "")
    }

    @Test func theAppleMenuIsNeverReadAndSeparatorsAreSkippedAndOneRoundTripPerItem() async {
        let access = FakeMenuAccess()
        let pid: pid_t = 42
        access.barItemsByPID[pid] = [
            MenuHandle(element: nil, fakeID: 1, pid: pid),  // Apple menu
            MenuHandle(element: nil, fakeID: 2, pid: pid),  // Edit menu
        ]
        access.barInfoByID[1] = MenuBarItemInfo(title: "Apple", menu: MenuHandle(element: nil, fakeID: 10, pid: pid))
        access.barInfoByID[2] = MenuBarItemInfo(title: "Edit", menu: MenuHandle(element: nil, fakeID: 20, pid: pid))
        access.menuChildrenByID[20] = [
            MenuHandle(element: nil, fakeID: 21, pid: pid),
            MenuHandle(element: nil, fakeID: 22, pid: pid),
        ]
        access.itemAttrsByID[21] = MenuItemAttributes(title: "")  // separator
        access.itemAttrsByID[22] = MenuItemAttributes(title: "Select All", cmdChar: "a", cmdModifiers: 0)

        let fed = Mutex<[(String, [MenuItemRecord])]>([])
        let reader = MenuReader(
            access: access,
            feed: { icon, records in
                fed.withLock { $0.append((icon, records)) }
            },
            log: RecordingLogSink(),
            queue: DispatchQueue(label: "test.menu.walk")
        )
        var summary: MenuReadSummary?
        reader.onReadStateChanged = { reading, got in
            if !reading { summary = got }
        }

        reader.enterAndRead(pid: pid, iconKey: "com.apple.TextEdit")
        #expect(await eventually { summary != nil })

        #expect(!access.calls.contains("barItem:1"))
        #expect(access.readItemCount == 2)
        let batches = fed.withLock { $0 }
        #expect(batches.count == 1)
        #expect(batches[0].0 == "com.apple.TextEdit")
        #expect(batches[0].1.count == 2)
        #expect(batches[0].1[0].title == "Edit")
        #expect(batches[0].1[0].flags == [.submenu])
        #expect(batches[0].1[1].title == "Select All")
        #expect(batches[0].1[1].shortcut == "\u{2318}A")
        #expect(batches[0].1[1].parent == 0)
    }

    @Test func submenusRecurseToTheDepthCapAndItemCapCounts() async {
        let access = FakeMenuAccess()
        let pid: pid_t = 42
        access.barItemsByPID[pid] = [
            MenuHandle(element: nil, fakeID: 1, pid: pid),
            MenuHandle(element: nil, fakeID: 2, pid: pid),
        ]
        access.barInfoByID[2] = MenuBarItemInfo(title: "Level1", menu: MenuHandle(element: nil, fakeID: 100, pid: pid))
        // Chain Level1 -> Level2 -> Level3 -> Level4 -> Level5 -> Level6 -> Level7 (Level6 submenu is at depth 6, so it is cut).
        for depth in 2...6 {
            let menuID = UInt64(98 + depth)
            let itemID = UInt64(200 + depth)
            let nextMenuID = UInt64(99 + depth)
            access.menuChildrenByID[menuID] = [MenuHandle(element: nil, fakeID: itemID, pid: pid)]
            access.itemAttrsByID[itemID] = MenuItemAttributes(
                title: "Level\(depth)",
                submenu: MenuHandle(element: nil, fakeID: nextMenuID, pid: pid)
            )
        }
        access.menuChildrenByID[105] = [MenuHandle(element: nil, fakeID: 300, pid: pid)]
        access.itemAttrsByID[300] = MenuItemAttributes(title: "Leaf7")

        let fed = Mutex<[MenuItemRecord]>([])
        let reader = MenuReader(
            access: access,
            feed: { _, records in fed.withLock { $0 = records } },
            log: RecordingLogSink(),
            queue: DispatchQueue(label: "test.menu.depth")
        )
        var summary: MenuReadSummary?
        reader.onReadStateChanged = { reading, got in
            if !reading { summary = got }
        }
        reader.enterAndRead(pid: pid, iconKey: "")
        #expect(await eventually { summary != nil })
        #expect(summary?.cutCount == 1)
        let titles = fed.withLock { $0.map(\.title) }
        #expect(titles == ["Level1", "Level2", "Level3", "Level4", "Level5"])
    }

    @Test func feedsAreCumulativeAndSpacedByTheIntervalAndHungAppStopsAtDeadline() async {
        let access = FakeMenuAccess()
        let pid: pid_t = 42
        access.barItemsByPID[pid] = [
            MenuHandle(element: nil, fakeID: 1, pid: pid),
            MenuHandle(element: nil, fakeID: 2, pid: pid),
            MenuHandle(element: nil, fakeID: 3, pid: pid),
            MenuHandle(element: nil, fakeID: 4, pid: pid),
        ]
        for id: UInt64 in 2...4 {
            access.barInfoByID[id] = MenuBarItemInfo(
                title: "Menu\(id)",
                menu: MenuHandle(element: nil, fakeID: id * 10, pid: pid)
            )
            access.menuChildrenByID[id * 10] = [MenuHandle(element: nil, fakeID: id * 100, pid: pid)]
            access.itemAttrsByID[id * 100] = MenuItemAttributes(title: "Item\(id)")
        }

        let clock = Mutex<ContinuousClock.Instant>(ContinuousClock.now)
        access.onReadBarItem = { id in
            clock.withLock { cur in
                if id == 2 {
                    cur = cur.advanced(by: .milliseconds(60))
                } else if id == 3 {
                    cur = cur.advanced(by: .seconds(4))
                }
            }
        }
        let batches = Mutex<[[MenuItemRecord]]>([])
        let reader = MenuReader(
            access: access,
            feed: { _, records in batches.withLock { $0.append(records) } },
            log: RecordingLogSink(),
            queue: DispatchQueue(label: "test.menu.deadline"),
            now: { clock.withLock { $0 } }
        )
        var summary: MenuReadSummary?
        var status: String?
        reader.onReadStateChanged = { reading, got in
            if !reading { summary = got }
        }
        reader.onStatus = { status = $0 }

        reader.enterAndRead(pid: pid, iconKey: "")
        #expect(await eventually { summary != nil })

        #expect(summary?.timedOut == true)
        #expect(status == "Some menus took too long to read")
        let gotBatches = batches.withLock { $0 }
        #expect(gotBatches.count == 2)
        #expect(gotBatches[0].count == 2)
        #expect(gotBatches[1].count == 3)  // Menu3 header added before deadline cut its children
    }

    @Test func leavingEmptiesFeedAndTableAndDropsLateFeeds() {
        let session = NavigationSession<MenuSessionTable>(makeEmpty: { MenuSessionTable() })
        let fed = Mutex<[[MenuItemRecord]]>([])
        let reader = MenuReader(
            session: session,
            access: FakeMenuAccess(),
            feed: { _, records in fed.withLock { $0.append(records) } },
            log: RecordingLogSink()
        )
        let gen = session.open()
        let entry = ListedMenuEntry(
            token: "m1", handle: MenuHandle(element: nil, fakeID: 1, pid: 10), pid: 10, title: "Copy"
        )
        let rec = MenuItemRecord(token: "m1", title: "Copy")
        #expect(
            session.commitFeed(
                generation: gen,
                update: { $0.store([entry]) },
                feed: { _ in fed.withLock { $0.append([rec]) } }
            )
        )
        #expect(session.readTable { $0.count } == 1)

        reader.leave()
        #expect(session.readTable { $0.count } == 0)
        #expect(fed.withLock { $0.last?.isEmpty } == true)

        let lateCommitted = session.commitFeed(
            generation: gen,
            update: { $0.store([entry]) },
            feed: { _ in fed.withLock { $0.append([rec]) } }
        )
        #expect(!lateCommitted)
        #expect(session.readTable { $0.count } == 0)
    }

    @Test func pressRechecksEnabledAndHidesThenPressesNextTurnAndHandlesCannotComplete() async {
        let session = NavigationSession<MenuSessionTable>(makeEmpty: { MenuSessionTable() })
        let gen = session.open()
        let pid: pid_t = 77
        let entry = ListedMenuEntry(
            token: "m1", handle: MenuHandle(element: nil, fakeID: 5, pid: pid), pid: pid, title: "Select All"
        )
        session.commitFeed(generation: gen, update: { $0.store([entry]) }, feed: { _ in })

        let access = FakeMenuAccess()
        access.enabledResults[5] = .success(false)
        let apps = MenuFakeRunningApps([MenuFakeApp(pid: pid, bundleID: "com.apple.TextEdit", name: "TextEdit")])
        let scheduler = ManualScheduler()
        var hiddenPIDs: [pid_t] = []
        var statuses: [String] = []
        let press = MenuPress(
            session: session,
            access: access,
            runningApps: apps,
            scheduler: scheduler,
            hideHandingOver: { hiddenPIDs.append($0) },
            strategy: { .a },
            log: RecordingLogSink(),
            queue: DispatchQueue(label: "test.menu.press")
        )
        press.onStatus = { statuses.append($0) }

        var doneMsg: String?
        var finished = false
        press.press(token: "m1") { msg in
            doneMsg = msg
            finished = true
        }
        #expect(await eventually { finished })
        #expect(doneMsg == "Select All is not available right now")
        #expect(hiddenPIDs.isEmpty)
        #expect(!access.calls.contains("press:5"))

        // Now enabled, with cannotComplete outcome (treated as sent, never retried).
        access.enabledResults[5] = .success(true)
        access.pressResults[5] = .success(.cannotComplete)
        finished = false
        doneMsg = "sentinel"
        press.press(token: "m1") { msg in
            doneMsg = msg
            finished = true
        }
        #expect(await eventually { !hiddenPIDs.isEmpty })
        #expect(hiddenPIDs == [pid])
        #expect(!access.calls.contains("press:5"))
        scheduler.advance(by: .zero)
        #expect(await eventually { finished })
        #expect(doneMsg == nil)
        #expect(access.calls.filter { $0 == "press:5" }.count == 1)

        // Gone item
        press.press(token: "m999")
        #expect(statuses.last == "That menu item is gone")
    }

    @Test func modeBPressWaitsForHandOverAndTimesOutWhenAppDoesNotActivate() async {
        let session = NavigationSession<MenuSessionTable>(makeEmpty: { MenuSessionTable() })
        let gen = session.open()
        let pid: pid_t = 88
        let entry = ListedMenuEntry(
            token: "m1", handle: MenuHandle(element: nil, fakeID: 9, pid: pid), pid: pid, title: "Find"
        )
        session.commitFeed(generation: gen, update: { $0.store([entry]) }, feed: { _ in })

        let access = FakeMenuAccess()
        let apps = MenuFakeRunningApps([MenuFakeApp(pid: pid, bundleID: "com.apple.TextEdit", name: "TextEdit")])
        let scheduler = ManualScheduler()
        var currentFront: pid_t = 999
        let clock = Mutex<ContinuousClock.Instant>(ContinuousClock.now)
        var hiddenPIDs: [pid_t] = []
        let press = MenuPress(
            session: session,
            access: access,
            runningApps: apps,
            scheduler: scheduler,
            hideHandingOver: { hiddenPIDs.append($0) },
            strategy: { .b },
            frontPID: { currentFront },
            log: RecordingLogSink(),
            queue: DispatchQueue(label: "test.menu.modeb"),
            now: { clock.withLock { $0 } }
        )

        var doneMsg: String?
        var finished = false
        press.press(token: "m1") { msg in
            doneMsg = msg
            finished = true
        }
        #expect(await eventually { hiddenPIDs == [pid] })
        #expect(!access.calls.contains("press:9"))

        // Advance past handover deadline without changing frontmost pid.
        clock.withLock { $0 = $0.advanced(by: WindowMover.frontAppHandoverTimeout + .milliseconds(50)) }
        scheduler.advance(by: MenuPress.handoverPollInterval)
        #expect(finished)
        #expect(doneMsg == "TextEdit did not come to the front")
        #expect(!access.calls.contains("press:9"))

        // Now frontmost pid changes to target pid -> presses.
        finished = false
        doneMsg = "sentinel"
        press.press(token: "m1") { msg in
            doneMsg = msg
            finished = true
        }
        #expect(await eventually { hiddenPIDs.count == 2 })
        currentFront = pid
        scheduler.advance(by: MenuPress.handoverPollInterval)
        #expect(await eventually { finished })
        #expect(doneMsg == nil)
        #expect(access.calls.contains("press:9"))
    }

    @Test func recordModeChecksPidAndFocusedTitleBeforeReadingAndPressing() async throws {
        let scratch = Scratch("menu-record-target")
        let targetURL = scratch.url.appendingPathComponent("target.txt")
        try "55\nAllowed Doc\n".write(to: targetURL, atomically: true, encoding: .utf8)

        let access = FakeMenuAccess()
        access.focusedTitleByPID[55] = "Other Doc"
        access.barItemsByPID[55] = [
            MenuHandle(element: nil, fakeID: 1, pid: 55),
            MenuHandle(element: nil, fakeID: 2, pid: 55),
        ]
        access.barInfoByID[2] = MenuBarItemInfo(title: "Edit", menu: nil)

        let timings = Mutex<[String]>([])
        let reader = MenuReader(
            access: access,
            feed: { _, _ in },
            recordMode: true,
            targetFileURL: targetURL,
            log: RecordingLogSink(),
            timingLine: { line in timings.withLock { $0.append(line) } },
            queue: DispatchQueue(label: "test.menu.record")
        )
        var done = false
        reader.onReadStateChanged = { reading, _ in
            if !reading { done = true }
        }
        reader.enterAndRead(pid: 55, iconKey: "com.apple.TextEdit")
        #expect(await eventually { done })
        #expect(timings.withLock { $0.contains("menu_items read skipped") })
        #expect(!access.calls.contains("bar:55"))

        // Press with wrong focused title is also skipped.
        let session = NavigationSession<MenuSessionTable>(makeEmpty: { MenuSessionTable() })
        let gen = session.open()
        session.commitFeed(
            generation: gen,
            update: {
                $0.store([
                    ListedMenuEntry(
                        token: "m1", handle: MenuHandle(element: nil, fakeID: 10, pid: 55), pid: 55, title: "Copy"
                    )
                ])
            },
            feed: { _ in }
        )
        let press = MenuPress(
            session: session,
            access: access,
            runningApps: MenuFakeRunningApps([MenuFakeApp(pid: 55, bundleID: "com.apple.TextEdit", name: "TextEdit")]),
            scheduler: ManualScheduler(),
            hideHandingOver: { _ in },
            recordMode: true,
            targetFileURL: targetURL,
            log: RecordingLogSink(),
            timingLine: { line in timings.withLock { $0.append(line) } },
            queue: DispatchQueue(label: "test.menu.record.press")
        )
        var pressDone = false
        press.press(token: "m1") { _ in pressDone = true }
        #expect(await eventually { pressDone })
        #expect(timings.withLock { $0.contains("menu_item press skipped") })
        #expect(!access.calls.contains("press:10"))
    }

    @Test func pressAbortsIfSessionClosesInFlightAndIgnoresDoublePress() async {
        let session = NavigationSession<MenuSessionTable>(makeEmpty: { MenuSessionTable() })
        let pid: pid_t = 91
        let entry = ListedMenuEntry(
            token: "m1", handle: MenuHandle(element: nil, fakeID: 12, pid: pid), pid: pid, title: "Copy"
        )
        let gen1 = session.open()
        session.commitFeed(generation: gen1, update: { $0.store([entry]) }, feed: { _ in })

        let entered = DispatchSemaphore(value: 0)
        let gate = DispatchSemaphore(value: 0)
        let access = FakeMenuAccess()
        access.onIsMenuItemEnabled = { _ in
            entered.signal()
            gate.wait()
        }
        let apps = MenuFakeRunningApps([MenuFakeApp(pid: pid, bundleID: "com.apple.TextEdit", name: "TextEdit")])
        let scheduler = ManualScheduler()
        var hiddenCount = 0
        let press = MenuPress(
            session: session,
            access: access,
            runningApps: apps,
            scheduler: scheduler,
            hideHandingOver: { _ in hiddenCount += 1 },
            strategy: { .a },
            log: RecordingLogSink(),
            queue: DispatchQueue(label: "test.menu.press.race")
        )

        var firstDone = false
        press.press(token: "m1") { _ in firstDone = true }
        // Wait until the first enabled check is running on the AX queue.
        await withCheckedContinuation { cont in
            DispatchQueue.global().async {
                entered.wait()
                cont.resume()
            }
        }
        // Second press while first is in flight is ignored.
        press.press(token: "m1")
        // Close the session before the enabled check returns.
        session.close {}
        gate.signal()
        #expect(await eventually { firstDone })
        #expect(hiddenCount == 0)
        #expect(access.calls.filter { $0 == "enabled:12" }.count == 1)
        #expect(!access.calls.contains("press:12"))

        // Fresh session: double press before scheduled run fires only once.
        let gen2 = session.open()
        session.commitFeed(generation: gen2, update: { $0.store([entry]) }, feed: { _ in })
        access.onIsMenuItemEnabled = nil
        var secondDone = false
        press.press(token: "m1") { _ in secondDone = true }
        press.press(token: "m1")
        #expect(await eventually { hiddenCount == 1 })
        scheduler.advance(by: .zero)
        #expect(await eventually { secondDone })
        #expect(hiddenCount == 1)
        #expect(access.calls.filter { $0 == "press:12" }.count == 1)
    }

    @Test func staleWalkCompletionDoesNotClearIsReadingForNewerWalk() async {
        let access = FakeMenuAccess()
        let pid1: pid_t = 101
        let pid2: pid_t = 102
        access.barItemsByPID[pid1] = [
            MenuHandle(element: nil, fakeID: 1, pid: pid1),
            MenuHandle(element: nil, fakeID: 2, pid: pid1),
        ]
        access.barItemsByPID[pid2] = [
            MenuHandle(element: nil, fakeID: 3, pid: pid2),
            MenuHandle(element: nil, fakeID: 4, pid: pid2),
        ]
        access.barInfoByID[2] = MenuBarItemInfo(title: "Edit", menu: nil)
        access.barInfoByID[4] = MenuBarItemInfo(title: "File", menu: nil)

        let walk1Entered = DispatchSemaphore(value: 0)
        let walk1Release = DispatchSemaphore(value: 0)
        let walk2Entered = DispatchSemaphore(value: 0)
        let walk2Release = DispatchSemaphore(value: 0)
        access.onReadBarItem = { id in
            if id == 2 {
                walk1Entered.signal()
                walk1Release.wait()
            } else if id == 4 {
                walk2Entered.signal()
                walk2Release.wait()
            }
        }

        let reader = MenuReader(
            access: access,
            feed: { _, _ in },
            log: RecordingLogSink(),
            queue: DispatchQueue(label: "test.menu.concurrent", attributes: .concurrent)
        )
        var finishedSummaries: [MenuReadSummary?] = []
        reader.onReadStateChanged = { reading, summary in
            if !reading { finishedSummaries.append(summary) }
        }

        reader.enterAndRead(pid: pid1, iconKey: "")
        await withCheckedContinuation { cont in
            DispatchQueue.global().async {
                walk1Entered.wait()
                cont.resume()
            }
        }
        // Start a second walk while the first is still blocked.
        reader.enterAndRead(pid: pid2, iconKey: "")
        await withCheckedContinuation { cont in
            DispatchQueue.global().async {
                walk2Entered.wait()
                cont.resume()
            }
        }
        // Release the stale first walk and let its MainActor hop drain.
        walk1Release.signal()
        for _ in 0..<10 {
            await Task.yield()
        }
        #expect(reader.isReading)
        #expect(finishedSummaries.isEmpty)

        // Now release the active second walk.
        walk2Release.signal()
        #expect(await eventually { !reader.isReading })
        #expect(finishedSummaries.count == 1)
    }
}
