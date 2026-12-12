import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class FocusStatusItem: StatusItemHandle {
    var title = ""
    var image: NSImage?
    var menu: NSMenu?
}

@MainActor
private final class FocusStatusBar: StatusBarAccess {
    private(set) var made: [FocusStatusItem] = []
    private(set) var removed = 0

    func makeItem() -> any StatusItemHandle {
        let item = FocusStatusItem()
        made.append(item)
        return item
    }

    func removeItem(_ item: any StatusItemHandle) {
        removed += 1
    }
}

/// A scripted session in the core's JSON spelling.
private func stateJSON(
    _ status: String, mode: String = "block", remaining: Int = 1500, snooze: String = "5m", apps: [String] = [],
    restore: [[String: String]] = [], pairDimmer: Bool = false, pairAmbient: Bool = false, pairPomodoro: Bool = false
) -> String {
    FocusJSON.encode([
        "status": status, "categoryId": "deep", "categoryName": "Deep Work", "mode": mode,
        "remainingSeconds": remaining, "snoozeRemainingSeconds": 0, "snoozePolicy": snooze, "apps": apps, "urls": [],
        "restoreApps": restore, "pairDimmer": pairDimmer, "pairAmbient": pairAmbient, "pairPomodoro": pairPomodoro,
        "statusTitle": "Focus: Deep Work", "statusSubtitle": "Blocking \(apps.count) apps",
    ])
}

private func transitionJSON(_ state: String, restore: [[String: String]] = [], completed: Bool? = nil) -> String {
    var object: [String: Any] = [
        "restoreApps": restore,
        "state":
            (try? JSONSerialization.jsonObject(
                with: Data(state.utf8))) ?? [:],
    ]
    if let completed { object["completed"] = completed }
    return FocusJSON.encode(object)
}

@MainActor
private struct FocusFixture {
    let core = FakeCore()
    let apps = RecordingFocusAppControl(front: "com.apple.Terminal")
    let timers = ManualTimers()
    let bar = FocusStatusBar()
    let focus: FocusController
    var statuses: [String] { statusBox.lines }
    let statusBox = StatusBox()
    let tools = ToolBox()

    final class StatusBox { var lines: [String] = [] }
    final class ToolBox {
        var dimmer = false
        var ambient = false
        var pomodoro = false
        var dimmerSets: [Bool] = []
        var ambientSets: [Bool] = []
        var pomodoroSets: [Bool] = []
    }

    init() {
        let tools = self.tools
        focus = FocusController(
            core: core, apps: apps, timers: timers, statusHost: StatusItemHost(bar: bar), log: RecordingLogSink(),
            pairing: FocusPairing(
                isDimmerOn: { tools.dimmer },
                setDimmer: {
                    tools.dimmer = $0
                    tools.dimmerSets.append($0)
                },
                isAmbientOn: { tools.ambient },
                setAmbient: {
                    tools.ambient = $0
                    tools.ambientSets.append($0)
                },
                isPomodoroOn: { tools.pomodoro },
                setPomodoro: {
                    tools.pomodoro = $0
                    tools.pomodoroSets.append($0)
                }),
            ownBundleID: "app.flash")
        let box = statusBox
        focus.onStatus = { box.lines.append($0) }
    }

    func reply(_ op: String, _ json: String) {
        core.state.withLock { $0.focusReplies[op] = json }
    }
}

@MainActor
@Suite struct FocusTests {
    // MARK: Enforcement

    @Test func blockModeClosesABlockedAppAndRecordsItForRestore() throws {
        let f = FocusFixture()
        f.reply("should_block", "{\"blocked\":false}")
        f.reply("start", stateJSON("active", apps: ["com.hnc.Discord"]))
        f.focus.start(categoryID: "deep")
        #expect(f.apps.enforced.isEmpty, "the front app (Terminal) was not blocked")

        f.reply("should_block", "{\"blocked\":true}")
        f.focus.appActivated("com.hnc.Discord")
        #expect(f.apps.enforced == ["com.hnc.Discord"])
        let pushed = f.core.focusCommands(op: "push_terminated")
        #expect(pushed.count == 1)
        #expect(pushed.first?.contains("\"app_id\":\"com.hnc.Discord\"") == true)
        #expect(f.focus.closedThisSession.map(\.appID) == ["com.hnc.Discord"])
        #expect(f.statuses.contains("Focus closed com.hnc.Discord"))
    }

