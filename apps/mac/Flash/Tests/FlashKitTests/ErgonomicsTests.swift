import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

// MARK: settings codecs

@Suite("TOML inline tables")
struct TomlMapTests {
    @Test func decodesQuotedBareAndDottedKeys() {
        let map = TomlMap.decode(#"{ "com.apple.Terminal" = "ctrl_shift_v", Safari = 'type', a.b = "x" }"#)
        #expect(map == ["com.apple.Terminal": "ctrl_shift_v", "Safari": "type", "a.b": "x"])
        #expect(TomlMap.decode("{}") == [:])
        #expect(TomlMap.decode("  { }  ") == [:])
    }

    @Test func rejectsMalformedFragments() {
        #expect(TomlMap.decode("[]") == nil)
        #expect(TomlMap.decode(#"{ a = 1 }"#) == nil)
        #expect(TomlMap.decode(#"{ "a" "b" }"#) == nil)
        #expect(TomlMap.decode(#"{ "a" = "b" "c" = "d" }"#) == nil)
    }

    @Test func encodesSortedAndRoundTripsEscapes() {
        let map = ["z.app": "cmd_v", "a.app": "say \"hi\"\\"]
        let text = TomlMap.encode(map)
        #expect(text.hasPrefix(#"{ "a.app""#))
        #expect(TomlMap.decode(text) == map)
        #expect(TomlMap.encode([:]) == "{}")
    }

    @Test func roundTripsThroughTheRealCore() throws {
        let dir = FileManager.default.temporaryDirectory.appending(path: "flash-m1-map-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let core = try Core(dataDirectory: dir, features: [.notes], onEvent: { _ in })
        let rules = ["com.apple.Terminal": "ctrl_shift_v", "com.googlecode.iterm2": "type"]
        try core.setSetting("paste.app_shortcuts", TomlMap.encode(rules))
        #expect(core.stringMapSetting("paste.app_shortcuts") == rules)
        try core.setSetting("auto_quit.excluded_apps", TomlList.encode(["com.apple.Music"]))
        #expect(core.stringListSetting("auto_quit.excluded_apps") == ["com.apple.Music"])
        #expect(throws: FlashError.self) { try core.setSetting("paste.app_shortcuts", #"{ "x" = "bogus" }"#) }
        #expect(core.stringMapSetting("paste.app_shortcuts") == rules, "a refused write keeps the old map")
        #expect(core.boolSetting("hyperkey.enabled") == false)
        #expect(core.stringSetting("launcher.escape_behavior") == "back")
        #expect(core.intSetting("windows.screen_gap") == 0)
    }
}

// MARK: Auto-Quit

@MainActor
private final class FakeRunningApps: RunningAppsSource {
    var apps: [IdleAppCandidate] = []
    var front: String?
    var terminated: [pid_t] = []
    var refuses: Set<pid_t> = []

    func runningApps() -> [IdleAppCandidate] { apps }
    func frontmostBundleID() -> String? { front }
    func terminate(pid: pid_t) -> Bool {
        guard !refuses.contains(pid) else { return false }
        terminated.append(pid)
        apps.removeAll { $0.pid == pid }
        return true
    }
}

@MainActor
@Suite("Auto-Quit idle apps")
struct IdleAppMonitorTests {
    private static let minute: UInt64 = 60_000_000_000

    private func monitor(
        _ source: FakeRunningApps, scheduler: ManualScheduler, clock: @escaping () -> UInt64
    ) -> IdleAppMonitor {
        IdleAppMonitor(
            source: source, scheduler: scheduler, log: RecordingLogSink(), clock: clock,
            ownBundleID: "app.flash", ownPID: 1)
    }

    @Test func offSchedulesNothing() {
        let scheduler = ManualScheduler()
        let source = FakeRunningApps()
        let idle = monitor(source, scheduler: scheduler, clock: { 0 })
        idle.apply(AutoQuitSettings(isEnabled: false))
        #expect(scheduler.pending == 0)
        #expect(!idle.isTicking)
        idle.activated("com.apple.Safari")
        #expect(idle.lastActive.isEmpty)
    }

    @Test func quitsOnlyIdleRegularAppsAfterTheTimeout() {
        let scheduler = ManualScheduler()
        var now: UInt64 = 1_000
        let source = FakeRunningApps()
        source.apps = [
            IdleAppCandidate(bundleID: "com.apple.Safari", pid: 10),
            IdleAppCandidate(bundleID: "com.apple.finder", pid: 11),
            IdleAppCandidate(bundleID: "app.flash", pid: 12),
            IdleAppCandidate(bundleID: "com.apple.Music", pid: 13),
            IdleAppCandidate(bundleID: "com.example.agent", pid: 14, isRegular: false),
            IdleAppCandidate(bundleID: "com.apple.TextEdit", pid: 15),
            IdleAppCandidate(bundleID: "com.apple.Notes", pid: 16),
        ]
        source.front = "com.apple.TextEdit"
        let idle = monitor(source, scheduler: scheduler, clock: { now })
        idle.apply(
            AutoQuitSettings(
                isEnabled: true, idleMinutes: 30, excludedApps: ["com.apple.Music"], appTimeouts: ["com.apple.Notes": 5]
            ))
        #expect(scheduler.pending == 1)
        #expect(idle.lastActive["com.apple.Safari"] == 1_000, "first seen at enable, not at zero")

        now += 6 * Self.minute
        scheduler.advance(by: IdleAppMonitor.tick)
        #expect(source.terminated == [16], "Notes has its own 5 minute timeout")

        now += 25 * Self.minute
        scheduler.advance(by: IdleAppMonitor.tick)
        #expect(
            source.terminated == [16, 10], "Safari after 30 minutes; never Finder, Flash, excluded, front or agents")
        #expect(scheduler.pending == 1, "the tick keeps going while on")

        idle.apply(AutoQuitSettings(isEnabled: false))
        #expect(scheduler.pending == 0)
        #expect(idle.lastActive.isEmpty)
    }

    @Test func activationRestartsTheClockAndARefusalWaitsAFullTimeout() {
        let scheduler = ManualScheduler()
        var now: UInt64 = 0
        let source = FakeRunningApps()
        source.apps = [IdleAppCandidate(bundleID: "com.apple.Safari", pid: 10)]
        source.refuses = [10]
        let idle = monitor(source, scheduler: scheduler, clock: { now })
        idle.apply(AutoQuitSettings(isEnabled: true, idleMinutes: 10))
        now += 9 * Self.minute
        idle.activated("com.apple.Safari")
        now += 9 * Self.minute
        idle.check()
        #expect(source.terminated.isEmpty)
        now += 2 * Self.minute
        idle.check()
        #expect(source.terminated.isEmpty, "refused (a save sheet)")
        #expect(idle.lastActive["com.apple.Safari"] == now, "asked again only after another full timeout")
        idle.apply(AutoQuitSettings(isEnabled: false))
    }

    @Test func aClockThatStoppedDuringSleepQuitsNothingOnWake() {
        let scheduler = ManualScheduler()
        let now: UInt64 = 5 * Self.minute
        let source = FakeRunningApps()
        source.apps = [IdleAppCandidate(bundleID: "com.apple.Safari", pid: 10)]
        let idle = monitor(source, scheduler: scheduler, clock: { now })
        idle.apply(AutoQuitSettings(isEnabled: true, idleMinutes: 5))
        // Hours of sleep pass on the wall clock; the uptime clock does not move, so the next tick
        // sees no idle time at all.
        scheduler.advance(by: IdleAppMonitor.tick)
        #expect(source.terminated.isEmpty)
        idle.apply(AutoQuitSettings(isEnabled: false))
    }

    @Test func settingsReadFromTheCore() {
        let core = FakeCore()
        #expect(AutoQuitSettings(core: core) == AutoQuitSettings())
        try? core.setSetting("auto_quit.enabled", "true")
        try? core.setSetting("auto_quit.idle_minutes", "15")
        try? core.setSetting("auto_quit.excluded_apps", #"["com.apple.Music"]"#)
        try? core.setSetting("auto_quit.app_timeouts", #"{ "com.apple.Mail" = "45", bad = "x" }"#)
        let settings = AutoQuitSettings(core: core)
        #expect(settings.isEnabled)
        #expect(settings.idleMinutes == 15)
        #expect(settings.excludedApps == ["com.apple.Music"])
        #expect(settings.appTimeouts == ["com.apple.Mail": 45])
        #expect(settings.timeoutNanos(for: "com.apple.Mail") == 45 * Self.minute)
        #expect(settings.timeoutNanos(for: "other") == 15 * Self.minute)
    }
}

// MARK: Stage Manager

@Suite("Stage Manager inset")
struct StageManagerInsetTests {
    private let screen = WindowScreen(
        frame: WindowRect(x: 0, y: 0, width: 1512, height: 982),
        visible: WindowRect(x: 0, y: 33, width: 1512, height: 949), scale: 2)

    @Test func leavesScreensAloneUnlessTheStripIsShown() {
        let cases: [(Bool, Bool, Bool)] = [(false, true, false), (true, false, false), (true, true, true)]
        for (enabled, active, autoHide) in cases {
            let out = ScreenCoordinates.applyingStageManagerInset(
                screens: [screen], enabled: enabled, stageManagerActive: active, autoHide: autoHide, dockOnLeft: false)
            #expect(out == [screen])
        }
    }

    @Test func insetsFromTheLeftOrFromTheRightWithTheDockOnTheLeft() {
        let left = ScreenCoordinates.applyingStageManagerInset(
            screens: [screen], enabled: true, stageManagerActive: true, autoHide: false, dockOnLeft: false,
            stripWidth: 190)
        #expect(left[0].visible == WindowRect(x: 190, y: 33, width: 1322, height: 949))
        #expect(left[0].frame == screen.frame)
        let right = ScreenCoordinates.applyingStageManagerInset(
            screens: [screen], enabled: true, stageManagerActive: true, autoHide: false, dockOnLeft: true,
            stripWidth: 190)
        #expect(right[0].visible == WindowRect(x: 0, y: 33, width: 1322, height: 949))
    }

    @Test func aTinyScreenKeepsAtLeastOnePoint() {
        let tiny = WindowScreen(
            frame: WindowRect(x: 0, y: 0, width: 100, height: 100),
            visible: WindowRect(x: 0, y: 0, width: 100, height: 100), scale: 1)
        let out = ScreenCoordinates.applyingStageManagerInset(
            screens: [tiny], enabled: true, stageManagerActive: true, autoHide: false, dockOnLeft: false)
        #expect(out[0].visible.width == 1)
    }
}

// MARK: per-app paste

@MainActor
@Suite("Per-app paste keys")
struct AppPasteModeTests {
    @Test func resolvesRulesForTheFrontApp() {
        let rules = ["com.apple.Terminal": "ctrl_shift_v", "com.apple.Notes": "cmd_shift_v", "x": "bogus"]
        #expect(AppPasteMode.resolve(rules: rules, bundleID: "com.apple.Terminal") == .ctrlShiftV)
        #expect(AppPasteMode.resolve(rules: rules, bundleID: "com.apple.Notes") == .cmdShiftV)
        #expect(AppPasteMode.resolve(rules: rules, bundleID: "x") == .cmdV)
        #expect(AppPasteMode.resolve(rules: rules, bundleID: nil) == .cmdV)
    }

    @Test func eachModePostsItsOwnKeys() {
        let expected: [(AppPasteMode, CGEventFlags)] = [
            (.cmdV, .maskCommand), (.cmdShiftV, [.maskCommand, .maskShift]), (.ctrlShiftV, [.maskControl, .maskShift]),
        ]
        for (mode, flags) in expected {
            let f = PasteFixture()
            f.poster.heldUntil = .zero
            f.paster.pasteModeResolver = { mode }
            #expect(f.paster.paste("hello", restore: false) == .started)
            #expect(f.poster.posted.count == 2)
            #expect(f.poster.posted.allSatisfy { $0.key.flags == flags && $0.key.keyCode == UInt16(kVK_ANSI_V) })
        }
    }

    @Test func typeModeTypesWithoutTouchingTheClipboard() {
        let f = PasteFixture()
        let typer = RecordingPoster()
        f.paster.typer = typer
        f.paster.pasteModeResolver = { .type }
        var after = 0
        #expect(f.paster.paste("hé", restore: true, afterPost: { after += 1 }) == .started)
        #expect(f.pasteboard.writes.isEmpty)
        #expect(f.pasteboard.reads == 0)
        #expect(f.poster.posted.isEmpty)
        #expect(typer.posted.map(\.unicode) == [[0x68], [0x68], [0xE9], [0xE9]])
        #expect(typer.posted.allSatisfy { $0.flags.isEmpty })
        #expect(after == 1)
    }

    @Test func typeModeFallsBackToCommandVForHugeTextOrNoTyper() {
        let f = PasteFixture()
        f.poster.heldUntil = .zero
        let typer = RecordingPoster()
        f.paster.typer = typer
        f.paster.pasteModeResolver = { .type }
        let huge = String(repeating: "a", count: EventPaster.typeScalarLimit + 1)
        #expect(f.paster.paste(huge, restore: false) == .started)
        #expect(typer.posted.isEmpty)
        #expect(f.pasteboard.writes.map(\.text) == [huge])
        #expect(f.poster.posted.allSatisfy { $0.key.flags == .maskCommand })

        let g = PasteFixture()
        g.poster.heldUntil = .zero
        g.paster.pasteModeResolver = { .type }
        #expect(g.paster.paste("short", restore: false) == .started)
        #expect(g.pasteboard.writes.map(\.text) == ["short"])
    }

    @Test func typeModeStillNeedsThePermission() {
        let f = PasteFixture(granted: false)
        let typer = RecordingPoster()
        f.paster.typer = typer
        f.paster.pasteModeResolver = { .type }
        #expect(f.paster.paste("x", restore: false) == .needsAccess)
        #expect(typer.posted.isEmpty)
    }
}

// MARK: favicons

private final class FakeFaviconFetcher: FaviconFetcher, @unchecked Sendable {
    private let state = Mutex<[URL]>([])
    let data: Data?
    var urls: [URL] { state.withLock { $0 } }

    init(data: Data?) { self.data = data }

    func fetch(_ url: URL) async -> Data? {
        state.withLock { $0.append(url) }
        return data
    }
}

@MainActor
@Suite("Quicklink favicons")
struct FaviconCacheTests {
    private static func pngData() -> Data {
        let image = NSImage(size: NSSize(width: 4, height: 4))
        image.lockFocus()
        NSColor.red.setFill()
        NSRect(x: 0, y: 0, width: 4, height: 4).fill()
        image.unlockFocus()
        let rep = NSBitmapImageRep(data: image.tiffRepresentation!)!
        return rep.representation(using: .png, properties: [:])!
    }

    private static func folder() -> URL {
        FileManager.default.temporaryDirectory.appending(path: "flash-favicons-\(UUID().uuidString)")
    }

    @Test func hostsArePublicNamesOnly() {
        #expect(FaviconHost.host(fromTemplate: "https://www.google.com/search?q={query}") == "www.google.com")
        #expect(FaviconHost.host(fromTemplate: "http://user:pw@Example.COM:8080/x") == "example.com")
        #expect(FaviconHost.host(fromTemplate: "https://192.168.1.10/admin") == nil)
        #expect(FaviconHost.host(fromTemplate: "https://localhost:3000") == nil)
        #expect(FaviconHost.host(fromTemplate: "https://nas.local/") == nil)
        #expect(FaviconHost.host(fromTemplate: "https://[::1]/") == nil)
        #expect(FaviconHost.host(fromTemplate: "https://{query}.example.com") == nil)
        #expect(FaviconHost.host(fromTemplate: "file:///Users/me") == nil)
        #expect(FaviconHost.host(fromTemplate: "plain text without a scheme") == nil)
        #expect(FaviconHost.fileName(for: "example.com").hasSuffix(".png"))
        #expect(!FaviconHost.fileName(for: "example.com").contains("example"))
    }

    @Test func providerURLs() {
        #expect(
            FaviconProvider.duckduckgo.requestURL(host: "example.com")?.absoluteString
                == "https://icons.duckduckgo.com/ip3/example.com.ico")
        #expect(
            FaviconProvider.google.requestURL(host: "example.com")?.absoluteString
                == "https://www.google.com/s2/favicons?domain=example.com&sz=64")
        #expect(FaviconProvider.off.requestURL(host: "example.com") == nil)
        #expect(FaviconProvider(setting: "nope") == .off)
    }

    @Test func offNeverFetches() async {
        let fetcher = FakeFaviconFetcher(data: Self.pngData())
        let cache = FaviconCache(folder: Self.folder(), fetcher: fetcher)
        #expect(cache.image(forURLTemplate: "https://example.com/{query}") == nil)
        await cache.settle()
        #expect(fetcher.urls.isEmpty)
        #expect(cache.loadCount == 0)
    }

    @Test func fetchesOnceCachesInMemoryAndOnDisk() async {
        let folder = Self.folder()
        defer { try? FileManager.default.removeItem(at: folder) }
        let fetcher = FakeFaviconFetcher(data: Self.pngData())
        let cache = FaviconCache(folder: folder, fetcher: fetcher)
        cache.provider = .duckduckgo
        var ready = 0
        cache.onImageReady = { ready += 1 }
        #expect(cache.image(forURLTemplate: "https://example.com/a") == nil, "a miss never waits")
        #expect(cache.image(forURLTemplate: "https://example.com/b") == nil)
        await cache.settle()
        #expect(fetcher.urls.count == 1)
        #expect(ready == 1)
        #expect(cache.image(forURLTemplate: "https://example.com/c") != nil)
        let file = folder.appending(path: FaviconHost.fileName(for: "example.com"))
        #expect(FileManager.default.fileExists(atPath: file.path))

        let second = FaviconCache(folder: folder, fetcher: fetcher)
        second.provider = .google
        _ = second.image(forURLTemplate: "https://example.com")
        await second.settle()
        #expect(fetcher.urls.count == 1, "the disk copy answers without the network")
        #expect(second.image(forURLTemplate: "https://example.com") != nil)
    }

    @Test func aFailedHostIsNotRetriedUntilTheProviderChanges() async {
        let fetcher = FakeFaviconFetcher(data: nil)
        let cache = FaviconCache(folder: Self.folder(), fetcher: fetcher)
        cache.provider = .google
        _ = cache.image(forURLTemplate: "https://nowhere.example")
        await cache.settle()
        _ = cache.image(forURLTemplate: "https://nowhere.example")
        await cache.settle()
        #expect(fetcher.urls.count == 1)
        cache.provider = .duckduckgo
        _ = cache.image(forURLTemplate: "https://nowhere.example")
        await cache.settle()
        #expect(fetcher.urls.count == 2)
    }
}

// MARK: launcher, quicklink prefill, layouts

@MainActor
@Suite("Launcher ergonomics")
struct LauncherErgonomicsTests {
    @Test func prefillFillsOnlyAnEmptyFirstTextArgument() {
        let strip = ArgumentStripView(frame: .zero)
        strip.configure(arguments: [ArgumentSpec(name: "query"), ArgumentSpec(name: "lang")])
        let long = "  " + String(repeating: "x", count: 300) + "\n"
        #expect(strip.prefillFirstEmpty(long))
        #expect(strip.values()[0].count == ArgumentStripView.prefillMaxCharacters)
        #expect(!strip.prefillFirstEmpty("again"), "a filled field is kept")

        strip.configure(arguments: [ArgumentSpec(name: "q", defaultValue: "swift")])
        #expect(!strip.prefillFirstEmpty("text"))
        strip.configure(arguments: [ArgumentSpec(name: "q", options: ["a", "b"])])
        #expect(!strip.prefillFirstEmpty("text"))
        strip.configure(arguments: [ArgumentSpec(name: "q")])
        #expect(!strip.prefillFirstEmpty("   \n"))
    }

