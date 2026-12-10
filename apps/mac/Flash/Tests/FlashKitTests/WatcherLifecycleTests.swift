import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// Fake watcher seams for a delegate harness; nothing reaches the OS.
@MainActor
final class FakeWatcherKit {
    let clipboard = FakeClipboard()
    let timers = ManualTimers()
    let observer = FakeKeyObserver()
    let poster = RecordingPoster()
    var secure = false
    var frontmost: String? = "com.example.editor"

    func services() -> WatcherServices {
        WatcherServices(
            clipboard: clipboard, timers: timers, makeObserver: { [observer] _ in observer }, injectorPoster: poster,
            secureInput: { [self] in self.secure }, inputIsLayout: { true }, distributedCenter: nil,
            frontmost: { [self] in self.frontmost }, lowPower: { false },
            captureQueue: DispatchQueue(label: "test.clip"),
            injectEnqueue: { $0() }, welcome: clipboard)
    }
}

extension DelegateHarness {
    func fakeWatchers() -> FakeWatcherKit {
        let kit = FakeWatcherKit()
        services.watcherServices = kit.services()
        return kit
    }

    func withSnippet(_ keyword: String = "tktk", text: String = "flash-ui-test-typed") {
        core.state.withLock {
            $0.snippetEntries = [Snippet(id: 1, name: "Typed", keyword: keyword, text: text)]
            $0.keyAnswers[keyword] = .expand(erase: keyword.unicodeScalars.count, text: text, mode: .type)
        }
    }
}

@MainActor
@Suite struct WatcherLifecycleTests {
    @Test func menuStatusForEachNewState() {
        let model = AppModel()
        let lines = { model.menuItems.map(\.title) }
        model.snippetStatus = .off
        #expect(lines().contains("Snippet expansion is off"))
        model.snippetStatus = .needsPermission
        #expect(model.menuItems.contains(.permission("Snippets: needs permission")), "clicking it opens the sheet")
        model.snippetStatus = .securePaused
        #expect(lines().contains("Snippets paused: secure input is on"))
        model.snippetStatus = .watchersOff
        #expect(lines().contains("Watchers off (test mode)"))
        model.snippetStatus = .expanding
        model.isPasteRefused = true
        #expect(lines().contains("Long snippets need clipboard access: Flash > Settings > Snippets"))
        model.pasteboardState = .countsOnly
        #expect(lines().contains("Clipboard history is paused: macOS asks before Flash may read the clipboard"))
        model.pasteboardState = .stopped
        #expect(lines().contains("Clipboard history is off: Flash may not read the clipboard"))
        model.pasteboardState = .relaunchNeeded
        #expect(lines().contains("Quit and reopen Flash to turn clipboard history on"))
        #expect(lines().allSatisfy { !$0.contains("flash ") }, "Flash is always capitalised")
    }

