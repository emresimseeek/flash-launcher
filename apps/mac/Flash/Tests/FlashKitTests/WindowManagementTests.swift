import AppKit
import ApplicationServices
import FlashCore
import Foundation
import Testing

@testable import FlashKit

private final class FakeWindowAccess: WindowAccess, @unchecked Sendable {
    var trusted = true
    var frontResult: Result<WindowHandle, WindowAccessError> = .failure(.noWindow)
    var frames: [UInt64: WindowRect] = [:]
    var readBackOverride: WindowRect?
    var setError: WindowAccessError?
    var setCalls: [(UInt64, WindowRect)] = []
    var windowsByPID: [pid_t: [WindowHandle]] = [:]
    var minimized: [UInt64] = []
    var tokenRequestedIDs: [UInt64] = []

    func isTrusted() -> Bool { trusted }

    func frontWindow(pid: pid_t, ownPID: pid_t, readTitle: Bool) -> Result<WindowHandle, WindowAccessError> {
        if pid == ownPID { return .failure(.noWindow) }
        return frontResult
    }

    func readFrame(of window: WindowHandle) -> Result<WindowRect, WindowAccessError> {
        if let f = frames[window.fakeID] { return .success(f) }
        return .failure(.noWindow)
    }

    func setFrame(_ target: WindowRect, on window: WindowHandle) -> Result<Void, WindowAccessError> {
        setCalls.append((window.fakeID, target))
        if let err = setError { return .failure(err) }
        frames[window.fakeID] = readBackOverride ?? target
        return .success(())
    }

    func standardWindows(pid: pid_t, readTitles: Bool) -> [WindowHandle] {
        windowsByPID[pid] ?? []
    }

    func minimize(_ window: WindowHandle) -> Bool {
        minimized.append(window.fakeID)
        return true
    }

    func token(for window: WindowHandle) -> UInt64 {
        tokenRequestedIDs.append(window.fakeID)
        return window.fakeID
    }
}

private final class FakeObservation: WindowCreationObservation, @unchecked Sendable {
    var cancelled = false
    func cancel() { cancelled = true }
}

private final class FakeWorkspace: WindowWorkspace, @unchecked Sendable {
    var apps: [RunningAppInfo] = []
    var urls: [String: URL] = [:]
    var launched: [(URL, Bool)] = []
    var launchPID: [URL: pid_t] = [:]
    var subscribeFailCount = 0
    var subscribeCalls = 0
    var onSubscribe: (() -> Void)?

    @MainActor func runningApplications() -> [RunningAppInfo] { apps }
    @MainActor func runningApplications(bundleID: String) -> [RunningAppInfo] {
        apps.filter { $0.bundleID == bundleID }
    }
    @MainActor func applicationURL(bundleID: String) -> URL? { urls[bundleID] }
    @MainActor func openApplication(at url: URL, activates: Bool, completion: @escaping @Sendable (pid_t?) -> Void) {
        launched.append((url, activates))
        completion(launchPID[url])
    }
    func subscribeWindowCreated(
        pid: pid_t,
        onCreated: @escaping @Sendable () -> Void
    ) -> WindowSubscriptionResult {
        subscribeCalls += 1
        if subscribeCalls <= subscribeFailCount {
            return .failed(.cannotComplete)
        }
        onSubscribe?()
        return .subscribed(FakeObservation())
    }
}

private final class NullLog: LogSink, @unchecked Sendable {
    var lines: [String] = []
    func write(_ level: LogLevel, _ message: String) { lines.append(message) }
}

@Suite(.serialized) @MainActor struct WindowManagementTests {
    private let screen1440 = WindowScreen(
        frame: WindowRect(x: 0, y: 0, width: 1440, height: 900),
        visible: WindowRect(x: 0, y: 25, width: 1440, height: 875),
        scale: 1.0
    )