    @Test func escapeBehaviorDefaultsToBack() {
        #expect(!LauncherOptions().escapeCloses)
        #expect(LauncherOptions(escapeCloses: true).escapeCloses)
    }

    @Test func savedLayoutNamesCountUp() {
        #expect(WindowLayoutNaming.nextName(existing: []) == "Saved Layout 1")
        #expect(
            WindowLayoutNaming.nextName(existing: ["Saved Layout 2", "Work", "Saved Layout x"]) == "Saved Layout 3")
        #expect(WindowLayoutNaming.savedMessage(windows: 1) == "Saved layout with 1 window")
        #expect(WindowLayoutNaming.savedMessage(windows: 3) == "Saved layout with 3 windows")
    }
}

// MARK: notes

@MainActor
@Suite("Notes ergonomics")
struct NotesErgonomicsTests {
    private func liveCore() throws -> (Core, URL) {
        let dir = FileManager.default.temporaryDirectory.appending(path: "flash-m1-notes-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return (try Core(dataDirectory: dir, features: [.notes], onEvent: { _ in }), dir)
    }

    private func day() -> Date {
        Calendar.current.date(from: DateComponents(year: 2026, month: 12, day: 12, hour: 9)) ?? Date()
    }

    @Test func dailyNoteIsCreatedOnceThenReopened() throws {
        let (core, dir) = try liveCore()
        defer { try? FileManager.default.removeItem(at: dir) }
        let model = NotesWindowModel(core: core, scheduler: ManualScheduler(), now: { self.day() })
        model.reloadFromCore()
        model.openOrCreateDailyNote()
        #expect(model.draftTitle == "2026-12-12")
        let firstID = model.selectedNoteID
        #expect(firstID != nil)
        model.reloadFromCore()
        model.openOrCreateDailyNote()
        #expect(model.selectedNoteID == firstID)
        #expect(try core.notesList().filter { $0.title == "2026-12-12" }.count == 1)
    }

    private func task(_ id: String, done: Bool) -> FlashTaskItem {
        FlashTaskItem(
            id: id, title: id, notes: "", priority: .none, dueDate: "", isCompleted: done, completedAtMs: 0,
            createdAtMs: 0, updatedAtMs: 0)
    }

    @Test func movingCheckedTasksDownKeepsThemBelowOpenOnes() {
        let tasks = [task("1", done: true), task("2", done: false), task("3", done: true), task("4", done: false)]
        #expect(NotesWindowModel.orderedForAll(tasks, moveCheckedDown: false).map(\.id) == ["2", "4"])
        #expect(NotesWindowModel.orderedForAll(tasks, moveCheckedDown: true).map(\.id) == ["2", "4", "1", "3"])
    }

    @Test func settingsTogglesPersistThroughTheCore() {
        let core = FakeCore()
        let model = NotesWindowModel(core: core, scheduler: ManualScheduler())
        model.reloadSettings()
        #expect(!model.hideWhenSharing)
        var told: [Bool] = []
        model.onHideWhenSharingChanged = { told.append($0) }
        model.setHideWhenSharing(true)
        model.setMoveCheckedTasksDown(true)
        #expect(model.hideWhenSharing)
        #expect(model.moveCheckedTasksDown)
        #expect(told == [true])
        #expect((try? core.setting("notes.hide_when_sharing")) == "true")
        #expect((try? core.setting("notes.move_checked_tasks_down")) == "true")
    }
}

// MARK: settings model and Accessibility refresh

@MainActor
@Suite("Ergonomics settings model")
struct ErgonomicsSettingsModelTests {
    @Test func writesGoThroughTheCoreAndRefusalsKeepTheOldValue() {
        let core = FakeCore()
        let model = ErgonomicsSettingsModel(core: core)
        #expect(!model.hyperEnabled)
        #expect(model.autoQuitMinutes == 30)
        #expect(model.faviconProvider == .off)
        #expect(model.passSelectedText)
        #expect(!model.escapeCloses)

        #expect(model.hyperCarbonMask == nil)
        model.setHyperEnabled(true)
        model.setHyperTapAction(.capsLock)
        #expect(model.hyperCarbonMask == HyperModifiers.carbonMask(includeShift: true), "the keycaps follow at once")
        model.setEscapeCloses(true)
        model.setFaviconProvider(.duckduckgo)
        model.setAutoQuitMinutes(60)
        #expect((try? core.setting("hyperkey.enabled")) == "true")
        #expect((try? core.setting("hyperkey.tap_action")) == "\"caps_lock\"")
        #expect((try? core.setting("launcher.escape_behavior")) == "\"close\"")
        #expect((try? core.setting("quicklinks.favicon_provider")) == "\"duckduckgo\"")
        #expect((try? core.setting("auto_quit.idle_minutes")) == "60")

        model.excludedInput = " com.apple.Music "
        model.addExcludedApp()
        model.excludedInput = "com.apple.Music"
        model.addExcludedApp()
        #expect(model.excludedApps == ["com.apple.Music"])
        model.removeExcludedApp("com.apple.Music")
        #expect(model.excludedApps.isEmpty)

        model.pasteBundleInput = "com.apple.Terminal"
        model.pasteModeInput = .ctrlShiftV
        model.addPasteRule()
        #expect(model.pasteRules == [PasteShortcutRule(bundleID: "com.apple.Terminal", mode: .ctrlShiftV)])
        #expect(model.pasteBundleInput.isEmpty)
        model.removePasteRule("com.apple.Terminal")
        #expect(model.pasteRules.isEmpty)

        core.state.withLock { $0.failNextWrite = FlashError(kind: .invalidArgument, message: "no") }
        model.setPassSelectedText(false)
        #expect(model.passSelectedText, "refused write keeps the old value")
        #expect(model.errorText == "no")
    }

