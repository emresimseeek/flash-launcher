import AppKit
import Carbon
import FlashCore
import Testing

@testable import FlashKit

/// An executor over fakes for every OS effect.
@MainActor
struct ExecutorFixture {
    let performer = FakePerformer()
    let runner = FakeRunner()
    let paster = FakePaster()
    let pasteboard = FakePasteboard()
    let log = RecordingLogSink()
    let executor: ActionExecutor
    var statuses: [(String?, ActionFailureKind, ActionOrigin)] { box.statuses }
    var flashCommands: [String] { box.flash }
    var lists: [(String, ActionOrigin)] { box.lists }
    private let box = Box()

    final class Box {
        var statuses: [(String?, ActionFailureKind, ActionOrigin)] = []
        var flash: [String] = []
        var lists: [(String, ActionOrigin)] = []
    }

    init() {
        executor = ActionExecutor(
            performer: performer, runner: runner, paster: paster, pasteboard: pasteboard, log: log)
        let box = self.box
        executor.onStatus = { text, kind, origin in box.statuses.append((text, kind, origin)) }
        executor.onFlashCommand = { box.flash.append($0) }
        executor.onShowList = { box.lists.append(($0, $1)) }
        executor.loadClip = { id in
            id == ExecutorFixture.clipID ? ClipPayload(kind: .text, text: "copied text") : nil
        }
    }

    static let clipID = String(repeating: "ab", count: 32)
}

@MainActor
@Suite struct ExecutorTests {
    @Test func everyActionKindRoutesToItsPerformer() async {
        let f = ExecutorFixture()
        f.executor.perform(.openApp("/Applications/Safari.app"), row: nil, origin: .panel)
        #expect(f.performer.opened == ["/Applications/Safari.app"])
        f.executor.perform(.openFile("/tmp/a.txt"), row: nil, origin: .panel)
        f.executor.perform(.openURL("https://example.com/a"), row: nil, origin: .panel)
        #expect(f.performer.urls.map(\.absoluteString) == ["file:///tmp/a.txt", "https://example.com/a"])
        f.executor.perform(.revealFile("/tmp/b.txt"), row: nil, origin: .panel)
        #expect(f.performer.revealed.map { $0.map(\.path) } == [["/tmp/b.txt"]])
        f.executor.perform(.copyText("5"), row: nil, origin: .panel)
        #expect(f.pasteboard.copies == ["5"])
        f.executor.perform(.system("lock"), row: nil, origin: .panel)
        #expect(f.runner.ran == ["lock"])
        f.executor.perform(.showList("clipboard"), row: nil, origin: .panel)
        #expect(f.lists.map(\.0) == ["clipboard"])
        for name in ["settings", "whats_new", "quit", "reload_apps"] {
            f.executor.perform(.flashCommand(name), row: nil, origin: .panel)
        }
        #expect(f.flashCommands == ["settings", "whats_new", "quit", "reload_apps"])
        f.executor.perform(.pasteText("hello"), row: nil, origin: .panel)
        f.executor.perform(.pasteCalcResult("42"), row: nil, origin: .panel)
        // Pastes run one main-loop turn later, after the panel hid.
        #expect(f.paster.pasted.isEmpty)
        #expect(await eventually { f.paster.pasted.count == 2 })
        #expect(f.paster.pasted.map(\.0) == ["hello", "42"])
        #expect(f.paster.pasted.allSatisfy { $0.1 }, "snippet and calculator pastes restore the clipboard")
        f.executor.perform(.none, row: nil, origin: .panel)
        f.executor.perform(.pasteClip("ab"), row: nil, origin: .panel)
        #expect(f.performer.opened.count == 1)

        var toggledTokens: [String] = []
        var appObjectCalls: [(String, String, ActionOrigin)] = []
        f.executor.onTogglePlayback = { toggledTokens.append($0) }
        f.executor.onOpenAppObjects = { appObjectCalls.append(($0, $1, $2)) }
        f.executor.perform(.togglePlayback(token: "music"), row: nil, origin: .panel)
        f.executor.perform(.openAppObjects(list: "selection", route: "finder"), row: nil, origin: .hotkey)
        #expect(toggledTokens == ["music"])
        #expect(appObjectCalls.count == 1)
        #expect(appObjectCalls[0] == ("selection", "finder", .hotkey))
    }

