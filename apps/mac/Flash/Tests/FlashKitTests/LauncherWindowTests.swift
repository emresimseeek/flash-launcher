import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class FakeInputSourceAPI: InputSourceAPI {
    var currentID: String?
    var enabledSources: [KeyboardInputSource]
    var selectableIDs: Set<String>
    var resolvedTargetID: String?
    var resolveCalls: [String] = []
    var selectCalls: [String] = []
    var nextSelectStatus: OSStatus = noErr

    init(
        currentID: String?,
        enabledSources: [KeyboardInputSource],
        selectableIDs: Set<String>? = nil
    ) {
        self.currentID = currentID
        self.enabledSources = enabledSources
        self.selectableIDs = selectableIDs ?? Set(enabledSources.map(\.id))
    }

    func currentSourceID() -> String? { currentID }

    func enabledKeyboardSources() -> [KeyboardInputSource] { enabledSources }

    @discardableResult
    func resolveTarget(id: String) -> Bool {
        resolveCalls.append(id)
        guard !id.isEmpty, selectableIDs.contains(id) else {
            resolvedTargetID = nil
            return false
        }
        resolvedTargetID = id
        return true
    }

    func selectResolvedTarget() -> OSStatus {
        guard let target = resolvedTargetID else { return OSStatus(paramErr) }
        selectCalls.append(target)
        if nextSelectStatus == noErr {
            currentID = target
        }
        return nextSelectStatus
    }

    func selectSource(id: String) -> OSStatus {
        selectCalls.append(id)
        guard selectableIDs.contains(id) else { return OSStatus(paramErr) }
        if nextSelectStatus == noErr {
            currentID = id
        }
        return nextSelectStatus
    }
}

private final class FakeCrashStore: InputSourceCrashStore, @unchecked Sendable {
    var state: InputSourceCrashState?
    var writeCount = 0
    var removeCount = 0

    func read() -> InputSourceCrashState? { state }

    func write(_ state: InputSourceCrashState) {
        writeCount += 1
        self.state = state
    }

    func remove() {
        removeCount += 1
        state = nil
    }
}