    @Test func restartReachesTheController() {
        let model = ErgonomicsSettingsModel(core: FakeCore())
        var restarts = 0
        model.onRestartHyperKey = { restarts += 1 }
        model.restartHyperKey()
        #expect(restarts == 1)
    }

    @Test func windowSettingsReadAndWriteTheNewKeys() {
        let core = FakeCore()
        let windows = WindowSettingsModel(core: core)
        #expect(windows.screenGap == 0)
        #expect(windows.respectStageManager)
        windows.setScreenGap(80)
        windows.setRespectStageManager(false)
        #expect(windows.screenGap == 64)
        #expect((try? core.setting("windows.screen_gap")) == "64")
        #expect((try? core.setting("windows.respect_stage_manager")) == "false")
    }
}

@MainActor
@Suite("Accessibility live refresh")
struct AccessibilityLiveRefreshTests {
    @Test func theDistributedNoticeRereadsTheGrantOnceWhileShown() {
        let access = FakeAccess(granted: false)
        let prompts = PermissionPrompts(access: access, gate: PostEventGate(access: access))
        let center = NotificationCenter()
        let scheduler = ManualScheduler()
        let platform = FakePlatform()
        let model = AppActionsSettingsModel(
            listedCommands: { [] },
            reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler), prompts: prompts,
            notificationCenter: NotificationCenter(), distributedCenter: center,
            refreshLater: { delay, work in scheduler.schedule(after: delay, work) })
        center.post(name: AppActionsSettingsModel.accessibilityAPINotification, object: nil)
        #expect(scheduler.pending == 0, "not observed while hidden")

