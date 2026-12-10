import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// Prompts over fake access, recording the panes opened.
@MainActor
final class PromptFixture {
    let access: FakeAccess
    let gate: PostEventGate
    private(set) var opened: [URL] = []
    lazy var prompts = PermissionPrompts(
        access: access, gate: gate,
        panes: .forVersion(OperatingSystemVersion(majorVersion: 27, minorVersion: 0, patchVersion: 1)),
        openURL: { [unowned self] in self.opened.append($0) })

    init(post: Bool, listen: Bool) {
        access = FakeAccess(granted: post, listen: listen)
        gate = PostEventGate(access: access)
    }
}

@MainActor
@Suite struct PermissionTests {
    @Test func paneNamesByVersion() {
        for minor in [0, 2] {
            let names = PaneNames.forVersion(
                OperatingSystemVersion(majorVersion: 27, minorVersion: minor, patchVersion: 0))
            #expect(names.accessibilityName == "Device Control and Data Access")
            #expect(names.accessibilityURL.absoluteString.hasSuffix("?Privacy_Accessibility"))
            #expect(names.pasteboardURL.absoluteString.hasSuffix("?Privacy_Pasteboard"))
        }
        let split = PaneNames.forVersion(OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0))
        #expect(split.accessibilityName == "Privacy & Security settings")
        #expect(
            split.accessibilityURL.absoluteString
                == "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension")
        #expect(!split.areNamesKnown)
    }

    @Test func promptForTheFailingCheckOnly() {
        let listen = PromptFixture(post: true, listen: false)
        #expect(listen.prompts.press() == .promptedListen)
        #expect(listen.access.listenRequests == 1 && listen.access.requests == 0)
        let post = PromptFixture(post: false, listen: true)
        #expect(post.prompts.press() == .promptedPost)
        #expect(post.access.requests == 1 && post.access.listenRequests == 0)
        let both = PromptFixture(post: true, listen: true)
        #expect(both.prompts.press() == .nothing)
    }

    @Test func firstPressPromptsSecondPressOpensThePane() {
        let f = PromptFixture(post: false, listen: false)
        #expect(f.prompts.press() == .promptedListen)
        #expect(f.opened.isEmpty, "never the pane in the same press as the prompt")
        #expect(f.prompts.press() == .openedPane)
        #expect(
            f.opened.map(\.absoluteString) == [
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility"
            ])
        // A launch that already used the post prompt goes to the pane at once.
        let used = PromptFixture(post: false, listen: true)
        used.gate.requestPostOnce()
        #expect(used.prompts.press() == .openedPane)
    }

    @Test func onboardingTextMatchesTheReview() {
        #expect(OnboardingModel.title == "Allow Flash to type and paste for you")
        #expect(
            OnboardingModel.neverStores
                == "macOS hides most password fields from every app; Flash never stores what you type.")
        let f = PromptFixture(post: false, listen: false)
        let model = OnboardingModel(prompts: f.prompts, showsClipboardStep: false)
        #expect(model.why == "Flash needs Device Control and Data Access to expand snippets and paste into other apps.")
    }

    @Test func onboardingPollsOnlyWhileVisible() {
        let f = PromptFixture(post: false, listen: false)
        let timers = ManualTimers()
        let scheduler = ManualScheduler()
        let presenter = OnboardingPresenter(prompts: f.prompts, timers: timers) {
            let window = HostedWindowController(
                spec: HostedWindowSpec(
                    title: "Flash", identifier: "flash.onboarding", size: NSSize(width: 1, height: 1),
                    autosaveName: nil),
                activator: FakeActivator(), scheduler: scheduler, probe: nil, registry: HostedWindows())
            window.orderFront = { _ in }
            return window
        }
        #expect(timers.live.isEmpty)
        presenter.show(on: nil, clipboardStep: false)
        #expect(presenter.isPolling)
        #expect(timers.live.first?.interval == .seconds(1) && timers.live.first?.tolerance == .milliseconds(200))
        presenter.model?.notNow()
        #expect(!presenter.isPolling, "any close stops the timer")
        #expect(timers.live.isEmpty)
    }

    @Test func grantClosesTheSheetAndStartsTheObserver() {
        let f = PromptFixture(post: false, listen: false)
        let timers = ManualTimers()
        let presenter = OnboardingPresenter(prompts: f.prompts, timers: timers) {
            let window = HostedWindowController(
                spec: HostedWindowSpec(
                    title: "Flash", identifier: "flash.onboarding", size: NSSize(width: 1, height: 1),
                    autosaveName: nil),
                activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil, registry: HostedWindows())
            window.orderFront = { _ in }
            return window
        }
        var granted = 0
        presenter.onGranted = { granted += 1 }
        presenter.show(on: nil, clipboardStep: false)
        timers.fire()
        #expect(granted == 0)
        f.access.granted = true
        f.access.listen = true
        timers.fire()
        #expect(granted == 1)
        #expect(!presenter.isVisible && !presenter.isPolling)
    }

    @Test func clipboardStepShownOnlyForClipboardNeeds() {
        let f = PromptFixture(post: true, listen: true)
        let timers = ManualTimers()
        let presenter = OnboardingPresenter(prompts: f.prompts, timers: timers) {
            let window = HostedWindowController(
                spec: HostedWindowSpec(
                    title: "Flash", identifier: "flash.onboarding", size: NSSize(width: 1, height: 1),
                    autosaveName: nil),
                activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil, registry: HostedWindows())
            window.orderFront = { _ in }
            return window
        }
        presenter.show(on: nil, clipboardStep: false)
        #expect(presenter.model?.showsClipboardStep == false)
        presenter.show(on: nil, clipboardStep: true)
        #expect(presenter.model?.showsClipboardStep == true)
        presenter.close()
        // With both checks passing the clipboard step has no grant to wait for: no poll closes it.
        presenter.show(on: nil, clipboardStep: true)
        timers.fire()
        #expect(presenter.isVisible && !presenter.isPolling)
        presenter.close()
    }

    // MARK: welcome

    func welcome(_ clipboard: FakeClipboard, post: Bool = false, listen: Bool = false) -> (WelcomeModel, PromptFixture)
    {
        let f = PromptFixture(post: post, listen: listen)
        let model = WelcomeModel(
            prompts: f.prompts, clipboard: clipboard, privacy: PasteboardPrivacy(), ownWrites: FakeOwnWrites(),
            probe: nil)
        return (model, f)
    }

    @Test func welcomeTypingRowPromptsForTheFailingCheck() {
        let (model, f) = welcome(FakeClipboard())
        #expect(!model.isTypingAllowed)
        #expect(model.allowTyping() == .promptedListen)
        #expect(model.allowTyping() == .openedPane)
        f.access.granted = true
        f.access.listen = true
        model.refresh()
        #expect(model.isTypingAllowed)
    }

    @Test func clipboardRowDoesExactlyOneReadAndDropsTheBytes() {
        let clipboard = FakeClipboard()
        clipboard.accessBehavior = PasteboardBehavior.default
        clipboard.setText("anything")
        clipboard.behaviorAfterRead = PasteboardBehavior.ask
        let (model, _) = welcome(clipboard)
        #expect(model.clipboardRow == .ask)
        model.allowClipboard()
        #expect(clipboard.contentReads == ["first"])
        #expect(model.clipboardRow == .fallback)
    }

    @Test func clipboardRowWithEmptyOrOwnPasteboardAsksToCopyFirst() {
        let empty = FakeClipboard()
        empty.accessBehavior = PasteboardBehavior.default
        let (model, _) = welcome(empty)
        model.allowClipboard()
        #expect(model.clipboardRow == .copyFirst)
        #expect(empty.contentReads.isEmpty)
        let ownBoard = FakeClipboard()
        ownBoard.accessBehavior = PasteboardBehavior.default
        ownBoard.setText("Flash's own")
        let own = FakeOwnWrites()
        own.counts = [ownBoard.changeCount]
        let f = PromptFixture(post: false, listen: false)
        let ownModel = WelcomeModel(
            prompts: f.prompts, clipboard: ownBoard, privacy: PasteboardPrivacy(), ownWrites: own, probe: nil)
        ownModel.allowClipboard()
        #expect(ownModel.clipboardRow == .copyFirst)
    }

    @Test func clipboardRowAlertMovesToAllowedOrFallback() {
        let clipboard = FakeClipboard()
        clipboard.accessBehavior = PasteboardBehavior.default
        clipboard.setText("x")
        clipboard.behaviorAfterRead = PasteboardBehavior.alwaysAllow
        let (model, _) = welcome(clipboard)
        model.allowClipboard()
        #expect(model.clipboardRow == .allowed)
    }

    @Test func clipboardRowWithoutAlertSetsSilentReadProvenAndShowsWhereTheSettingLives() {
        let clipboard = FakeClipboard()
        clipboard.accessBehavior = PasteboardBehavior.default
        clipboard.setText("x")
        let f = PromptFixture(post: false, listen: false)
        let privacy = PasteboardPrivacy()
        let model = WelcomeModel(prompts: f.prompts, clipboard: clipboard, privacy: privacy, ownWrites: nil, probe: nil)
        model.allowClipboard()
        #expect(model.clipboardRow == .noAlert)
        #expect(privacy.isSilentReadProven)
        #expect(model.noAlert.contains("Privacy & Security → \(model.prompts.panes.pasteboardName)"))
    }

    @Test func welcomeReadIsNeverLogged() throws {
        let scratch = Scratch("welcome-probe")
        let file = scratch.url.appending(path: "t.txt")
        let probe = TimingProbe(file: file)
        let clipboard = FakeClipboard()
        clipboard.accessBehavior = PasteboardBehavior.default
        clipboard.setText("flash-ui-test-private")
        let f = PromptFixture(post: false, listen: false)
        let model = WelcomeModel(
            prompts: f.prompts, clipboard: clipboard, privacy: PasteboardPrivacy(), ownWrites: nil, probe: probe)
        model.allowClipboard()
        probe.flush()
        let text = try String(contentsOf: file, encoding: .utf8)
        #expect(text == "welcome clipboard before=0 after=0\n")
    }

    @Test func welcomeArgumentsNeedTimingFile() {
        let plain = DataPaths.resolve(arguments: [
            "Flash", "--welcome", "show", "--probe-pasteboard-read", "--probe-tap",
        ])
        #expect(!plain.switches.showsWelcome && !plain.switches.probesPasteboardRead && !plain.switches.probesTap)
        let timed = DataPaths.resolve(arguments: [
            "Flash", "--timing-file", "/t", "--welcome", "show", "--probe-pasteboard-read", "--probe-tap",
        ])
        #expect(timed.switches.showsWelcome && timed.switches.probesPasteboardRead && timed.switches.probesTap)
    }

    @Test func welcomePermissionPollerKeepsPollingForClipboardAndFilesAfterAccessibilityPasses() {
        let clipboard = FakeClipboard()
        clipboard.accessBehavior = PasteboardBehavior.ask
        var filesGranted = false
        let (model, f) = welcome(clipboard, post: true, listen: true)
        model.filesAccess = { filesGranted }
        model.refresh()
        #expect(model.isTypingAllowed)
        #expect(model.grantedPermissionCount == 1)

        let timers = ManualTimers()
        let poller = WelcomePermissionPoller(timers: timers) {
            model.refresh()
        }
        poller.start()
        #expect(poller.isPolling)

        // First tick with Accessibility already granted must NOT stop polling.
        timers.fire()
        #expect(poller.isPolling)
        #expect(model.grantedPermissionCount == 1)

        // Clipboard flips to alwaysAllow on tick 2.
        clipboard.accessBehavior = PasteboardBehavior.alwaysAllow
        timers.fire()
        #expect(poller.isPolling)
        #expect(model.clipboardRow == .allowed)
        #expect(model.grantedPermissionCount == 2)

        // Full Disk Access flips on tick 3.
        filesGranted = true
        timers.fire()
        #expect(poller.isPolling)
        #expect(model.filesRow == .allowed)
        #expect(model.grantedPermissionCount == 3)

        poller.stop()
        #expect(!poller.isPolling)
        #expect(timers.live.isEmpty)
        _ = f
    }

    @Test func welcomeTypingWaitingSurfacesGuidanceAndOpensPaneDirectly() {
        let (model, f) = welcome(FakeClipboard(), post: false, listen: false)
        #expect(!model.isTypingWaiting)
        #expect(model.activeGuidance == nil)

        #expect(model.allowTyping() == .promptedListen)
        #expect(model.isTypingWaiting)
        #expect(model.activeGuidance?.kind == .typing)
        #expect(model.activeGuidance?.primaryLabel == "Open Settings")
        #expect(model.activeGuidance?.secondaryLabel == "Check Again")

        model.triggerGuidancePrimary()
        #expect(
            f.opened.map(\.absoluteString) == [
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility"
            ])

        f.access.granted = true
        f.access.listen = true
        model.triggerGuidanceSecondary()
        #expect(model.isTypingAllowed)
        #expect(!model.isTypingWaiting)
        #expect(model.activeGuidance == nil)
    }

    @Test func welcomeClipboardGuidanceFollowsCopyFirstAndFallback() {
        let clipboard = FakeClipboard()
        clipboard.accessBehavior = PasteboardBehavior.default
        let (model, f) = welcome(clipboard)

        model.allowClipboard()
        #expect(model.clipboardRow == .copyFirst)
        #expect(model.activeGuidance?.kind == .clipboard)
        #expect(model.activeGuidance?.primaryLabel == "Try Again")

        clipboard.setText("copied")
        clipboard.behaviorAfterRead = PasteboardBehavior.ask
        model.triggerGuidancePrimary()
        #expect(model.clipboardRow == .fallback)
        #expect(model.activeGuidance?.primaryLabel == "Open Settings")
        #expect(model.activeGuidance?.secondaryLabel == "Quit & Reopen")

        model.triggerGuidancePrimary()
        #expect(
            f.opened.map(\.absoluteString) == [
                "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Pasteboard"
            ])

        var relaunched = 0
        model.onRelaunch = { relaunched += 1 }
        model.triggerGuidanceSecondary()
        #expect(relaunched == 1)
    }

    @Test func welcomeResumesPermissionsStepAfterQuitAndReopen() throws {
        let harness = DelegateHarness(scratch: Scratch("welcome-resume-step"))
        _ = harness.fakeWatchers()
        harness.store.set(String(WelcomeModel.Step.permissions.rawValue), forKey: WelcomeModel.resumeStepKey)
        let delegate = harness.start()
        defer { delegate.shutdown() }
        delegate.openWelcome()
        let welcome = try #require(delegate.welcomeModel)
        #expect(welcome.step == .permissions)
        #expect(delegate.welcomeIsPolling)

        welcome.done()
        #expect(harness.store.string(forKey: WelcomeModel.resumeStepKey) == "")
        #expect(harness.store.string(forKey: WelcomeModel.storeKey) == "1")
    }
}