    @Test func flashItselfAndPausedOrSnoozedSessionsAreNeverEnforced() {
        let f = FocusFixture()
        f.reply("should_block", "{\"blocked\":true}")
        f.reply("start", stateJSON("paused"))
        f.focus.start()
        f.focus.appActivated("com.hnc.Discord")
        f.reply("resume", stateJSON("snoozed"))
        f.focus.pauseOrResume()
        f.focus.appActivated("com.hnc.Discord")
        #expect(f.apps.enforced.isEmpty)
        f.reply("resume", stateJSON("active"))
        f.focus.pauseOrResume()
        #expect(f.apps.enforced == ["com.apple.Terminal"], "back to active re-checks the front app")
        f.focus.appActivated("app.flash")
        #expect(f.apps.enforced == ["com.apple.Terminal"])
    }

    @Test func anAppThatRefusesToQuitIsHiddenAndNotQueuedForRestore() {
        let f = FocusFixture()
        f.apps.refusesQuit = ["com.apple.Music"]
        f.reply("should_block", "{\"blocked\":true}")
        f.reply("start", stateJSON("active"))
        f.focus.start()
        f.focus.appActivated("com.apple.Music")
        #expect(f.focus.closedThisSession.map(\.appID) == ["com.apple.Terminal"])
        #expect(f.statuses.contains("Focus hid com.apple.Music"))
        #expect(f.core.focusCommands(op: "push_terminated").count == 1)
    }

    /// Allow mode against the real core: only the listed app may stay; Flash and system apps are
    /// never blocked.
    @Test func allowModeAgainstTheRealCore() throws {
        let scratch = Scratch("focus-allow")
        let core = try realCore(scratch, box: SessionBox())
        let apps = RecordingFocusAppControl(front: "com.apple.dt.Xcode")
        let focus = FocusController(
            core: core, apps: apps, timers: ManualTimers(), statusHost: nil, log: RecordingLogSink(),
            ownBundleID: "app.flash")
        let reply = try core.focusCommandJSON(
            FocusJSON.command(
                "start", ["name": "Ship", "mode": "allow", "apps": ["com.apple.dt.Xcode"], "duration_min": 30]))
        #expect(FocusJSON.decode(FocusSessionState.self, reply)?.mode == .allow)
        focus.coreChanged()
        #expect(focus.state.status == .active)
        #expect(apps.enforced.isEmpty, "the allowed front app stays")
        focus.appActivated("com.hnc.Discord")
        focus.appActivated("com.apple.finder")
        #expect(apps.enforced == ["com.hnc.Discord"], "Finder is a protected system app")
        let state = try #require(FocusJSON.decode(FocusSessionState.self, try core.focusStateJSON()))
        #expect(state.restoreApps.map(\.appID) == ["com.hnc.Discord"], "push_terminated reached the core")
        _ = try core.focusCommandJSON(FocusJSON.command("complete"))
    }

    // MARK: Restore

    @Test func completeReopensTheCoresRestoreListOnce() {
        let f = FocusFixture()
        f.reply("start", stateJSON("active"))
        f.reply("should_block", "{\"blocked\":false}")
        f.focus.start()
        let app = ["app_id": "com.hnc.Discord", "launch_path": "/Applications/Discord.app", "name": "Discord"]
        f.reply("complete", transitionJSON(stateJSON("idle"), restore: [app]))
        f.focus.complete()
        #expect(f.apps.relaunched.map(\.appID) == ["com.hnc.Discord"])
        #expect(f.apps.relaunched.first?.launchPath == "/Applications/Discord.app")
        f.core.state.withLock { $0.focusState = stateJSON("idle") }
        f.focus.coreChanged()
        #expect(f.apps.relaunched.count == 1, "a later idle read changes nothing")
    }

    /// Another read saw the timer run out first, so the core's list is gone: the local mirror
    /// still reopens what Focus closed.
    @Test func expiryObservedElsewhereStillRestoresFromTheMirror() {
        let f = FocusFixture()
        f.reply("start", stateJSON("active"))
        f.reply("should_block", "{\"blocked\":true}")
        f.focus.start()
        f.focus.appActivated("com.hnc.Discord")
        f.core.state.withLock { $0.focusState = stateJSON("idle") }
        f.focus.coreChanged()
        #expect(Set(f.apps.relaunched.map(\.appID)) == ["com.apple.Terminal", "com.hnc.Discord"])
        f.reply("tick", transitionJSON(stateJSON("idle"), completed: false))
        f.focus.tick()
        #expect(f.apps.relaunched.count == 2)
    }