    @Test func appObjectStatusSetsAndClearsItsOwnLine() {
        let model = AppModel()
        model.actionFinished("Spotify is not running", kind: .appObject)
        #expect(model.actionError == "Spotify is not running")
        #expect(model.actionErrorKind == .appObject)
        model.actionFinished(nil, kind: .file)
        #expect(model.actionError == "Spotify is not running")
        model.actionFinished(nil, kind: .appObject)
        #expect(model.actionError == nil)
        #expect(model.actionErrorKind == nil)
    }

    @Test func appAlternateGoesThroughTheCore() {
        let fixture = ControllerFixture()
        let executor = ExecutorFixture()
        fixture.controller.executor = executor.executor
        fixture.core.state.withLock { $0.answers = [.success(.revealFile("/Applications/Safari.app"))] }
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "saf"
        fixture.textChanged()
        fixture.session.deliver(
            FakeBlock(
                queryNo: 1, rows: [ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: ResultRow.appKind)]))
        fixture.controller.panel.perform(.alternate)
        #expect(fixture.core.state.withLock { $0.picks } == [.alternate], "the core answers the pick")
        #expect(executor.performer.revealed.map { $0.map(\.path) } == [["/Applications/Safari.app"]])
        #expect(!fixture.controller.isShown)
    }

    /// The core still answers OPEN_URL for a quicklink's Alternate, so only the panel stops ⌘Enter
    /// from opening the link: nothing is activated, nothing opens, and the panel stays.
    @Test func commandEnterOnQuicklinkDoesNothing() {
        let fixture = ControllerFixture()
        let executor = ExecutorFixture()
        fixture.controller.executor = executor.executor
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "gh"
        fixture.textChanged()
        fixture.core.state.withLock {
            $0.itemKeys = ["quicklinks:1"]
            $0.rowActions = ["quicklinks:1": Scripted.quicklinkSearch]
        }
        fixture.session.deliver(
            FakeBlock(
                queryNo: 1, rows: [ResultRow(title: "GitHub", iconKey: "quicklink", kind: ResultRow.quicklinkKind)]))
        fixture.controller.panel.perform(.alternate)
        #expect(fixture.core.state.withLock { $0.activations.isEmpty })
        #expect(executor.performer.urls.isEmpty)
        #expect(fixture.controller.isShown)
        #expect(fixture.controller.content.footerAlternate.isHidden, "no ⌘↵ hint for a quicklink")
    }

    @Test func flashCommandAndShowListAreForwardedToCallbacks() {
        let f = ExecutorFixture()
        f.executor.perform(.flashCommand("teleport"), row: nil, origin: .panel)
        f.executor.perform(.showList("mystery"), row: nil, origin: .panel)
        #expect(f.flashCommands == ["teleport"])
        #expect(f.lists.map(\.0) == ["mystery"])
        #expect(f.log.lines.isEmpty)
    }

    /// Enter on a clip pastes it one main-loop turn after the hide; a clip the core no longer has
    /// shows the status line and pastes nothing.
    @Test func pasteClipReadsTheClipAndPastesIt() async {
        let f = ExecutorFixture()
        f.executor.perform(.pasteClip(ExecutorFixture.clipID), row: nil, origin: .panel)
        #expect(f.paster.clipPastes.isEmpty)
        #expect(await eventually { f.paster.clipPastes.count == 1 })
        #expect(f.paster.clipPastes.first?.text == "copied text")
        #expect(f.paster.pasted.isEmpty, "a clip is never a temporary paste")
        f.executor.perform(.pasteClip("0123"), row: nil, origin: .panel)
        #expect(f.statuses.last?.0 == ActionExecutor.clipGoneText)
    }

    @Test func openURLWithBadTextShowsTheStatus() {
        let f = ExecutorFixture()
        f.executor.perform(.openURL(""), row: nil, origin: .panel)
        #expect(f.statuses.last?.0 == "That link could not be opened")
        f.performer.opensURLs = false
        f.executor.perform(.openURL("https://example.com"), row: nil, origin: .hotkey)
        #expect(f.statuses.last?.0 == "That link could not be opened")
        #expect(f.statuses.last?.2 == .hotkey)
        f.performer.opensURLs = true
        f.executor.perform(.openURL("https://example.com"), row: nil, origin: .panel)
        #expect(f.statuses.last?.0 == nil, "a success clears the line of its kind")
    }

    @Test func actionsRunAfterThePanelHid() {
        let fixture = ControllerFixture()
        let executor = ExecutorFixture()
        fixture.controller.executor = executor.executor
        var shownWhenRun: [Bool] = []
        executor.runner.outcome = .succeeded
        let controller = fixture.controller
        executor.executor.onFlashCommand = { _ in shownWhenRun.append(controller.isShown) }
        fixture.core.state.withLock { $0.answers = [.success(.flashCommand("settings"))] }
        controller.show()
        controller.content.field.stringValue = "flash settings"
        fixture.textChanged()
        fixture.session.deliver(
            FakeBlock(queryNo: 1, rows: [ResultRow(title: "Flash Settings", iconKey: "flash.settings", kind: 2)]))
        fixture.session.activate()
        #expect(shownWhenRun == [false])
    }

    @Test func failureReShowsThePanelWithTheMessage() async throws {
        let scratch = Scratch("failure-reshow")
        let harness = DelegateHarness(scratch: scratch)
        harness.access.granted = false
        let delegate = harness.start()
        let controller = try #require(delegate.controller)
        let executor = try #require(delegate.executor)
        // With the permission sheet the panel stays hidden: the sheet takes the place of the line.
        executor.sheetHandlesMissingAccess = false
        controller.show()
        controller.hide(.action)
        executor.perform(.pasteText("x"), row: nil, origin: .panel)
        #expect(await eventually { controller.isShown })
        #expect(controller.statusLine == PostEventGate.missingText)
        controller.hide(.escape)
        // A hotkey's failure waits for the next show.
        executor.perform(.pasteText("x"), row: nil, origin: .hotkey)
        #expect(await eventually { delegate.model.actionError == PostEventGate.missingText })
        #expect(!controller.isShown)
        delegate.shutdown()
    }

    @Test func missingAccessFromThePanelOpensTheSheetAndKeepsThePanelHidden() async throws {
        let harness = DelegateHarness(scratch: Scratch("failure-sheet"))
        _ = harness.fakeWatchers()
        harness.access.granted = false
        let delegate = harness.start()
        let controller = try #require(delegate.controller)
        let executor = try #require(delegate.executor)
        controller.show()
        controller.hide(.action)
        var shown: Bool?
        var sheetVisible: Bool?
        let report = try #require(executor.onStatus)
        // Read and closed inside the report itself, the turn the sheet opened in: a hosted window
        // left open across an await would be seen by another suite's window-policy test.
        executor.onStatus = { text, kind, origin in
            report(text, kind, origin)
            guard text == PostEventGate.missingText else { return }
            shown = controller.isShown
            sheetVisible = delegate.onboardingPresenter?.isVisible
            delegate.onboardingPresenter?.model?.notNow()
        }
        executor.perform(.pasteText("x"), row: nil, origin: .panel)
        #expect(await eventually { shown != nil })
        #expect(shown == false, "the sheet takes the place of the panel's line")
        #expect(sheetVisible == true)
        #expect(delegate.model.actionError == PostEventGate.missingText)
        delegate.shutdown()
    }

    @Test func showListStaysShownAndHotkeyOpensTheScope() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock { $0.answers = [.success(.showList("clipboard"))] }
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "clipboard history"
        fixture.textChanged()
        fixture.session.deliver(
            FakeBlock(queryNo: 1, rows: [ResultRow(title: "Clipboard History", iconKey: "clipboard.history", kind: 2)]))
        fixture.session.activate()
        #expect(fixture.controller.isShown, "the panel stays and changes scope")
        #expect(fixture.session.scope == .clipboard)
        // From a command hotkey the panel opens directly in that scope.
        fixture.controller.hide(.escape)
        fixture.controller.enterClipboardScope()
        #expect(fixture.controller.isShown)
        #expect(fixture.session.scope == .clipboard)
    }

    @Test func everySymbolNameResolves() {
        let names =
            Scripted.commands.map { CommandSymbols.symbol(forIconKey: $0.iconKey) } + [
                CommandSymbols.fallbackSymbol, CommandSymbols.quicklinkSymbol, CommandSymbols.calculatorSymbol,
            ] + SettingsPage.allCases.map(\.symbol)
        for name in names {
            #expect(NSImage(systemSymbolName: name, accessibilityDescription: nil) != nil, "\(name)")
        }
    }

    // The footer is redrawn many times per keystroke; the core is asked once per row of a block.
    @Test func footerAsksTheCoreOncePerRow() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock {
            $0.itemKeys = ["apps:com.apple.Safari", "commands:system.sleep"]
            $0.rowActions = [
                "apps:com.apple.Safari": Scripted.appSearch, "commands:system.sleep": Scripted.commandSearch,
            ]
        }
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "s"
        fixture.textChanged()
        let rows = [
            ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: ResultRow.appKind),
            ResultRow(title: "Sleep", iconKey: "system.sleep", kind: ResultRow.commandKind),
        ]
        let before = fixture.controller.footerCalls
        fixture.session.deliver(FakeBlock(queryNo: 1, rows: rows))
        #expect(fixture.controller.footerCalls == before + 1, "one call for the delivered block")
        fixture.controller.statusLine = nil
        fixture.controller.statusLine = nil
        #expect(fixture.controller.footerCalls == before + 1, "redraws of the same row ask nothing")
        fixture.session.moveSelection(by: 1)
        #expect(fixture.controller.footerCalls == before + 2, "one call per selection change")
        #expect(fixture.controller.content.footerAction.stringValue == "Run Command")
        // A row the core no longer resolves names nothing.
        fixture.core.state.withLock { $0.rowActions = [:] }
        fixture.session.deliver(FakeBlock(queryNo: 1, blockNo: 7, rows: rows))
        #expect(fixture.controller.content.enterButton.isHidden)
    }

    @Test func footerNamesEachKindsEnterActionAndItsAlternate() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock {
            $0.itemKeys = ["apps:com.apple.Safari", "commands:system.sleep", "calculator:"]
            $0.rowActions = [
                "apps:com.apple.Safari": Scripted.appSearch, "commands:system.sleep": Scripted.commandSearch,
                "calculator:": Scripted.calc,
            ]
        }
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "s"
        fixture.textChanged()
        let rows = [
            ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: ResultRow.appKind),
            ResultRow(title: "Sleep", iconKey: "system.sleep", kind: ResultRow.commandKind),
            ResultRow(title: "5", kind: ResultRow.calcKind),
        ]
        fixture.session.deliver(FakeBlock(queryNo: 1, rows: rows))
        let content = fixture.controller.content
        #expect(content.footerAction.stringValue == "Open Application")
        #expect(!content.footerKey.isHidden)
        #expect(content.footerAlternate.stringValue == "Show in Finder ⌘↵")
        #expect(!content.footerActions.isHidden)
        fixture.session.moveSelection(by: 1)
        #expect(content.footerAction.stringValue == "Run Command")
        #expect(content.footerAlternate.isHidden)
        fixture.session.moveSelection(by: 1)
        #expect(content.footerAction.stringValue == "Copy Answer")
        #expect(content.footerAlternate.stringValue == "Paste ⌘↵")
        // No rows: nothing on the right.
        fixture.controller.content.field.stringValue = "zz"
        fixture.textChanged()
        fixture.session.deliver(FakeBlock(queryNo: 2, rows: []))
        #expect(content.enterButton.isHidden, "the Enter button holds the name and its keycap")
        #expect(content.actionsButton.isHidden)
    }

    @Test func kindLabelsCoverEveryRecordKind() {
        let expected = [
            ResultRow.appKind: "Application", ResultRow.fileKind: "File", ResultRow.commandKind: "Command",
            ResultRow.clipKind: "Clipboard", ResultRow.snippetKind: "Snippet", ResultRow.calcKind: "Calculator",
            ResultRow.quicklinkKind: "Quicklink", ResultRow.dirKind: "Folder",
            ResultRow.passwordItemKind: "Password",
        ]
        for (kind, label) in expected {
            #expect(kindLabel(for: kind) == label)
        }
        #expect(kindLabel(for: 99) == "")
    }
}

