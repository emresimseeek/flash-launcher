import AppKit
import FlashCore
import FlashTestSupport
import Foundation
import Synchronization
import Testing

@testable import FlashKit

private final class NavFakeWindowAccess: WindowAccess, @unchecked Sendable {
    var trusted = true
    var windowsByPID: [pid_t: Result<[ListedWindow], WindowOperationError>] = [:]
    var raiseResults: [UInt64: Result<Void, WindowOperationError>] = [:]
    var minimizeResults: [UInt64: Result<Void, WindowOperationError>] = [:]
    var fullScreenResults: [UInt64: Result<Void, WindowOperationError>] = [:]
    var closeResults: [UInt64: Result<Void, WindowOperationError>] = [:]
    var frontmostResult: Result<Void, WindowOperationError> = .success(())
    var existingFakeIDs: Set<UInt64> = []
    var titlesByFakeID: [UInt64: String] = [:]
    var onListPID: (@Sendable (pid_t) -> Void)?

    private let callsLock = Mutex<[String]>([])

    var calls: [String] { callsLock.withLock { $0 } }

    private func record(_ call: String) {
        callsLock.withLock { $0.append(call) }
    }

    func isTrusted() -> Bool { trusted }
    func frontWindow(pid: pid_t, ownPID: pid_t, readTitle: Bool) -> Result<WindowHandle, WindowAccessError> {
        .failure(.noWindow)
    }
    func readFrame(of window: WindowHandle) -> Result<WindowRect, WindowAccessError> { .failure(.noWindow) }
    func setFrame(_ target: WindowRect, on window: WindowHandle) -> Result<Void, WindowAccessError> { .success(()) }
    func standardWindows(pid: pid_t, readTitles: Bool) -> [WindowHandle] { [] }
    func minimize(_ window: WindowHandle) -> Bool { true }
    func token(for window: WindowHandle) -> UInt64 { window.fakeID }

    func listWindows(of pid: pid_t, timeout: Float) -> Result<[ListedWindow], WindowOperationError> {
        record("list:\(pid)")
        onListPID?(pid)
        return windowsByPID[pid] ?? .success([])
    }

    func raiseWindow(
        _ window: WindowHandle, unminimize: Bool, timeout: Float
    ) -> Result<Void, WindowOperationError> {
        record("raise:\(window.fakeID):unmin=\(unminimize)")
        return raiseResults[window.fakeID] ?? .success(())
    }

    func setFrontmost(pid: pid_t, timeout: Float) -> Result<Void, WindowOperationError> {
        record("frontmost:\(pid)")
        return frontmostResult
    }