    @Test func restoreOffKeepsClosedAppsClosed() {
        let f = FocusFixture()
        f.core.state.withLock { $0.settings["focus.restore_terminated_apps"] = "false" }
        f.reply("start", stateJSON("active"))
        f.reply("should_block", "{\"blocked\":true}")
        f.focus.start()
        f.reply("tick", transitionJSON(stateJSON("idle"), completed: true))
        f.focus.tick()
        #expect(f.apps.relaunched.isEmpty)
    }

    // MARK: Snooze, ticker, status item

    @Test func snoozeOffersOnlyLengthsThePolicyAllows() {
        #expect(FocusSnoozePolicy.none.offeredMinutes.isEmpty)
        #expect(FocusSnoozePolicy.threeMinutes.offeredMinutes == [1, 3])
        #expect(FocusSnoozePolicy.tenMinutes.offeredMinutes == [1, 3, 5, 10])
        let f = FocusFixture()
        f.reply("start", stateJSON("active", snooze: "3m"))
        f.focus.start()
        #expect(f.focus.menuTitles.contains("Snooze 3 min"))
        #expect(!f.focus.menuTitles.contains("Snooze 5 min"))
        f.reply("snooze", stateJSON("snoozed", snooze: "3m"))
        f.focus.snooze(minutes: 3)
        #expect(f.core.focusCommands(op: "snooze").first?.contains("\"minutes\":3") == true)
        #expect(f.focus.state.status == .snoozed)
        #expect(f.focus.menuSnapshot?.line.hasPrefix("Focus Snoozed") == true)
    }

    @Test func strictPolicyRefusalShowsTheCoresMessage() {
        let f = FocusFixture()
        f.reply("start", stateJSON("active", snooze: "none"))
        f.focus.start()
        f.core.state.withLock {
            $0.focusFailures["snooze"] = FlashError(kind: .invalidArgument, message: "snooze disabled")
        }
        f.focus.snooze(minutes: 1)
        #expect(f.focus.state.status == .active)
        #expect(f.statuses.last == "snooze disabled")
    }

    @Test func theHeartbeatAndStatusItemLiveOnlyWhileASessionRuns() {
        let f = FocusFixture()
        #expect(f.timers.live.isEmpty, "idle Focus holds no timer")
        f.reply("start", stateJSON("active", remaining: 754))
        f.focus.start()
        #expect(f.timers.live.count == 1)
        #expect(f.timers.live.first?.interval == .seconds(1))
        #expect(f.bar.made.count == 1)
        #expect(f.bar.made.first?.title == "12:34")
        f.reply("tick", transitionJSON(stateJSON("active", remaining: 753), completed: false))
        f.timers.fire()
        #expect(f.bar.made.first?.title == "12:33")
        f.reply("tick", transitionJSON(stateJSON("idle"), completed: true))
        f.timers.fire()
        #expect(f.timers.live.isEmpty)
        #expect(f.bar.removed == 1)
        #expect(f.focus.menuSnapshot == nil)
    }

    @Test func theCountdownSettingHidesTheStatusItem() {
        let f = FocusFixture()
        f.core.state.withLock { $0.settings["focus.show_menubar_countdown"] = "false" }
        f.reply("start", stateJSON("active"))
        f.focus.start()
        #expect(f.bar.made.isEmpty)
        #expect(f.timers.live.count == 1, "the session still ticks")
    }

    @Test func menuSnapshotFollowsTheSession() {
        let f = FocusFixture()
        var snapshots: [FocusMenuSnapshot?] = []
        f.focus.onMenuSnapshot = { snapshots.append($0) }
        f.reply("start", stateJSON("active", remaining: 65))
        f.focus.start()
        #expect(snapshots.last??.line == "Focus \u{00B7} Deep Work \u{00B7} 01:05")
        f.reply("pause", stateJSON("paused", remaining: 65))
        f.focus.pauseOrResume()
        #expect(snapshots.last??.isPaused == true)
        #expect(f.focus.menuTitles.contains("Resume Focus"))
        f.reply("complete", transitionJSON(stateJSON("idle")))
        f.focus.complete()
        #expect(snapshots.last == .some(nil))
    }