    @Test func menuToggleWritesTheSetting() async {
        let harness = DelegateHarness(scratch: Scratch("menu-toggle"))
        let kit = harness.fakeWatchers()
        harness.withSnippet()
        let delegate = harness.start()
        #expect(await eventually { kit.observer.isRunning })
        delegate.menuActions.setExpand(false)
        #expect(
            harness.core.state.withLock { $0.setSettings.last.map { "\($0.0)=\($0.1)" } } == "snippets.expand=false")
        #expect(!delegate.model.isExpandOn)
        #expect(!kit.observer.isRunning, "unchecking removes the tap at once")
        #expect(delegate.model.menuItems.contains(.expandSnippets(on: false)))
        delegate.shutdown()
    }

    @Test func expandOffNeverShowsTheSheet() async {
        let harness = DelegateHarness(scratch: Scratch("expand-off-sheet"))
        let kit = harness.fakeWatchers()
        harness.withSnippet()
        harness.access.granted = false
        harness.core.state.withLock { $0.settings["snippets.expand"] = "false" }
        let delegate = harness.start()
        #expect(await eventually { delegate.hub?.snippetList.count == 1 })
        #expect(delegate.model.snippetStatus == .off)
        #expect(delegate.onboardingPresenter?.isVisible != true)
        #expect(kit.observer.starts == 0)
        delegate.shutdown()
    }

    @Test func handEditOfExpandReEvaluates() async {
        let harness = DelegateHarness(scratch: Scratch("expand-hand-edit"))
        let kit = harness.fakeWatchers()
        harness.withSnippet()
        let delegate = harness.start()
        #expect(await eventually { kit.observer.isRunning })
        harness.core.state.withLock { $0.settings["snippets.expand"] = "false" }
        delegate.handle(.settingsChanged(section: "snippets"))
        #expect(!kit.observer.isRunning)
        #expect(!delegate.model.isExpandOn)
        harness.core.state.withLock { $0.settings["snippets.expand"] = "true" }
        delegate.handle(.settingsChanged(section: "snippets"))
        #expect(kit.observer.isRunning)
        delegate.shutdown()
    }

    @Test func startUpWithSnippetsShowsStatusNotSheet() async {
        let harness = DelegateHarness(scratch: Scratch("startup-status"))
        _ = harness.fakeWatchers()
        harness.withSnippet()
        harness.access.granted = false
        let delegate = harness.start()
        #expect(await eventually { delegate.model.snippetStatus == .needsPermission })
        #expect(delegate.onboardingPresenter?.isVisible != true)
        #expect(!harness.ordered.contains("flash.onboarding"))
        delegate.shutdown()
    }

    @Test func notNowAsksAgainOnlyAtTheNextTrigger() {
        let harness = DelegateHarness(scratch: Scratch("not-now"))
        _ = harness.fakeWatchers()
        harness.access.granted = false
        let delegate = harness.start()
        delegate.openPermissionSheet(trigger: .snippetSave)
        #expect(delegate.onboardingPresenter?.isVisible == true)
        delegate.onboardingPresenter?.model?.notNow()
        delegate.openPermissionSheet(trigger: .snippetSave)
        #expect(delegate.onboardingPresenter?.isVisible != true, "a snippet save asks once per launch")
        delegate.openPermissionSheet(trigger: .pastePick)
        #expect(delegate.onboardingPresenter?.isVisible == true, "every paste pick asks")
        delegate.shutdown()
    }

    // Synchronous on purpose: an await while a hosted window is open would let another suite's
    // window-policy test run in between and see this window.
    @Test func skippedPermissionIsAskedAtFirstUse() {
        let harness = DelegateHarness(scratch: Scratch("skipped-first-use"))
        _ = harness.fakeWatchers()
        harness.access.granted = false
        let delegate = harness.start()
        // What a paste pick runs one main-loop turn after the hide.
        #expect(delegate.paster?.paste("x", restore: true) == .needsAccess)
        #expect(delegate.onboardingPresenter?.isVisible == true)
        #expect(harness.access.requests == 0, "the sheet asks for the failing check itself")
        delegate.shutdown()
    }

    @Test func firstLaunchShowsTheWelcomeWindow() {
        let harness = DelegateHarness(scratch: Scratch("welcome-first"))
        _ = harness.fakeWatchers()
        harness.store.set(nil, forKey: WelcomeModel.storeKey)
        let delegate = harness.start()
        #expect(harness.ordered.contains("flash.welcome"))
        #expect(delegate.welcomeIsPolling)
        delegate.shutdown()
        #expect(!delegate.welcomeIsPolling)
    }

    @Test func welcomeNotShownAgainAfterDoneOrSkipAll() throws {
        let harness = DelegateHarness(scratch: Scratch("welcome-done"))
        _ = harness.fakeWatchers()
        harness.store.set(nil, forKey: WelcomeModel.storeKey)
        let delegate = harness.start()
        let window = try #require(delegate.welcomeWindow)
        #expect(window.isOpen)
        #expect(harness.store.string(forKey: WelcomeModel.storeKey) == nil)
        // "Done" and "Skip all" are the one action.
        try #require(delegate.welcomeModel).done()
        #expect(harness.store.string(forKey: WelcomeModel.storeKey) != nil)
        #expect(!window.isOpen)
        delegate.shutdown()
        let again = harness.start()
        #expect(harness.ordered.filter { $0 == "flash.welcome" }.count == 1, "never back on its own")
        again.shutdown()
    }

    @Test func welcomeMenuItemReopensIt() {
        let harness = DelegateHarness(scratch: Scratch("welcome-menu"))
        _ = harness.fakeWatchers()
        let delegate = harness.start()
        #expect(!harness.ordered.contains("flash.welcome"))
        delegate.menuActions.welcome()
        #expect(harness.ordered.contains("flash.welcome"))
        delegate.shutdown()
    }

    @Test func welcomePollsOnlyWhileVisible() throws {
        let harness = DelegateHarness(scratch: Scratch("welcome-poll"))
        let kit = harness.fakeWatchers()
        let delegate = harness.start()
        #expect(kit.timers.live.count == 1, "the clipboard poll only")
        delegate.openWelcome()
        #expect(delegate.welcomeIsPolling)
        try #require(delegate.welcomeWindow).close()
        #expect(!delegate.welcomeIsPolling)
        delegate.shutdown()
    }

    // The files row rides the same poll: it probes Full Disk Access only while the window is up.
    @Test func welcomePollsTheFilesRowOnlyWhileVisible() throws {
        let harness = DelegateHarness(scratch: Scratch("welcome-poll-files"))
        let kit = harness.fakeWatchers()
        let targets = FakeTargets([.eperm])
        _ = harness.withFiles("welcome-poll", targets: targets)
        let delegate = harness.start()
        try #require(delegate.welcomeWindow).close()
        let closed = targets.checked.withLock { $0.count }
        kit.timers.fire()
        #expect(targets.checked.withLock { $0.count } == closed, "no probe from a hidden window")
        delegate.openWelcome()
        let shown = targets.checked.withLock { $0.count }
        kit.timers.fire()
        #expect(targets.checked.withLock { $0.count } > shown, "each tick probes again while it is shown")
        try #require(delegate.welcomeWindow).close()
        let after = targets.checked.withLock { $0.count }
        kit.timers.fire()
        #expect(targets.checked.withLock { $0.count } == after)
        delegate.shutdown()
    }

    @Test func watchersArgumentNeedsTimingFile() {
        #expect(
            !DataPaths.resolve(arguments: ["Flash", "--watchers", "off", "--access-override", "denied"]).switches
                .areWatchersOff)
        let timed = DataPaths.resolve(arguments: [
            "Flash", "--timing-file", "/t", "--watchers", "off", "--access-override", "denied",
        ])
        #expect(timed.switches.areWatchersOff && timed.switches.isAccessDenied)
    }

    @Test func watchersOffStartsNothing() {
        let scratch = Scratch("watchers-off")
        let harness = DelegateHarness(scratch: scratch)
        let kit = harness.fakeWatchers()
        harness.withSnippet()
        harness.services.arguments += ["--timing-file", scratch.sub("timing.txt"), "--watchers", "off"]
        let delegate = harness.start()
        #expect(kit.timers.started.isEmpty)
        #expect(kit.observer.starts == 0)
        #expect(delegate.model.pasteboardState == .watchersOff)
        delegate.shutdown()
    }

    @Test func quitStopsWatchersAndRestoresBeforeTheCoreIsFreed() async {
        let harness = DelegateHarness(scratch: Scratch("quit-watchers"))
        let kit = harness.fakeWatchers()
        let order = OrderLog()
        // Held weakly: the delegate's release is what frees it, and the restore must come first.
        let tracked = WeakCore()
        harness.services.makeCore = { (_, _) throws(FlashError) -> CoreClient in
            let core = FakeCore(freed: { order.append("core freed") })
            core.state.withLock {
                $0.snippetEntries = [Snippet(id: 1, name: "Typed", keyword: "tktk", text: "flash-ui-test-typed")]
                $0.keyAnswers["tktk"] = .expand(erase: 4, text: "flash-ui-test-typed", mode: .type)
            }
            tracked.core = core
            return core
        }
        let delegate = AppDelegate(services: harness.services)
        // The hub restores while it stops, before it lets go of the core; the delegate's own call
        // after it is only a second line.
        harness.pasteboard.onRestore = { [weak delegate] in
            let last = tracked.core?.state.withLock { $0.keys.last.map { "\($0)" } } ?? "none"
            order.append("restore after \(last) in_hub=\(delegate?.hub != nil)")
        }
        // Start-up work that still holds the core would free it late and hide the order.
        #expect(await startAndSettle(delegate))
        #expect(await eventually { kit.observer.isRunning })
        #expect(delegate.paster?.paste("x", restore: true) == .started)
        #expect(harness.pasteboard.restored.isEmpty, "the restore is still pending at quit")
        let lane = delegate.hub?.lane
        delegate.shutdown()
        #expect(kit.observer.stops == 1, "the key thread ended")
        #expect(kit.timers.live.isEmpty, "the clipboard timer stopped")
        #expect(lane?.isQuitting.load(ordering: .relaxed) == true)
        #expect(delegate.hub == nil)
        #expect(
            order.lines.first == "restore after other in_hub=true", "the last OTHER, then the restore: \(order.lines)")
        #expect(order.lines.contains("core freed"))
        #expect(order.lines.firstIndex(of: "core freed") ?? -1 > 0, "\(order.lines)")
        #expect(harness.pasteboard.restored.count == 1)
    }

    @Test func systemSettingsInFrontAtStartInstallsNoTap() async {
        let harness = DelegateHarness(scratch: Scratch("settings-front-start"))
        let kit = harness.fakeWatchers()
        kit.frontmost = SnippetWatcher.systemSettingsID
        harness.withSnippet()
        let delegate = harness.start()
        #expect(await eventually { delegate.hub?.snippetList.count == 1 })
        #expect(kit.observer.starts == 0, "a revoke there can hang input under a tap")
        delegate.hub?.activated("com.example.editor")
        #expect(kit.observer.isRunning)
        delegate.shutdown()
    }

    @Test func noTypedTextOrClipContentIsLogged() async {
        let harness = DelegateHarness(scratch: Scratch("no-text-logged"))
        let kit = harness.fakeWatchers()
        harness.withSnippet("tktk", text: "flash-ui-test-expanded")
        let delegate = harness.start()
        #expect(await eventually { kit.observer.isRunning })
        for character in "tktk" {
            kit.observer.deliver(keyEvent(kVK_ANSI_T, String(character)))
        }
        #expect(await eventually { kit.poster.posted.count > 8 }, "the expansion was typed")
        kit.clipboard.setText("flash-ui-test-copied")
        kit.timers.fire()
        #expect(await eventually { harness.core.state.withLock { $0.copies.count } == 1 })
        kit.clipboard.set([stringType: Data("flash-ui-test-secret".utf8), ClipMarkers.concealed: Data()])
        kit.timers.fire()
        delegate.shutdown()
        let logged = harness.log.lines.joined(separator: "\n")
        for secret in ["tktk", "flash-ui-test", "com.example.editor", "Typed"] {
            #expect(!logged.contains(secret), "\(secret) reached the log")
        }
    }

    @Test func activationEndsTheWordAndChecksAgain() async {
        let harness = DelegateHarness(scratch: Scratch("activation"))
        let kit = harness.fakeWatchers()
        harness.withSnippet()
        let delegate = harness.start()
        #expect(await eventually { kit.observer.isRunning })
        kit.secure = true
        delegate.hub?.activated(SnippetWatcher.systemSettingsID)
        #expect(!kit.observer.isRunning, "the tap goes while System Settings is in front")
        #expect(delegate.hub?.lane.isSecureInputOn.load(ordering: .relaxed) == true)
        delegate.hub?.activated("com.example.editor")
        #expect(kit.observer.isRunning)
        #expect(delegate.model.snippetStatus == .securePaused)
        delegate.shutdown()
    }
}

/// A core seen without keeping it alive; set and read on main.
final class WeakCore: @unchecked Sendable {
    weak var core: FakeCore?
}