    func minimizeWindow(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError> {
        record("minimize:\(window.fakeID)")
        return minimizeResults[window.fakeID] ?? .success(())
    }

    func pressFullScreen(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError> {
        record("fullscreen:\(window.fakeID)")
        return fullScreenResults[window.fakeID] ?? .success(())
    }

    func pressClose(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError> {
        record("close:\(window.fakeID)")
        return closeResults[window.fakeID] ?? .success(())
    }

    func windowExists(_ window: WindowHandle, timeout: Float) -> Bool {
        record("exists:\(window.fakeID)")
        return existingFakeIDs.contains(window.fakeID)
    }

    func readTitle(of window: WindowHandle, timeout: Float) -> String? {
        titlesByFakeID[window.fakeID] ?? window.title
    }
}

@MainActor
private final class NavFakeRunningApp: RunningAppHandle {
    let processIdentifier: pid_t
    let bundleIdentifier: String?
    let localizedName: String?
    let bundleURL: URL?
    let isRegular: Bool
    var isHidden: Bool
    var isTerminated: Bool
    var hideCount = 0
    var unhideCount = 0
    var activateCount = 0
    var activateReturns = true

    init(
        pid: pid_t,
        bundleID: String,
        name: String,
        url: URL? = URL(filePath: "/Applications/Fake.app"),
        isRegular: Bool = true,
        isHidden: Bool = false,
        isTerminated: Bool = false
    ) {
        self.processIdentifier = pid
        self.bundleIdentifier = bundleID
        self.localizedName = name
        self.bundleURL = url
        self.isRegular = isRegular
        self.isHidden = isHidden
        self.isTerminated = isTerminated
    }

    func terminate() -> Bool { true }
    func forceTerminate() -> Bool { true }
    func hide() -> Bool {
        hideCount += 1
        isHidden = true
        return true
    }
    func unhide() -> Bool {
        unhideCount += 1
        isHidden = false
        return true
    }
    func activate() -> Bool {
        activateCount += 1
        return activateReturns
    }
    func observeTerminated(_ onTerminated: @escaping @MainActor () -> Void) -> AnyObject? { nil }
}

@MainActor
private final class NavFakeRunningApps: RunningApps {
    var apps: [NavFakeRunningApp]
    var currentProcessIdentifier: pid_t

    init(apps: [NavFakeRunningApp], ownPID: pid_t = 999) {
        self.apps = apps
        self.currentProcessIdentifier = ownPID
    }

    func instances(of bundleID: String) -> [any RunningAppHandle] {
        apps.filter { $0.bundleIdentifier == bundleID }
    }

    func instance(for pid: pid_t) -> (any RunningAppHandle)? {
        apps.first { $0.processIdentifier == pid }
    }

    func allRunning() -> [any RunningAppHandle] { apps }
}

private struct FixedOnScreenOrder: OnScreenOrderProvider {
    let pids: [pid_t]
    func onScreenPIDs() -> [pid_t] { pids }
}

private final class NavNullLogSink: LogSink {
    func write(_ level: LogLevel, _ message: String) {}
}

@MainActor
private final class NavFakeFileOperations: FileOperations {
    func recycle(_ url: URL, completion: @escaping @MainActor @Sendable (Int?) -> Void) {
        completion(nil)
    }
    func duplicate(_ url: URL, completion: @escaping @MainActor @Sendable (Int?) -> Void) {
        completion(nil)
    }
    func urlsForApplications(toOpen url: URL) -> [URL] { [] }
    func defaultApplicationURL(toOpen url: URL) -> URL? { nil }
    func applicationURL(withBundleIdentifier bundleID: String) -> URL? { nil }
    func open(_ urls: [URL], withApplicationAt appURL: URL, completion: @escaping @MainActor @Sendable (Bool) -> Void) {
        completion(true)
    }
    func displayName(atPath path: String) -> String { path }
}

@MainActor
struct NavigationTests {
    @Test func windowOrderRanksFrontThenScreenThenRemaining() {
        let a = RunningAppSnapshot(pid: 10, bundleID: "a", localizedName: "A", bundleURL: nil, isHidden: false)
        let b = RunningAppSnapshot(pid: 20, bundleID: "b", localizedName: "B", bundleURL: nil, isHidden: false)
        let c = RunningAppSnapshot(pid: 30, bundleID: "c", localizedName: "C", bundleURL: nil, isHidden: true)
        let d = RunningAppSnapshot(pid: 40, bundleID: "d", localizedName: "D", bundleURL: nil, isHidden: false)

        let ranked = WindowOrder.rank(apps: [a, b, c, d], onScreenPIDs: [40, 20], frontPID: 10)
        #expect(ranked.map(\.pid) == [10, 40, 20, 30])

        let fallback = WindowOrder.rank(
            apps: [a, b, c, d],
            onScreenPIDs: FallbackOnScreenOrderProvider().onScreenPIDs(),
            frontPID: 20
        )
        #expect(fallback.map(\.pid) == [20, 10, 30, 40])
    }

    @Test func titlesAreCutAtACharacterBoundary() {
        let multi = String(repeating: "\u{1F600}", count: 1500)  // 6000 UTF-8 bytes
        let cut = WindowOrder.truncateUTF8(multi, maxBytes: WindowList.maxTitleBytes)
        #expect(cut.utf8.count <= WindowList.maxTitleBytes)
        #expect(cut.utf8.count == 4096)
        #expect(cut.count == 1024)
    }

    @Test func tokensSurviveReReadAndNewWindowTakesNextToken() {
        var table = WindowSessionTable()
        let h1 = WindowHandle(element: nil, fakeID: 101, pid: 10, title: "Doc A")
        let h2 = WindowHandle(element: nil, fakeID: 102, pid: 10, title: "Doc B")
        let t1 = table.assignToken(for: h1)
        let t2 = table.assignToken(for: h2)
        #expect(t1 == "w1")
        #expect(t2 == "w2")
        table.replace(with: [
            ListedWindowEntry(
                token: t1, handle: h1, pid: 10, appName: "A", bundleID: "a", bundleURL: nil, isMinimized: false,
                isFullScreen: false),
            ListedWindowEntry(
                token: t2, handle: h2, pid: 10, appName: "A", bundleID: "a", bundleURL: nil, isMinimized: false,
                isFullScreen: false),
        ])

        let t1Again = table.assignToken(for: h1)
        let h3 = WindowHandle(element: nil, fakeID: 103, pid: 10, title: "Doc C")
        let t3 = table.assignToken(for: h3)
        #expect(t1Again == "w1")
        #expect(t3 == "w3")
    }

    @Test func sessionGuardDropsFeedAfterLeaveAndCancelsOnAction() {
        let session = NavigationSession<WindowSessionTable>(makeEmpty: { WindowSessionTable() })
        let gen = session.open()
        var feeds: [Int] = []
        let ok1 = session.commitFeed(generation: gen, update: { _ in }, feed: { _ in feeds.append(1) })
        #expect(ok1)
        #expect(feeds == [1])

        session.cancelRead()
        #expect(session.shouldStop(generation: gen))
        let droppedCancel = session.commitFeed(generation: gen, update: { _ in }, feed: { _ in feeds.append(2) })
        #expect(!droppedCancel)

        let reGen = session.beginReRead()
        #expect(reGen == gen)
        session.close { feeds.append(0) }
        #expect(feeds == [1, 0])

        let droppedAfterClose = session.commitFeed(generation: gen, update: { _ in }, feed: { _ in feeds.append(3) })
        #expect(!droppedAfterClose)
        #expect(feeds == [1, 0])
    }

    @Test func windowListFiltersRegularAppsOrdersMinimizedLastAndSetsFullScreenFlag() async {
        let access = NavFakeWindowAccess()
        let screen = WindowScreen(
            frame: WindowRect(x: 0, y: 0, width: 1440, height: 900),
            visible: WindowRect(x: 0, y: 25, width: 1440, height: 875),
            scale: 2.0
        )
        let fsFrame = WindowRect(x: 0, y: 0, width: 1440, height: 900)
        let maxFrame = WindowRect(x: 0, y: 25, width: 1440, height: 875)
        access.windowsByPID[10] = .success([
            ListedWindow(
                handle: WindowHandle(element: nil, fakeID: 1, pid: 10, title: "MinDoc"),
                title: "MinDoc", isMinimized: true, canMinimize: true, canClose: true, canFullScreen: true,
                frame: maxFrame
            ),
            ListedWindow(
                handle: WindowHandle(element: nil, fakeID: 2, pid: 10, title: "FSDoc"),
                title: "FSDoc", isMinimized: false, canMinimize: true, canClose: true, canFullScreen: true,
                frame: fsFrame
            ),
        ])
        access.windowsByPID[20] = .success([
            ListedWindow(
                handle: WindowHandle(element: nil, fakeID: 3, pid: 20, title: "AccessoryWin"), title: "AccessoryWin")
        ])

        let apps = NavFakeRunningApps(
            apps: [
                NavFakeRunningApp(pid: 10, bundleID: "com.example.App", name: "App"),
                NavFakeRunningApp(pid: 20, bundleID: "com.example.Acc", name: "Acc", isRegular: false),
                NavFakeRunningApp(pid: 999, bundleID: "com.flash.App", name: "Flash"),
            ],
            ownPID: 999
        )
        let fed = Mutex<[[OpenWindowRecord]]>([])
        let done = Mutex<WindowReadSummary?>(nil)
        let list = WindowList(
            access: access,
            runningApps: apps,
            orderProvider: FixedOnScreenOrder(pids: [10]),
            screens: { [screen] },
            feed: { records in fed.withLock { $0.append(records) } },
            log: NavNullLogSink()
        )
        list.onReadStateChanged = { isReading, summary in
            if !isReading { done.withLock { $0 = summary } }
        }
        list.enterAndRead(frontPID: 10)
        for _ in 0..<100 where done.withLock({ $0 == nil }) {
            try? await Task.sleep(for: .milliseconds(5))
        }
        let records = fed.withLock { $0.last ?? [] }
        #expect(records.count == 2)
        #expect(records[0].title == "FSDoc")
        #expect(records[0].flags.contains(.fullScreen))
        #expect(records[1].title == "MinDoc")
        #expect(records[1].flags.contains(.minimized))
        #expect(!records[1].flags.contains(.fullScreen))

        list.leave()
        #expect(fed.withLock { $0.last?.isEmpty == true })
        #expect(list.session.readTable { $0.count } == 0)
    }

    @Test func focusTwoInstancesNeverTakesOpenPathAndHideHidesOnlyOwnInstance() async {
        let access = NavFakeWindowAccess()
        let session = NavigationSession<WindowSessionTable>(makeEmpty: { WindowSessionTable() })
        let gen = session.open()
        let handle = WindowHandle(element: nil, fakeID: 7, pid: 200, title: "Doc 2")
        session.commitFeed(
            generation: gen,
            update: { table in
                table.replace(with: [
                    ListedWindowEntry(
                        token: "w1", handle: handle, pid: 200, appName: "TextEdit",
                        bundleID: "com.apple.TextEdit", bundleURL: URL(filePath: "/System/Applications/TextEdit.app"),
                        isMinimized: true, isFullScreen: false
                    )
                ])
            },
            feed: { _ in }
        )
        let inst1 = NavFakeRunningApp(pid: 100, bundleID: "com.apple.TextEdit", name: "TextEdit")
        let inst2 = NavFakeRunningApp(pid: 200, bundleID: "com.apple.TextEdit", name: "TextEdit", isHidden: true)
        let running = NavFakeRunningApps(apps: [inst1, inst2])
        var openURLCalls = 0
        var hiddenPIDs: [pid_t] = []
        let focus = WindowFocus(
            session: session,
            access: access,
            runningApps: running,
            openApplication: { _ in
                openURLCalls += 1
                return true
            },
            hideForOpening: { pid in hiddenPIDs.append(pid) },
            route: .auto,
            log: NavNullLogSink()
        )
        var outcome: WindowFocusOutcome?
        focus.focus(token: "w1") { outcome = $0 }
        for _ in 0..<100 where outcome == nil {
            try? await Task.sleep(for: .milliseconds(5))
        }
        #expect(outcome == .focused)
        #expect(hiddenPIDs == [200])
        #expect(openURLCalls == 0)
        #expect(inst2.unhideCount == 1)
        #expect(inst2.activateCount == 1)
        #expect(inst1.activateCount == 0)
        #expect(access.calls.contains("raise:7:unmin=true"))

        let scheduler = ManualScheduler()
        let appActions = LiveAppActions(
            runningApps: running,
            performer: FakePerformer(),
            fileOperations: NavFakeFileOperations(),
            scheduler: scheduler,
            log: NavNullLogSink()
        )
        let actions = WindowActions(
            session: session,
            access: access,
            appActions: appActions,
            scheduler: scheduler,
            hideHandingOver: { _ in },
            log: NavNullLogSink()
        )
        var hideErr: String? = "pending"
        actions.hideApp(token: "w1") { hideErr = $0 }
        #expect(hideErr == nil)
        #expect(inst2.hideCount == 1)
        #expect(inst1.hideCount == 0)
    }

    @Test func recordModeListsAndActsOnlyOnNamedWindowsAndRecordsFullScreen() async throws {
        let scratch = Scratch("open-win-record")
        let targetFile = scratch.url.appending(path: "target.txt")
        try "200\nScratch A\nScratch B\n".write(to: targetFile, atomically: true, encoding: .utf8)
        let parsed = try #require(WindowRecordTarget.load(from: targetFile))
        #expect(parsed.pid == 200)
        #expect(parsed.titles == ["Scratch A", "Scratch B"])
        #expect(parsed.matches(pid: 200, title: "Scratch B"))
        #expect(!parsed.matches(pid: 200, title: "Owner Doc"))
        #expect(!parsed.matches(pid: 100, title: "Scratch A"))

        let access = NavFakeWindowAccess()
        access.windowsByPID[200] = .success([
            ListedWindow(
                handle: WindowHandle(element: nil, fakeID: 1, pid: 200, title: "Owner Doc"), title: "Owner Doc"),
            ListedWindow(
                handle: WindowHandle(element: nil, fakeID: 2, pid: 200, title: "Scratch A"), title: "Scratch A"),
        ])
        let running = NavFakeRunningApps(apps: [
            NavFakeRunningApp(pid: 200, bundleID: "com.apple.TextEdit", name: "TextEdit")
        ])
        let fed = Mutex<[[OpenWindowRecord]]>([])
        let done = Mutex<Bool>(false)
        let list = WindowList(
            access: access,
            runningApps: running,
            feed: { records in fed.withLock { $0.append(records) } },
            recordMode: true,
            targetFileURL: targetFile,
            log: NavNullLogSink()
        )
        list.onReadStateChanged = { isReading, _ in
            if !isReading { done.withLock { $0 = true } }
        }
        list.enterAndRead(frontPID: 200)
        for _ in 0..<100 where !done.withLock({ $0 }) {
            try? await Task.sleep(for: .milliseconds(5))
        }
        let records = fed.withLock { $0.last ?? [] }
        #expect(records.count == 1)
        #expect(records[0].title == "Scratch A")

        let lines = Mutex<[String]>([])
        let scheduler = ManualScheduler()
        let appActions = RecordingAppActions(runningApps: running, probe: TimingProbe(file: nil))
        let actions = WindowActions(
            session: list.session,
            access: access,
            appActions: appActions,
            scheduler: scheduler,
            hideHandingOver: { _ in },
            recordMode: true,
            targetFileURL: targetFile,
            log: NavNullLogSink(),
            timingLine: { line in lines.withLock { $0.append(line) } }
        )
        actions.fullScreen(token: records[0].token)
        #expect(lines.withLock { $0.contains("open_window full_screen recorded") })
        #expect(!access.calls.contains("fullscreen:2"))
    }

    @Test func openWindowsEmptyQueryDeliversAndStaleKeepsSelectedItemKey() async throws {
        let scratch = Scratch("open-win-session-stale")
        let box = SessionBox()
        let core = try Core(dataDirectory: scratch.url, features: [.openWindows]) { event in
            Task { @MainActor in
                switch event {
                case .results(let block):
                    box.session?.deliver(CoreRowBlock(block))
                case .resultsStale:
                    box.session?.resultsStale(visible: true)
                default:
                    break
                }
            }
        }
        let session = SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: NavNullLogSink())
        box.session = session

        try core.setOpenWindows([
            OpenWindowRecord(token: "w1", title: "First", appName: "Safari"),
            OpenWindowRecord(token: "w2", title: "Second", appName: "Notes"),
        ])
        session.enter(.openWindows)
        let loadedInitial = await eventually {
            session.rowCount == 2 && session.block?.row(at: 0)?.title == "First"
        }
        #expect(loadedInitial, "empty-query .openWindows block must be delivered")

        // Move selection to row 1 ("Second", token w2), then prepend a new window above it.
        session.moveSelection(by: 1)
        #expect(session.selectedRow?.title == "Second")

        try core.setOpenWindows([
            OpenWindowRecord(token: "w3", title: "Arrived Above", appName: "Mail"),
            OpenWindowRecord(token: "w1", title: "First", appName: "Safari"),
            OpenWindowRecord(token: "w2", title: "Second", appName: "Notes"),
        ])
        let keptSelection = await eventually {
            session.rowCount == 3 && session.selectedRow?.title == "Second" && session.selection == 2
        }
        #expect(keptSelection, "RESULTS_STALE in .openWindows must keep selection on the same item key")
    }

    @Test func duplicateWindowsAreDeduplicatedWithoutTrapping() {
        var table = WindowSessionTable()
        let h1 = WindowHandle(element: nil, fakeID: 55, pid: 10, title: "Dup")
        let e1 = ListedWindowEntry(
            token: "w1", handle: h1, pid: 10, appName: "App", bundleID: "a", bundleURL: nil,
            isMinimized: false, isFullScreen: false
        )
        let e2 = ListedWindowEntry(
            token: "w1", handle: h1, pid: 10, appName: "App", bundleID: "a", bundleURL: nil,
            isMinimized: false, isFullScreen: false
        )
        table.replace(with: [e1, e2])
        #expect(table.count == 1)
        #expect(table.entry(for: "w1")?.handle.fakeID == 55)
    }
}