    // MARK: Pairing

    @Test func pairingTurnsOnlyItsOwnToolsOffAgain() {
        let f = FocusFixture()
        f.tools.ambient = true
        f.reply("start", stateJSON("active", pairDimmer: true, pairAmbient: true, pairPomodoro: true))
        f.focus.start()
        #expect(f.focus.pairedByFocus == [.dimmer, .pomodoro], "ambient was already playing")
        #expect(f.tools.dimmer && f.tools.pomodoro && f.tools.ambient)
        f.reply("complete", transitionJSON(stateJSON("idle")))
        f.focus.complete()
        #expect(f.tools.dimmerSets == [true, false])
        #expect(f.tools.pomodoroSets == [true, false])
        #expect(f.tools.ambientSets.isEmpty, "the user's own ambient noise keeps playing")
        #expect(f.focus.pairedByFocus.isEmpty)
    }

    @Test func anAdoptedSessionIsNotPairedAgain() {
        let f = FocusFixture()
        f.core.state.withLock { $0.focusState = stateJSON("active", pairDimmer: true) }
        f.focus.adoptPersistedSession()
        #expect(f.focus.isRunning)
        #expect(f.focus.isTicking)
        #expect(f.tools.dimmerSets.isEmpty)
    }

    // MARK: Focus filter

    @Test func theFilterBridgeCarriesItsRequestAndEndsOnlyItsOwnSession() throws {
        let center = NotificationCenter()
        var received: FocusFilterRequest?
        let token = center.addObserver(forName: FocusFilterBridge.notification, object: nil, queue: nil) { note in
            received = FocusFilterBridge.request(from: note)
        }
        defer { center.removeObserver(token) }
        FocusFilterBridge.post(FocusFilterRequest(isOn: true, categoryID: "deep"), center: center)
        #expect(received == FocusFilterRequest(isOn: true, categoryID: "deep"))
        FocusFilterBridge.post(FocusFilterRequest(isOn: false, categoryID: ""), center: center)
        #expect(received == FocusFilterRequest(isOn: false, categoryID: nil))

        let f = FocusFixture()
        f.reply("start", stateJSON("active"))
        f.reply("complete", transitionJSON(stateJSON("idle")))
        f.reply("categories_list", "[{\"id\":\"deep\",\"name\":\"Deep Work\",\"mode\":\"block\"}]")
        f.focus.start()
        f.focus.applyFilter(FocusFilterRequest(isOn: false))
        #expect(f.focus.isRunning, "a session the user started is not ended by the system Focus")
        f.focus.complete()
        f.focus.applyFilter(FocusFilterRequest(isOn: true, categoryID: "deep"))
        #expect(f.core.focusCommands(op: "start").last?.contains("\"category_id\":\"deep\"") == true)
        f.focus.applyFilter(FocusFilterRequest(isOn: false))
        #expect(!f.focus.isRunning)
    }

    // MARK: Real core JSON and settings