@MainActor
@Suite struct SystemRunnerTests {
    private func runner(
        _ platform: FakePlatform, access: FakeAccess = FakeAccess(granted: true), poster: FakePoster = FakePoster(),
        scheduler: ManualScheduler = ManualScheduler(),
        panes: PaneNames = PaneNames.forVersion(
            OperatingSystemVersion(majorVersion: 27, minorVersion: 1, patchVersion: 0))
    )
        -> LiveSystemRunner
    {
        LiveSystemRunner(
            platform: platform, gate: PostEventGate(access: access),
            lockKeys: LockKeyServices(
                poster: poster, layout: KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none),
                scheduler: scheduler),
            log: RecordingLogSink(),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            panes: panes)
    }

    private func run(_ runner: LiveSystemRunner, _ name: String) async -> SystemCommandOutcome? {
        var result: SystemCommandOutcome?
        runner.run(name) { result = $0 }
        _ = await eventually { result != nil }
        return result
    }

    @Test func systemNamesMapToTheirRoutes() async {
        let platform = FakePlatform()
        let runner = runner(platform)
        for name in [
            "sleep", "empty_trash", "restart", "shut_down", "log_out", "sleep_displays", "screen_saver", "lock",
            "eject_all",
        ] {
            _ = await run(runner, name)
        }
        let recorded = platform.recorded
        #expect(recorded.calls.last == "volumes", "eject_all asks for the volumes; lock makes no OS call")
        #expect(recorded.calls.filter { $0 != "volumes" }.prefix(2) == ["sleep", "send"])
        let finder = recorded.events[0]
        #expect(finder.eventClass == fourCharCode("fndr") && finder.eventID == fourCharCode("empt"))
        #expect(finder.target == .bundle("com.apple.finder") && finder.waitsForReply)
        let power = recorded.events.dropFirst().map(\.eventID)
        #expect(power == [AEEventID(kAERestart), AEEventID(kAEShutDown), AEEventID(kAEReallyLogOut)])
        #expect(recorded.events.dropFirst().allSatisfy { $0.target == .systemProcess && !$0.waitsForReply })
        #expect(recorded.events.dropFirst().allSatisfy { $0.eventClass == AEEventClass(kCoreEventClass) })
        #expect(recorded.tools.map(\.0) == ["/usr/bin/pmset"])
        #expect(recorded.tools.map(\.1) == [["displaysleepnow"]])
        #expect(recorded.opened == [LiveSystemRunner.screenSaverPath])
    }

    /// The live query's keys and options and the system process address, which no fake reaches.
    @Test func liveVolumeQueryAndSystemProcessAddressArePinned() throws {
        #expect(MacSystemPlatform.volumeOptions == [.skipHiddenVolumes])
        #expect(
            Set(MacSystemPlatform.volumeKeys) == [
                .volumeIsEjectableKey, .volumeIsBrowsableKey, .volumeIsRootFileSystemKey, .volumeLocalizedNameKey,
            ])
        let descriptor = try #require(MacAppleEventPlatform.systemProcessDescriptor())
        #expect(descriptor.descriptorType == DescType(typeProcessSerialNumber))
        var psn = ProcessSerialNumber(highLongOfPSN: 0, lowLongOfPSN: UInt32(kSystemProcess))
        #expect(descriptor.data == Data(bytes: &psn, count: MemoryLayout<ProcessSerialNumber>.size))
    }

    @Test func appleEventNotPermittedShowsTheAutomationText() async {
        let platform = FakePlatform()
        platform.status.withLock { $0 = Int32(errAEEventNotPermitted) }
        let runner = runner(platform)
        #expect(
            await run(runner, "empty_trash")
                == .denied(
                    "Flash needs permission to control Finder: System Settings > Privacy & Security > Automation",
                    target: AutomationTarget.finderID))
        #expect(
            await run(runner, "restart")
                == .denied(
                    "Flash needs permission to restart, shut down or log out: System Settings > Privacy & Security > Automation",
                    target: AutomationTarget.loginwindowID)
        )
        platform.status.withLock { $0 = -50 }
        #expect(await run(runner, "empty_trash") == .failed("Empty Trash failed (error -50)"))
        #expect(await run(runner, "shut_down") == .failed("Shut Down failed (error -50)"))
    }

    @Test func loginwindowTimeoutOrNoReplyIsSent() async {
        let platform = FakePlatform()
        platform.status.withLock { $0 = Int32(errAETimeout) }
        let runner = runner(platform)
        for name in ["restart", "shut_down", "log_out"] {
            #expect(await run(runner, name) == .succeeded, "\(name)")
        }
    }

    @Test func appleEventsAndPermissionChecksRunOffTheMainThread() async {
        let platform = FakePlatform()
        let runner = runner(platform)
        for name in ["empty_trash", "sleep", "sleep_displays", "eject_all"] {
            _ = await run(runner, name)
        }
        let main = platform.recorded.mainThread
        #expect(main["send"] == false && main["sleep"] == false && main["tool"] == false && main["volumes"] == false)
    }

    @Test func ejectReportsNamesInStatusNeverInLog() async {
        let platform = FakePlatform()
        let a = URL(filePath: "/Volumes/Backup")
        let b = URL(filePath: "/Volumes/Camera")
        platform.volumes.withLock {
            $0 = [
                MountedVolume(url: a, name: "Backup", isEjectable: true, isBrowsable: true, isRoot: false),
                MountedVolume(url: b, name: "Camera", isEjectable: true, isBrowsable: true, isRoot: false),
            ]
        }
        platform.failEject.withLock { $0 = [b] }
        let log = RecordingLogSink()
        let runner = LiveSystemRunner(
            platform: platform, gate: PostEventGate(access: FakeAccess(granted: true)),
            lockKeys: LockKeyServices(
                poster: FakePoster(), layout: KeyLayout(primary: TableTranslator.abc, fallback: TableTranslator.none),
                scheduler: ManualScheduler()),
            log: log)
        var status: SystemCommandOutcome?
        runner.run("eject_all") { status = $0 }
        _ = await eventually { status != nil }
        #expect(status == .failed("Ejected 1; could not eject: Camera"))
        #expect(log.count { $0.contains("Camera") || $0.contains("Backup") } == 0)
        platform.volumes.withLock { $0 = [] }
        status = nil
        runner.run("eject_all") { status = $0 }
        _ = await eventually { status != nil }
        #expect(status == .failed("No disks to eject"))
    }

    @Test func ejectFilterSkipsRootHiddenUnbrowsableAndNonEjectable() {
        let volumes = [
            MountedVolume(
                url: URL(filePath: "/"), name: "Macintosh HD", isEjectable: false, isBrowsable: true, isRoot: true),
            // An Xcode simulator image: ejectable, but not shown in the Finder.
            MountedVolume(
                url: URL(filePath: "/Library/Developer/CoreSimulator/Volumes/iOS"), name: "iOS", isEjectable: true,
                isBrowsable: false, isRoot: false),
            MountedVolume(
                url: URL(filePath: "/Volumes/SSD"), name: "SSD", isEjectable: false, isBrowsable: true, isRoot: false),
            MountedVolume(
                url: URL(filePath: "/Volumes/Stick"), name: "Stick", isEjectable: true, isBrowsable: true, isRoot: false
            ),
        ]
        #expect(LiveSystemRunner.ejectable(volumes).map(\.name) == ["Stick"])
    }

    @Test func ejectCountsATwoPartitionDeviceOnce() async {
        let platform = FakePlatform()
        let first = URL(filePath: "/Volumes/Disk A")
        let second = URL(filePath: "/Volumes/Disk B")
        platform.volumes.withLock {
            $0 = [
                MountedVolume(url: first, name: "Disk A", isEjectable: true, isBrowsable: true, isRoot: false),
                MountedVolume(url: second, name: "Disk B", isEjectable: true, isBrowsable: true, isRoot: false),
            ]
        }
        platform.goneAfterEject.withLock { $0 = [second] }
        let runner = runner(platform)
        #expect(await run(runner, "eject_all") == .succeeded)
        #expect(platform.recorded.ejected == [first])
    }

    @Test func lockIsPostedAtTheHIDTapFromTheMainActor() async {
        let platform = FakePlatform()
        let poster = FakePoster()
        let runner = runner(platform, poster: poster)
        #expect(await run(runner, "lock") == .succeeded)
        #expect(poster.posted.map(\.key.tap) == [.cghidEventTap, .cghidEventTap])
        #expect(poster.posted.map(\.key.keyCode) == [UInt16(kVK_ANSI_Q), UInt16(kVK_ANSI_Q)])
        #expect(poster.posted.allSatisfy { $0.key.flags == [.maskControl, .maskCommand] })
        #expect(poster.posted.map(\.key.keyDown) == [true, false])
        #expect(platform.recorded.calls.isEmpty, "no OS call besides the posted keys")
    }

    @Test func recordingRunnerOnlyWithTimingFile() {
        let plain = DataPaths.resolve(
            arguments: ["Flash", "--system-runner", "record"],
            defaults: DataPaths(dataFolder: URL(filePath: "/d"), cache: URL(filePath: "/c")))
        #expect(!plain.switches.recordsSystemCommands)
        let timed = DataPaths.resolve(
            arguments: ["Flash", "--timing-file", "/t", "--system-runner", "record"],
            defaults: DataPaths(dataFolder: URL(filePath: "/d"), cache: URL(filePath: "/c")))
        #expect(timed.switches.recordsSystemCommands)
    }

    @Test func noSystemCommandAsksForConfirmation() async {
        // Every route reaches the platform at once: no alert, no second step.
        let platform = FakePlatform()
        let runner = runner(platform)
        for name in ["restart", "shut_down", "log_out", "empty_trash"] {
            _ = await run(runner, name)
        }
        #expect(platform.recorded.events.count == 4)
    }

    @Test func automationLineNamesEveryAppleEvent() async {
        let platform = FakePlatform()
        platform.permissionStatuses.withLock {
            $0 = [
                LiveSystemRunner.finderTrash.eventID: 0,
                AEEventID(kAERestart): Int32(errAEEventWouldRequireUserConsent),
                AEEventID(kAEShutDown): Int32(errAEEventNotPermitted),
                AEEventID(kAEReallyLogOut): Int32(procNotFound),
                AEEventID(kAESetData): 0,
            ]
        }
        let reader = ConsentReader(platform: platform, scheduler: ManualScheduler(), log: RecordingLogSink())
        var line: String?
        reader.probeLine { line = $0 }
        _ = await eventually { line != nil }
        #expect(line == "automation finder=0 restart=-1744 shut_down=-1743 log_out=-600 dark_mode=0")
    }
}