    @Test func theFlipPutsAXOriginAtTheMenuBarScreen() {
        let primary = (
            frame: CGRect(x: 0, y: 0, width: 1440, height: 900),
            visible: CGRect(x: 0, y: 0, width: 1440, height: 875)
        )
        let above = (
            frame: CGRect(x: 0, y: 900, width: 1920, height: 1080),
            visible: CGRect(x: 0, y: 900, width: 1920, height: 1055)
        )
        let left = (
            frame: CGRect(x: -1000, y: 0, width: 1000, height: 800),
            visible: CGRect(x: -1000, y: 0, width: 1000, height: 775)
        )
        let flipped = ScreenCoordinates.flipToAX(screens: [primary, above, left])
        #expect(flipped[0].frame == WindowRect(x: 0, y: 0, width: 1440, height: 900))
        #expect(flipped[0].visible == WindowRect(x: 0, y: 25, width: 1440, height: 875))
        #expect(flipped[1].frame == WindowRect(x: 0, y: -1080, width: 1920, height: 1080))
        #expect(flipped[2].frame == WindowRect(x: -1000, y: 100, width: 1000, height: 800))
    }

    @Test func aFullScreenWindowIsNotMovedAndMaximizedIsNotFullScreen() {
        let screens = [screen1440]
        let full = WindowRect(x: 0, y: 0, width: 1440, height: 900)
        let maximized = WindowRect(x: 0, y: 25, width: 1440, height: 875)
        #expect(ScreenCoordinates.isFullScreen(window: full, screens: screens))
        #expect(!ScreenCoordinates.isFullScreen(window: maximized, screens: screens))
        // Auto-hidden menu bar/Dock: visible == frame -> maximized equals frame and is NOT full screen.
        let hiddenBar = WindowScreen(frame: full, visible: full, scale: 1.0)
        #expect(!ScreenCoordinates.isFullScreen(window: full, screens: [hiddenBar]))
    }