    @Test func theRealCoresStateDecodesIntoTheTypedPayload() throws {
        let scratch = Scratch("focus-json")
        let core = try realCore(scratch, box: SessionBox())
        let idle = try #require(FocusJSON.decode(FocusSessionState.self, try core.focusStateJSON()))
        #expect(idle.status == .idle)
        let started = try #require(
            FocusJSON.decode(
                FocusSessionState.self,
                try core.focusCommandJSON(FocusJSON.command("start", ["duration_min": 10, "pair_dimmer": true]))))
        #expect(started.status == .active)
        #expect(started.pairDimmer)
        #expect(started.remainingSeconds > 590 && started.remainingSeconds <= 600)
        #expect(!started.categoryName.isEmpty)
        let toggled = try #require(
            FocusJSON.decode(FocusTransition.self, try core.focusCommandJSON(FocusJSON.command("toggle"))))
        #expect(toggled.action == "completed")
        #expect(toggled.state.status == .idle)
    }

    @Test func categoriesCrudExportAndImportThroughTheSettingsModel() throws {
        let scratch = Scratch("focus-categories")
        let core = try realCore(scratch, box: SessionBox())
        let model = FocusSettingsModel(core: core)
        let seeded = model.categories.count
        #expect(seeded > 0, "the core seeds starter categories")
        model.newCategory()
        model.editing?.name = "Release Crunch"
        model.editing?.mode = .allow
        model.appInput = "com.apple.TextEdit"
        model.addApp()
        model.addApp("com.apple.textedit")
        model.urlInput = "docs.example.com"
        model.addURL()
        model.saveEditing()
        #expect(model.errorText == nil)
        let writing = try #require(model.categories.first { $0.name == "Release Crunch" })
        #expect(writing.mode == .allow)
        #expect(writing.apps == ["com.apple.TextEdit"], "the same app is not added twice")
        #expect(writing.urls == ["docs.example.com"])

        let exported = try #require(model.exportJSON())
        model.delete(writing)
        #expect(model.categories.count == seeded)
        #expect(model.importJSON(exported))
        #expect(model.categories.contains { $0.name == "Release Crunch" })

        model.setSnoozePolicy(.none)
        model.setPairDimmer(true)
        model.setDefaultDuration(45)
        model.reload()
        #expect(model.snoozePolicy == .none && model.pairDimmer && model.defaultDuration == 45)
    }

    @Test func settingsSessionButtonsGoThroughTheController() {
        let core = FakeCore()
        let model = FocusSettingsModel(core: core)
        var calls: [String] = []
        model.hooks = FocusSessionHooks(
            start: { category, minutes in calls.append("start \(category ?? "-") \(minutes ?? 0)") },
            pauseOrResume: { calls.append("pause") }, snooze: { calls.append("snooze \($0)") },
            complete: { calls.append("complete") })
        model.selectedCategoryID = "deep"
        model.startSession()
        model.pauseOrResume()
        model.snooze(minutes: 5)
        model.complete()
        #expect(calls == ["start deep 25", "pause", "snooze 5", "complete"])
        #expect(core.focusCommands(op: "start").isEmpty, "the page never bypasses the controller")
    }

    /// The system runs the filter again with every parameter at its default when the Focus ends,
    /// so the defaults must read as "end".
    @Test func theFilterIntentsDefaultsMeanOff() {
        let intent = FlashFocusFilterIntent()
        #expect(!intent.startsSession)
        #expect(FocusFilterRequest(startsSession: intent.startsSession, category: intent.category).isOn == false)
        #expect(FocusFilterRequest(startsSession: true, category: "  ").categoryID == nil)
        #expect(FocusFilterRequest(startsSession: true, category: " Deep Coding ").categoryID == "Deep Coding")
    }

    @Test func theFilterFindsACategoryByNameAgainstTheRealCore() throws {
        let scratch = Scratch("focus-filter-name")
        let core = try realCore(scratch, box: SessionBox())
        let focus = FocusController(
            core: core, apps: RecordingFocusAppControl(), timers: ManualTimers(), statusHost: nil,
            log: RecordingLogSink(), ownBundleID: "app.flash")
        let categories = try #require(
            FocusJSON.decode([FocusCategory].self, try core.focusCommandJSON(FocusJSON.command("categories_list"))))
        let target = try #require(categories.last)
        focus.applyFilter(FocusFilterRequest(isOn: true, categoryID: target.name.uppercased()))
        #expect(focus.state.categoryId == target.id)
        #expect(focus.state.apps == target.apps, "the session blocks the category's apps, not nothing")
        focus.applyFilter(FocusFilterRequest(isOn: false))
        #expect(!focus.isRunning)
    }

    /// After a relaunch the session's closed apps live only in the core; if another read sees the
    /// timer run out, they still come back.
    @Test func anAdoptedSessionStillReopensWhatItClosedBeforeTheRelaunch() {
        let f = FocusFixture()
        let mail = ["app_id": "com.apple.mail", "launch_path": "/System/Applications/Mail.app", "name": "Mail"]
        f.core.state.withLock { $0.focusState = stateJSON("active", restore: [mail]) }
        f.focus.adoptPersistedSession()
        f.core.state.withLock { $0.focusState = stateJSON("idle") }
        f.focus.coreChanged()
        #expect(f.apps.relaunched.map(\.appID) == ["com.apple.mail"])
    }

    @Test func clockFormatsMinutesAndHours() {
        #expect(FocusSessionState.clock(0) == "00:00")
        #expect(FocusSessionState.clock(754) == "12:34")
        #expect(FocusSessionState.clock(3_725) == "1:02:05")
        #expect(FocusSessionState.clock(-4) == "00:00")
    }
}