@MainActor
@Suite struct LauncherWindowTests {
    @Test func screenChoiceFollowsThePolicy() {
        let primary = ScreenFrames(
            frame: CGRect(x: 0, y: 0, width: 1440, height: 900),
            visibleFrame: CGRect(x: 0, y: 40, width: 1440, height: 835)
        )
        let secondary = ScreenFrames(
            frame: CGRect(x: 1440, y: 0, width: 1920, height: 1080),
            visibleFrame: CGRect(x: 1440, y: 0, width: 1920, height: 1055)
        )
        let screens = [primary, secondary]
        let mouseOnPrimary = CGPoint(x: 200, y: 200)
        let mouseOnSecondary = CGPoint(x: 1800, y: 400)

        // Mouse policy picks whichever screen contains the mouse.
        #expect(
            choosePanelScreen(
                policy: .mouse, screens: screens, mouse: mouseOnSecondary, mainScreen: primary, frontWindowFrame: nil)
                == secondary
        )
        // Primary policy always picks screens[0] regardless of mouse or front window.
        #expect(
            choosePanelScreen(
                policy: .primary, screens: screens, mouse: mouseOnSecondary, mainScreen: secondary,
                frontWindowFrame: CGRect(x: 1500, y: 100, width: 800, height: 600)) == primary
        )
        // Active window on the second screen beats mouse on the primary screen.
        #expect(
            choosePanelScreen(
                policy: .activeWindow, screens: screens, mouse: mouseOnPrimary, mainScreen: primary,
                frontWindowFrame: CGRect(x: 1500, y: 100, width: 800, height: 600)) == secondary
        )
        // A window spanning both screens picks the one with the larger intersection area.
        let mostlySecondary = CGRect(x: 1340, y: 100, width: 500, height: 400)  // 100px on primary, 400px on secondary
        #expect(
            choosePanelScreen(
                policy: .activeWindow, screens: screens, mouse: mouseOnPrimary, mainScreen: primary,
                frontWindowFrame: mostlySecondary) == secondary
        )
        let mostlyPrimary = CGRect(x: 1040, y: 100, width: 500, height: 400)  // 400px on primary, 100px on secondary
        #expect(
            choosePanelScreen(
                policy: .activeWindow, screens: screens, mouse: mouseOnSecondary, mainScreen: secondary,
                frontWindowFrame: mostlyPrimary) == primary
        )
        // Missing front app / no front window falls back to the mouse rule.
        #expect(
            choosePanelScreen(
                policy: .activeWindow, screens: screens, mouse: mouseOnSecondary, mainScreen: primary,
                frontWindowFrame: nil) == secondary
        )
        // Window outside all screens falls back to the mouse rule.
        #expect(
            choosePanelScreen(
                policy: .activeWindow, screens: screens, mouse: mouseOnPrimary, mainScreen: secondary,
                frontWindowFrame: CGRect(x: -2000, y: -2000, width: 300, height: 300)) == primary
        )
    }

    @Test func windowBoundsFlipIntoAppKitSpace() {
        let primaryMaxY: CGFloat = 900
        let primary = ScreenFrames(
            frame: CGRect(x: 0, y: 0, width: 1440, height: 900),
            visibleFrame: CGRect(x: 0, y: 0, width: 1440, height: 875)
        )
        let upperScreen = ScreenFrames(
            frame: CGRect(x: 0, y: 900, width: 1440, height: 900),
            visibleFrame: CGRect(x: 0, y: 900, width: 1440, height: 875)
        )
        // Window at top-left of primary in CG space (y=0, height=500) flips to AppKit y=400.
        let cgOnPrimary = CGRect(x: 50, y: 0, width: 600, height: 500)
        let appKitOnPrimary = flipWindowBoundsToAppKit(cgOnPrimary, primaryMaxY: primaryMaxY)
        #expect(appKitOnPrimary == CGRect(x: 50, y: 400, width: 600, height: 500))

        // Window on the upper screen in CG space (y=-800, height=400) flips to AppKit y=1300.
        let cgOnUpper = CGRect(x: 100, y: -800, width: 500, height: 400)
        let appKitOnUpper = flipWindowBoundsToAppKit(cgOnUpper, primaryMaxY: primaryMaxY)
        #expect(appKitOnUpper == CGRect(x: 100, y: 1300, width: 500, height: 400))

        let chosen = choosePanelScreen(
            policy: .activeWindow,
            screens: [primary, upperScreen],
            mouse: CGPoint(x: 100, y: 100),
            mainScreen: primary,
            frontWindowFrame: appKitOnUpper
        )
        #expect(chosen == upperScreen)
    }

    @Test func prepareFirstShowUsesTheSameScreen() {
        let fixture = ControllerFixture()
        let second = ScreenFrames(
            frame: CGRect(x: 1440, y: 0, width: 1920, height: 1080),
            visibleFrame: CGRect(x: 1440, y: 0, width: 1920, height: 1055)
        )
        var queriedPolicies: [ShowOnPolicy] = []
        fixture.controller.screenProvider = { policy in
            queriedPolicies.append(policy)
            return second
        }
        fixture.controller.applyLauncherOptions(LauncherOptions(showOn: .activeWindow))
        fixture.session.refreshHome()
        fixture.controller.prepareFirstShow()

        #expect(queriedPolicies == [.activeWindow])
        let preparedFrame = fixture.controller.panel.frame
        let expected = responsivePanelFrame(
            on: second, size: .default, preset: .default, compact: false, grown: true)
        #expect(preparedFrame == expected)

        fixture.controller.show()
        #expect(queriedPolicies == [.activeWindow, .activeWindow])
        #expect(fixture.controller.panel.frame == expected)
    }

    @Test func layoutSwitchesOnShowAndRestoresOnHide() {
        let abc = KeyboardInputSource(id: "com.apple.keylayout.ABC", localizedName: "ABC")
        let turkishF = KeyboardInputSource(id: "com.apple.keylayout.Turkish", localizedName: "Turkish F")
        let api = FakeInputSourceAPI(currentID: turkishF.id, enabledSources: [abc, turkishF])
        let crashStore = FakeCrashStore()
        let switcher = InputSourceSwitch(api: api, crashStore: crashStore, log: RecordingLogSink(), center: nil)
        switcher.setTarget(abc.id)

        let fixture = ControllerFixture()
        fixture.controller.inputSourceSwitch = switcher
        var sourceSeenByOnHidden: String?
        fixture.controller.onHidden = {
            sourceSeenByOnHidden = api.currentID
        }

        // Show switches from Turkish F to ABC and records crash state.
        fixture.controller.show()
        #expect(api.currentID == abc.id)
        #expect(api.selectCalls == [abc.id])
        #expect(crashStore.state == InputSourceCrashState(previousID: turkishF.id, switchedID: abc.id))

        // Hide restores Turkish F BEFORE onHidden (and before any scheduled paste).
        fixture.controller.hide(.action)
        #expect(api.currentID == turkishF.id)
        #expect(sourceSeenByOnHidden == turkishF.id)
        #expect(crashStore.state == nil)
        #expect(api.selectCalls == [abc.id, turkishF.id])

        // No select when already on the target source.
        api.currentID = abc.id
        api.selectCalls.removeAll()
        fixture.controller.show()
        #expect(api.selectCalls.isEmpty)
        fixture.controller.hide(.escape)
        #expect(api.selectCalls.isEmpty)

        // If the user manually switches layout while the panel is open, hide keeps their choice.
        api.currentID = turkishF.id
        fixture.controller.show()
        #expect(api.currentID == abc.id)
        let customID = "com.example.keylayout.Custom"
        api.selectableIDs.insert(customID)
        api.currentID = customID
        api.selectCalls.removeAll()
        fixture.controller.hide(.toggle)
        #expect(api.currentID == customID)
        #expect(api.selectCalls.isEmpty)
        #expect(crashStore.state == nil)
    }

    @Test func layoutCrashFileIsWrittenAndRestoredAtLaunch() {
        let abc = KeyboardInputSource(id: "com.apple.keylayout.ABC", localizedName: "ABC")
        let turkishQ = KeyboardInputSource(id: "com.apple.keylayout.Turkish-QWERTY-PC", localizedName: "Turkish Q")
        let api = FakeInputSourceAPI(currentID: abc.id, enabledSources: [abc, turkishQ])
        let crashStore = FakeCrashStore()
        crashStore.state = InputSourceCrashState(previousID: turkishQ.id, switchedID: abc.id)

        // Crash left the system on ABC (Flash's pick): launch restores Turkish Q and deletes the file.
        let switcher = InputSourceSwitch(api: api, crashStore: crashStore, log: RecordingLogSink(), center: nil)
        switcher.restoreFromCrashIfNeeded()
        #expect(api.currentID == turkishQ.id)
        #expect(api.selectCalls == [turkishQ.id])
        #expect(crashStore.state == nil)
        #expect(crashStore.removeCount == 1)

        // If the user already switched away before relaunch, launch deletes the stale file without switching.
        api.selectCalls.removeAll()
        api.currentID = turkishQ.id
        crashStore.state = InputSourceCrashState(previousID: turkishQ.id, switchedID: abc.id)
        switcher.restoreFromCrashIfNeeded()
        #expect(api.selectCalls.isEmpty)
        #expect(crashStore.state == nil)
    }

    @Test func popToRootKeepsStateUntilTheTimer() {
        let fixture = ControllerFixture()
        let scheduler = fixture.scheduler
        let rows = [
            ResultRow(title: "Safari", iconKey: "s", kind: 0), ResultRow(title: "Slack", iconKey: "l", kind: 0),
        ]

        // With default 0, hide resets immediately and schedules no pop-to-root timer.
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "sa"
        fixture.session.textChanged("sa")
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 1, rows: rows))
        fixture.session.select(row: 1)
        fixture.controller.hide(.toggle)
        #expect(fixture.session.text.isEmpty)
        #expect(fixture.controller.content.field.stringValue.isEmpty)
        #expect(!fixture.controller.isKeepingRootSearch)

        // With 30 seconds, toggle hide from root preserves text, block, and selection until timer fires.
        fixture.controller.applyLauncherOptions(LauncherOptions(popToRootSeconds: 30))
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "sa"
        fixture.session.textChanged("sa")
        let q2 = fixture.session.latestQueryNo
        fixture.session.deliver(FakeBlock(queryNo: q2, blockNo: 2, rows: rows))
        fixture.session.select(row: 1)
        fixture.controller.hide(.toggle)

        #expect(fixture.controller.isKeepingRootSearch)
        #expect(fixture.session.text == "sa")
        #expect(fixture.controller.content.field.stringValue == "sa")
        #expect(fixture.session.selection == 1)

        // Re-showing before the timer fires cancels it and keeps the query and selection.
        fixture.controller.show()
        #expect(!fixture.controller.isKeepingRootSearch)
        #expect(fixture.session.text == "sa")
        #expect(fixture.session.selection == 1)
        scheduler.advance(by: .seconds(60))
        #expect(fixture.session.text == "sa")

        // Hiding again and letting the timer expire resets the query.
        fixture.controller.hide(.resignKey)
        #expect(fixture.controller.isKeepingRootSearch)
        scheduler.advance(by: .seconds(29))
        #expect(fixture.session.text == "sa")
        scheduler.advance(by: .seconds(1))
        #expect(!fixture.controller.isKeepingRootSearch)
        #expect(fixture.session.text.isEmpty)
        #expect(fixture.controller.content.field.stringValue.isEmpty)

        // RESULTS_STALE while hidden marks the kept query so the next show re-runs it.
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "sl"
        fixture.session.textChanged("sl")
        let q3 = fixture.session.latestQueryNo
        fixture.session.deliver(FakeBlock(queryNo: q3, blockNo: 3, rows: rows))
        fixture.controller.hide(.command)
        let beforeStale = fixture.session.latestQueryNo
        fixture.controller.noteResultsStale()
        #expect(fixture.session.latestQueryNo == beforeStale)
        fixture.controller.show()
        #expect(fixture.session.latestQueryNo > beforeStale)

        // Hide after an activation (.action) resets immediately.
        fixture.controller.hide(.action)
        #expect(!fixture.controller.isKeepingRootSearch)
        #expect(fixture.session.text.isEmpty)

        // Hide from a non-root scope (clipboard, files, plugin) resets immediately.
        for scope in [SessionScope.clipboard, .files, .plugin("com.example.demo")] {
            fixture.controller.enter(scope, carrying: "abc")
            fixture.controller.hide(.toggle)
            #expect(!fixture.controller.isKeepingRootSearch)
            #expect(fixture.session.scope == SessionScope.root)
            #expect(fixture.session.text.isEmpty)
        }

        // Entering a scope while hidden with a kept root search replaces it.
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "keep"
        fixture.session.textChanged("keep")
        fixture.controller.hide(.toggle)
        #expect(fixture.controller.isKeepingRootSearch)
        fixture.controller.enterClipboardScope()
        #expect(!fixture.controller.isKeepingRootSearch)
        #expect(fixture.session.scope == SessionScope.clipboard)
        #expect(fixture.session.text.isEmpty)
    }

    @Test func settingsModelReadsAndWritesLauncherWindowOptions() throws {
        let scratch = Scratch("settings-launcher-window")
        let core = try Core(dataDirectory: scratch.url) { _ in }
        let sources = [
            KeyboardInputSource(id: "com.apple.keylayout.ABC", localizedName: "ABC"),
            KeyboardInputSource(id: "com.apple.keylayout.Turkish", localizedName: "Turkish F"),
        ]
        let model = SettingsModel(
            core: core,
            loginItem: FakeLoginItem(),
            store: MemoryStore(),
            recorder: nil,
            sources: SettingsSources(inputSources: { sources })
        )

        #expect(model.showOn == "mouse")
        #expect(model.popToRootSeconds == 0)
        #expect(model.inputSourceMacOS == "")
        #expect(model.availableInputSources == sources)

        model.setShowOn("active_window")
        model.setPopToRootSeconds(30)
        model.setInputSourceMacOS("com.apple.keylayout.Turkish")

        #expect(model.errors[.showOn] == nil)
        #expect(model.errors[.popToRoot] == nil)
        #expect(model.errors[.inputSourceMacOS] == nil)
        #expect(try core.setting("launcher.show_on") == "\"active_window\"")
        #expect(try core.setting("launcher.pop_to_root_seconds") == "30")
        #expect(try core.setting("launcher.input_source_macos") == "\"com.apple.keylayout.Turkish\"")
    }
}