        model.onAppear()
        #expect(!model.isAccessibilityGranted)
        access.granted = true
        center.post(name: AppActionsSettingsModel.accessibilityAPINotification, object: nil)
        center.post(name: AppActionsSettingsModel.accessibilityAPINotification, object: nil)
        #expect(!model.isAccessibilityGranted, "waits for TCC to commit")
        scheduler.advance(by: AppActionsSettingsModel.accessibilityRefreshDelay)
        #expect(model.isAccessibilityGranted)

        model.onDisappear()
        access.granted = false
        center.post(name: AppActionsSettingsModel.accessibilityAPINotification, object: nil)
        scheduler.advance(by: AppActionsSettingsModel.accessibilityRefreshDelay)
        #expect(model.isAccessibilityGranted, "removed on disappear")
    }
}

@MainActor
@Suite("Escape key behavior")
struct EscapeBehaviorTests {
    private func esc(_ f: ControllerFixture) {
        _ = f.controller.control(
            f.controller.content.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.cancelOperation(_:)))
    }

    @Test func backStepsOutOfAScopeFirst() {
        let f = ControllerFixture()
        f.controller.frontAppName = { "TextEdit" }
        f.controller.show()
        f.controller.enterClipboardScope()
        esc(f)
        #expect(f.session.scope == .root)
        #expect(f.controller.isShown, "the default keeps the window")
    }

    @Test func closeHidesFromInsideAScopeAndResetsToRoot() {
        let f = ControllerFixture()
        f.controller.applyLauncherOptions(LauncherOptions(escapeCloses: true))
        f.controller.frontAppName = { "TextEdit" }
        f.controller.show()
        f.controller.enterClipboardScope()
        f.controller.content.field.stringValue = "typed"
        esc(f)
        #expect(!f.controller.isShown)
        #expect(f.session.scope == .root)
        #expect(f.controller.content.field.stringValue.isEmpty)
    }
}

@MainActor
@Suite("Ergonomics commands in the app")
struct ErgonomicsCommandRoutingTests {
    @Test func theNewCommandsRouteAndTheFeaturesStayIdleWhileOff() throws {
        let scratch = Scratch("m1-commands")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", scratch.url.appending(path: "timing.log").path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let hyper = try #require(delegate.hyperKey)
        #expect(!hyper.settings.isEnabled)
        #expect(!hyper.diagnostics.isEventTapActive)
        #expect(delegate.idleApps?.isTicking == false)

        delegate.runFlashCommand("notes_daily")
        let notes = try #require(delegate.notesWindow?.model)
        #expect(notes.draftTitle == NotesWindowModel.formatISODate(Date()))
        delegate.notesWindow?.close()

        delegate.runFlashCommand("auto_quit_settings")
        #expect(delegate.settingsModel?.page == .advanced)

        delegate.runFlashCommand("windows_save_layout")
    }
}