    @Test func readBackRulesHandleMinimumSizeSmallerAndOriginOff() {
        let target = WindowRect(x: 0, y: 25, width: 720, height: 875)
        #expect(evaluateWindowReadBack(target: target, actual: target) == nil)
        // Larger -> minimum size
        #expect(
            evaluateWindowReadBack(
                target: target,
                actual: WindowRect(x: 0, y: 25, width: 740, height: 875)
            ) == .minimumSize
        )
        // Smaller (stepped terminal grid) -> accepted
        #expect(
            evaluateWindowReadBack(
                target: target,
                actual: WindowRect(x: 0, y: 25, width: 700, height: 860)
            ) == nil
        )
        // Origin off -> cannotMove
        if case .cannotMove = evaluateWindowReadBack(
            target: target,
            actual: WindowRect(x: 20, y: 25, width: 720, height: 875)
        ) {
            // expected
        } else {
            Issue.record("expected cannotMove when origin is off")
        }
    }

    @Test func noGrantOpensTheSheetAndCallsNothing() async {
        let fake = FakeWindowAccess()
        fake.trusted = false
        var openedSheet = false
        let mover = WindowMover(
            access: fake,
            place: { _ in WindowPlacement(screen: 0, frame: WindowRect(x: 0, y: 25, width: 720, height: 875), flags: [])
            },
            screens: { [self.screen1440] },
            frontPID: { 42 },
            ownPID: 1,
            log: NullLog()
        )
        mover.onMissingAccessibility = { openedSheet = true }
        let outcome = await withCheckedContinuation { cont in
            mover.place("left_half", origin: .hotkey, completion: { cont.resume(returning: $0) })
        }
        #expect(outcome == .missingAccessibility)
        #expect(openedSheet)
        #expect(fake.setCalls.isEmpty)
    }

    @Test func ownAppHasNoWindowToMove() async {
        let fake = FakeWindowAccess()
        let mover = WindowMover(
            access: fake,
            place: { _ in WindowPlacement(screen: 0, frame: WindowRect(x: 0, y: 25, width: 720, height: 875), flags: [])
            },
            screens: { [self.screen1440] },
            frontPID: { 99 },
            ownPID: 99,
            log: NullLog()
        )
        let outcome = await withCheckedContinuation { cont in
            mover.place("left_half", origin: .panel, completion: { cont.resume(returning: $0) })
        }
        #expect(outcome == .failed(.noWindow))
        #expect(outcome.statusLine == "No window to move")
    }

    @Test func unchangedAndFlagsMapToTheirLines() async {
        let fake = FakeWindowAccess()
        fake.frontResult = .success(WindowHandle(element: nil, fakeID: 1, pid: 42))
        fake.frames[1] = WindowRect(x: 100, y: 100, width: 400, height: 300)

        let moverNoScreen = WindowMover(
            access: fake,
            place: { req in WindowPlacement(screen: 0, frame: req.window, flags: [.unchanged, .noOtherScreen]) },
            screens: { [self.screen1440] },
            frontPID: { 42 },
            ownPID: 1,
            log: NullLog()
        )
        let r1 = await withCheckedContinuation { cont in
            moverNoScreen.place("next_display", origin: .hotkey, completion: { cont.resume(returning: $0) })
        }
        #expect(r1 == .noOtherScreen)
        #expect(r1.statusLine == "There is no other display")
        #expect(fake.setCalls.isEmpty)

        let moverNoRestore = WindowMover(
            access: fake,
            place: { req in WindowPlacement(screen: 0, frame: req.window, flags: [.unchanged, .nothingToRestore]) },
            screens: { [self.screen1440] },
            frontPID: { 42 },
            ownPID: 1,
            log: NullLog()
        )
        let r2 = await withCheckedContinuation { cont in
            moverNoRestore.place("restore", origin: .hotkey, completion: { cont.resume(returning: $0) })
        }
        #expect(r2 == .nothingToRestore)
        #expect(r2.statusLine == "Nothing to restore")
        #expect(fake.setCalls.isEmpty)
    }

    @Test func recordModeMovesOnlyTheNamedWindow() async throws {
        let tmp = FileManager.default.temporaryDirectory.appending(path: "flash-win-target-\(UUID().uuidString)")
        try "42\nScratch.txt\n".write(to: tmp, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let fake = FakeWindowAccess()
        fake.frames[1] = WindowRect(x: 100, y: 100, width: 400, height: 300)
        // Wrong title on same pid -> skipped
        fake.frontResult = .success(WindowHandle(element: nil, fakeID: 1, pid: 42, title: "Other.txt"))
        let mover = WindowMover(
            access: fake,
            place: { _ in WindowPlacement(screen: 0, frame: WindowRect(x: 0, y: 25, width: 720, height: 875), flags: [])
            },
            screens: { [self.screen1440] },
            frontPID: { 42 },
            ownPID: 1,
            recordMode: true,
            targetFileURL: tmp,
            log: NullLog()
        )
        let skipped = await withCheckedContinuation { cont in
            mover.place("left_half", origin: .panel, completion: { cont.resume(returning: $0) })
        }
        #expect(skipped == .skipped)
        #expect(fake.setCalls.isEmpty)

        // Matching pid and title -> moved
        fake.frontResult = .success(WindowHandle(element: nil, fakeID: 1, pid: 42, title: "Scratch.txt"))
        let moved = await withCheckedContinuation { cont in
            mover.place("left_half", origin: .panel, completion: { cont.resume(returning: $0) })
        }
        #expect(moved == .placed)
        #expect(fake.setCalls.count == 1)
    }

    @Test func suggestedHotkeysSkipRefusedAndInstalledHolders() {
        let rectangle = [(id: "com.knollsoft.Rectangle", name: "Rectangle")]
        let withRect = SuggestedWindowHotKeys.apply(existing: [], installedApps: rectangle) { _, _ in true }
        #expect(withRect.bound == 0)
        #expect(withRect.skippedByHolder["Rectangle"] == 18)
        #expect(withRect.summary == "Skipped 18: Rectangle uses them")

        let partial = SuggestedWindowHotKeys.apply(existing: ["windows:left_half"], installedApps: []) { key, _ in
            key != "windows:right_half"
        }
        #expect(partial.bound == 16)
        #expect(partial.skippedExisting == 1)
        #expect(partial.skippedRefused == 1)
    }

    @Test func everyWindowSymbolLoads() {
        let keys = [
            "left_half", "right_half", "top_half", "bottom_half",
            "top_left_quarter", "top_right_quarter", "bottom_left_quarter", "bottom_right_quarter",
            "first_third", "center_third", "last_third", "first_two_thirds", "last_two_thirds",
            "maximize", "center", "next_display", "previous_display", "restore", "custom", "layout",
        ]
        for key in keys {
            let symbol = CommandSymbols.symbol(forIconKey: key)
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil, "\(key) -> \(symbol)")
        }
    }

    @Test func layoutApplierLaunchesOnlyMissingAppsAndMinimizesOthers() async {
        let fakeAccess = FakeWindowAccess()
        let fakeWS = FakeWorkspace()
        fakeWS.apps = [
            RunningAppInfo(pid: 10, bundleID: "com.example.running", isRegular: true),
            RunningAppInfo(pid: 20, bundleID: "com.example.other", isRegular: true),
            RunningAppInfo(pid: 1, bundleID: "com.flash.app", isRegular: true),
        ]
        let missingURL = URL(filePath: "/Applications/Missing.app")
        fakeWS.urls["com.example.missing"] = missingURL
        fakeWS.launchPID[missingURL] = 30
        fakeWS.subscribeFailCount = 1

        fakeAccess.windowsByPID[10] = [WindowHandle(element: nil, fakeID: 101, pid: 10)]
        fakeAccess.frames[101] = WindowRect(x: 10, y: 30, width: 300, height: 300)
        fakeAccess.windowsByPID[20] = [WindowHandle(element: nil, fakeID: 201, pid: 20)]
        fakeAccess.frames[201] = WindowRect(x: 100, y: 100, width: 300, height: 300)
        fakeAccess.windowsByPID[1] = [WindowHandle(element: nil, fakeID: 999, pid: 1)]
        fakeAccess.frames[999] = WindowRect(x: 100, y: 100, width: 300, height: 300)
        fakeWS.onSubscribe = {
            fakeAccess.windowsByPID[30] = [WindowHandle(element: nil, fakeID: 301, pid: 30)]
            fakeAccess.frames[301] = WindowRect(x: 50, y: 50, width: 300, height: 300)
        }

        let layout = WindowLayout(
            id: 5,
            itemKey: "windows:layout.5",
            name: "Coding",
            others: .minimize,
            entries: [
                WindowLayoutEntry(app: "com.example.running", display: 0, opensApp: true),
                WindowLayoutEntry(app: "com.example.missing", display: 0, opensApp: true),
            ]
        )
        let applier = LayoutApplier(
            access: fakeAccess,
            workspace: fakeWS,
            layouts: { [layout] },
            place: { _ in WindowPlacement(screen: 0, frame: WindowRect(x: 0, y: 25, width: 720, height: 875), flags: [])
            },
            screens: { [self.screen1440] },
            ownPID: 1,
            log: NullLog(),
            sleep: { _ in }
        )

        let (placed, total) = await withCheckedContinuation { cont in
            applier.apply(layoutID: 5, origin: .panel) { p, t in cont.resume(returning: (p, t)) }
        }
        #expect(placed == 2)
        #expect(total == 2)
        #expect(fakeWS.launched.count == 1)
        #expect(fakeWS.launched[0].1 == false)
        #expect(fakeWS.subscribeCalls == 2)
        #expect(fakeAccess.minimized == [201])
    }

    @Test func captureSendsAtMost64AndCountsTotal() async {
        let fakeAccess = FakeWindowAccess()
        let fakeWS = FakeWorkspace()
        fakeWS.apps = [RunningAppInfo(pid: 10, bundleID: "com.example.many", isRegular: true)]
        var handles: [WindowHandle] = []
        for i in 1...70 {
            let id = UInt64(i)
            handles.append(WindowHandle(element: nil, fakeID: id, pid: 10))
            fakeAccess.frames[id] = WindowRect(x: 0, y: 25, width: 400, height: 400)
        }
        fakeAccess.windowsByPID[10] = handles

        let applier = LayoutApplier(
            access: fakeAccess,
            workspace: fakeWS,
            layouts: { [] },
            place: { req in WindowPlacement(screen: 0, frame: req.window, flags: []) },
            screens: { [self.screen1440] },
            ownPID: 1,
            log: NullLog()
        )
        let captured = await applier.captureCurrentWindows()
        #expect(captured.totalFound == 70)
        #expect(captured.windows.count == 64)
    }

    @Test func stackedDisplaysDoNotFalsePositiveFullScreen() {
        let primary = WindowScreen(
            frame: WindowRect(x: 0, y: 0, width: 1440, height: 900),
            visible: WindowRect(x: 0, y: 25, width: 1440, height: 875),
            scale: 1.0
        )
        let upper = WindowScreen(
            frame: WindowRect(x: 0, y: -1080, width: 1440, height: 1080),
            visible: WindowRect(x: 0, y: -1055, width: 1440, height: 1055),
            scale: 1.0
        )
        let maximizedOnUpper = WindowRect(x: 0, y: -1055, width: 1440, height: 1055)
        #expect(!ScreenCoordinates.isFullScreen(window: maximizedOnUpper, screens: [primary, upper]))

        let fullScreenOnUpper = WindowRect(x: 0, y: -1080, width: 1440, height: 1080)
        #expect(ScreenCoordinates.isFullScreen(window: fullScreenOnUpper, screens: [primary, upper]))

        let fullScreenOnPrimary = WindowRect(x: 0, y: 0, width: 1440, height: 900)
        #expect(ScreenCoordinates.isFullScreen(window: fullScreenOnPrimary, screens: [primary, upper]))
    }

    @Test func strategyBPanelCommandWaitsForFrontAppHandover() async {
        #expect(WindowMover.needsHandover(origin: .panel, strategy: .b))
        #expect(!WindowMover.needsHandover(origin: .hotkey, strategy: .b))
        #expect(!WindowMover.needsHandover(origin: .panel, strategy: .a))

        let fake = FakeWindowAccess()
        fake.frontResult = .success(WindowHandle(element: nil, fakeID: 7, pid: 42))
        fake.frames[7] = WindowRect(x: 100, y: 100, width: 400, height: 300)
        var ticks = 0
        let mover = WindowMover(
            access: fake,
            place: { _ in WindowPlacement(screen: 0, frame: WindowRect(x: 0, y: 25, width: 720, height: 875), flags: [])
            },
            screens: { [self.screen1440] },
            frontPID: { ticks < 2 ? 99 : 42 },
            ownPID: 99,
            log: NullLog()
        )
        let outcome = await withCheckedContinuation { cont in
            mover.place(
                "left_half",
                origin: .panel,
                waitForHandover: true,
                clock: { ticks += 1 },
                completion: { cont.resume(returning: $0) }
            )
        }
        #expect(ticks == 2)
        #expect(outcome == .placed)
        #expect(fake.setCalls.count == 1)
    }

    @Test func minimizeOtherWindowsDoesNotPolluteWindowTokens() async {
        let fakeAccess = FakeWindowAccess()
        let placedWin = WindowHandle(element: nil, fakeID: 10, pid: 100)
        let otherWin1 = WindowHandle(element: nil, fakeID: 201, pid: 200)
        let otherWin2 = WindowHandle(element: nil, fakeID: 202, pid: 200)
        fakeAccess.windowsByPID[100] = [placedWin]
        fakeAccess.windowsByPID[200] = [otherWin1, otherWin2]
        fakeAccess.frames[10] = WindowRect(x: 100, y: 100, width: 400, height: 400)
        fakeAccess.frames[201] = WindowRect(x: 50, y: 50, width: 400, height: 400)
        fakeAccess.frames[202] = WindowRect(x: 80, y: 80, width: 400, height: 400)

        let fakeWS = FakeWorkspace()
        fakeWS.apps = [
            RunningAppInfo(pid: 100, bundleID: "com.example.keep", isRegular: true),
            RunningAppInfo(pid: 200, bundleID: "com.example.other", isRegular: true),
        ]
        let layout = WindowLayout(
            id: 9,
            itemKey: "windows:layout.9",
            name: "Focus",
            others: .minimize,
            entries: [
                WindowLayoutEntry(app: "com.example.keep", display: 0, opensApp: true)
            ]
        )
        let applier = LayoutApplier(
            access: fakeAccess,
            workspace: fakeWS,
            layouts: { [layout] },
            place: { _ in WindowPlacement(screen: 0, frame: WindowRect(x: 0, y: 25, width: 720, height: 875), flags: [])
            },
            screens: { [self.screen1440] },
            ownPID: 1,
            log: NullLog(),
            sleep: { _ in }
        )
        let (placed, total) = await withCheckedContinuation { cont in
            applier.apply(layoutID: 9, origin: .panel) { p, t in cont.resume(returning: (p, t)) }
        }
        #expect(placed == 1 && total == 1)
        #expect(fakeAccess.minimized == [201, 202])
        #expect(fakeAccess.tokenRequestedIDs == [10])
    }

    @Test func recordModeWithMissingTargetFileSkipsWithoutObserving() async {
        let fakeAccess = FakeWindowAccess()
        fakeAccess.windowsByPID[100] = []
        let fakeWS = FakeWorkspace()
        fakeWS.apps = [RunningAppInfo(pid: 100, bundleID: "com.example.a", isRegular: true)]
        let layout = WindowLayout(
            id: 3,
            itemKey: "windows:layout.3",
            name: "SkipMe",
            others: .leave,
            entries: [
                WindowLayoutEntry(app: "com.example.a", display: 0, opensApp: true)
            ]
        )
        let lines = LockedLines()
        let applier = LayoutApplier(
            access: fakeAccess,
            workspace: fakeWS,
            layouts: { [layout] },
            place: { req in WindowPlacement(screen: 0, frame: req.window, flags: []) },
            screens: { [self.screen1440] },
            ownPID: 1,
            recordMode: true,
            targetFileURL: nil,
            log: NullLog(),
            timingLine: { lines.append($0) },
            sleep: { _ in }
        )
        let (placed, total) = await withCheckedContinuation { cont in
            applier.apply(layoutID: 3, origin: .panel) { p, t in cont.resume(returning: (p, t)) }
        }
        #expect(placed == 0 && total == 1)
        #expect(fakeWS.subscribeCalls == 0)
        #expect(lines.snapshot().contains("window layout place skipped"))
    }

    @Test func liveDraftPreviewAndInstalledAppsHolderNoteReload() throws {
        var draft = CustomCommandDraft()
        draft.name = "Right 60"
        draft.anchor = .right
        draft.widthValue = "60"
        draft.heightValue = "100"
        let preview = WindowSettingsModel.previewFrame(for: draft, on: screen1440)
        #expect(preview == WindowRect(x: 576, y: 25, width: 864, height: 875))

        draft.widthValue = "0"
        #expect(WindowSettingsModel.previewFrame(for: draft, on: screen1440) == nil)

        let dir = FileManager.default.temporaryDirectory.appending(path: "flash-win-settings-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let core = try Core(dataDirectory: dir, features: [.windows, .windowLayouts]) { _ in }
        try core.setHotkey("ctrl+alt+ArrowLeft", for: "windows:left_half")

        let model = WindowSettingsModel(core: core)
        #expect(model.commands.first(where: { $0.entry.itemKey == "windows:left_half" })?.holderNote == nil)

        model.installedApps = { [(id: "com.knollsoft.Rectangle", name: "Rectangle")] }
        model.reload()
        let note = model.commands.first(where: { $0.entry.itemKey == "windows:left_half" })?.holderNote
        #expect(note?.contains("Rectangle") == true)
    }
}

private final class LockedLines: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [String] = []
    func append(_ s: String) {
        lock.lock()
        items.append(s)
        lock.unlock()
    }
    func snapshot() -> [String] {
        lock.lock()
        defer { lock.unlock() }
        return items
    }
}
