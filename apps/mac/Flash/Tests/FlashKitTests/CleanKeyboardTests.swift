import AppKit
import Carbon.HIToolbox
import CoreGraphics
import FlashCore
import Foundation
import IOKit.hidsystem
import Testing

@testable import FlashKit

@MainActor
private final class FakeCleanKeyboardTap: CleanKeyboardTap {
    private(set) var startCalls = 0
    private(set) var stopCalls = 0
    private(set) var isActive = false
    var nextError: CleanKeyboardError?
    var onUnlock: (@Sendable () -> Void)?

    func start(onUnlock: @escaping @Sendable () -> Void) throws(CleanKeyboardError) {
        startCalls += 1
        if let nextError {
            throw nextError
        }
        isActive = true
        self.onUnlock = onUnlock
    }

    func stop() {
        stopCalls += 1
        isActive = false
        onUnlock = nil
    }
}

@MainActor
private final class FakeCleanKeyboardOverlayHost: CleanKeyboardOverlayHost {
    private(set) var showCalls = 0
    private(set) var hideCalls = 0
    private(set) var isShown = false
    private(set) var shownModel: CleanKeyboardOverlayModel?
    var unlockAction: (@MainActor () -> Void)?

    func show(model: CleanKeyboardOverlayModel, onUnlock: @escaping @MainActor () -> Void) {
        showCalls += 1
        isShown = true
        shownModel = model
        unlockAction = onUnlock
    }

    func hide() {
        hideCalls += 1
        isShown = false
        unlockAction = nil
    }
}

@MainActor
@Suite struct CleanKeyboardTests {
    @Test func unlockComboMatchesCommandControlUAndIgnoresCapsLockAndFn() {
        let uCode = UInt16(kVK_ANSI_U)
        #expect(CleanKeyboardCombo.isUnlockEvent(type: .keyDown, keyCode: uCode, flags: [.maskCommand, .maskControl]))
        #expect(
            CleanKeyboardCombo.isUnlockEvent(
                type: .keyDown,
                keyCode: uCode,
                flags: [.maskCommand, .maskControl, .maskAlphaShift, .maskSecondaryFn]))
        #expect(!CleanKeyboardCombo.isUnlockEvent(type: .keyUp, keyCode: uCode, flags: [.maskCommand, .maskControl]))
        #expect(
            !CleanKeyboardCombo.isUnlockEvent(
                type: .keyDown, keyCode: UInt16(kVK_ANSI_K), flags: [.maskCommand, .maskControl]))
        #expect(!CleanKeyboardCombo.isUnlockEvent(type: .keyDown, keyCode: uCode, flags: [.maskCommand]))
        #expect(
            !CleanKeyboardCombo.isUnlockEvent(
                type: .keyDown,
                keyCode: uCode,
                flags: [.maskCommand, .maskControl, .maskShift]))
    }

    @Test func unlockComboResolvesNonQwertyLayoutsAndHardwareFallback() {
        let turkishLayout = KeyLayout(
            primary: TableTranslator([UInt16(kVK_ANSI_A): "u"]), fallback: TableTranslator.none)
        let turkishU = turkishLayout.keyCode(for: "u", ansi: CleanKeyboardCombo.unlockKeyCode)
        #expect(turkishU == UInt16(kVK_ANSI_A))
        #expect(
            CleanKeyboardCombo.isUnlockEvent(
                keyCode: UInt16(kVK_ANSI_A), flags: [.maskCommand, .maskControl], layoutUnlockKeyCode: turkishU))
        #expect(
            CleanKeyboardCombo.isUnlockEvent(
                keyCode: UInt16(kVK_ANSI_U), flags: [.maskCommand, .maskControl], layoutUnlockKeyCode: turkishU))
        #expect(
            !CleanKeyboardCombo.isUnlockEvent(
                keyCode: UInt16(kVK_ANSI_F), flags: [.maskCommand, .maskControl], layoutUnlockKeyCode: turkishU))

        let dvorakLayout = KeyLayout(
            primary: TableTranslator([UInt16(kVK_ANSI_F): "u"]), fallback: TableTranslator.none)
        let dvorakU = dvorakLayout.keyCode(for: "u", ansi: CleanKeyboardCombo.unlockKeyCode)
        #expect(dvorakU == UInt16(kVK_ANSI_F))
        #expect(
            CleanKeyboardCombo.isUnlockEvent(
                keyCode: UInt16(kVK_ANSI_F), flags: [.maskCommand, .maskControl], layoutUnlockKeyCode: dvorakU))
        #expect(
            CleanKeyboardCombo.isUnlockEvent(
                keyCode: UInt16(kVK_ANSI_U), flags: [.maskCommand, .maskControl], layoutUnlockKeyCode: dvorakU))
        #expect(
            !CleanKeyboardCombo.isUnlockEvent(
                type: .keyUp, keyCode: UInt16(kVK_ANSI_F), flags: [.maskCommand, .maskControl],
                layoutUnlockKeyCode: dvorakU))
    }

    @Test func systemDefinedSubtypeFilterBlocksOnlyMediaKeysAndLeavesClicksUnmasked() throws {
        let mediaEvent = try #require(
            PostedMediaKey(keyType: PostedMediaKey.playKeyType, keyDown: true, tap: .cghidEventTap).makeCGEvent())
        #expect(isCleanKeyboardMediaEvent(mediaEvent))

        let auxMouseEvent = try #require(
            NSEvent.otherEvent(
                with: .systemDefined, location: .zero, modifierFlags: [], timestamp: 0,
                windowNumber: 0, context: nil, subtype: Int16(NX_SUBTYPE_AUX_MOUSE_BUTTONS),
                data1: 0, data2: 0)?.cgEvent)
        #expect(!isCleanKeyboardMediaEvent(auxMouseEvent))

        let primaryClick = try #require(
            CGEvent(
                mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: .zero, mouseButton: .left))
        #expect(!isCleanKeyboardMediaEvent(primaryClick))
        #expect(cleanKeyboardBlockedMask & (CGEventMask(1) << CGEventType.leftMouseDown.rawValue) == 0)
    }

    @Test func stateMachineLocksAndUnlocksViaShortcutAndButtonWithZeroIdleTap() async {
        let access = FakeAccess(granted: true)
        let tap = FakeCleanKeyboardTap()
        let overlay = FakeCleanKeyboardOverlayHost()
        let scheduler = ManualScheduler()
        let controller = CleanKeyboardController(
            access: access, tap: tap, overlayHost: overlay, scheduler: scheduler, log: RecordingLogSink())

        #expect(!controller.isLocked)
        #expect(tap.startCalls == 0)
        #expect(!overlay.isShown)

        controller.activate()
        #expect(controller.isLocked)
        #expect(tap.startCalls == 1)
        #expect(tap.isActive)
        #expect(overlay.isShown)
        #expect(overlay.shownModel?.timerText == "5:00")

        // Shortcut callback arrives off-actor and unlocks on MainActor.
        tap.onUnlock?()
        await Task.yield()
        #expect(!controller.isLocked)
        #expect(controller.lastUnlockReason == .shortcut)
        #expect(!tap.isActive)
        #expect(!overlay.isShown)

        // Activate again and unlock via clickable HUD button.
        controller.activate()
        #expect(controller.isLocked)
        #expect(overlay.isShown)
        overlay.unlockAction?()
        #expect(!controller.isLocked)
        #expect(controller.lastUnlockReason == .button)
        #expect(!tap.isActive)
        #expect(!overlay.isShown)
    }

    @Test func safetyTimeoutCountsDownAndAutoUnlocksAtFiveMinutes() {
        let access = FakeAccess(granted: true)
        let tap = FakeCleanKeyboardTap()
        let overlay = FakeCleanKeyboardOverlayHost()
        let scheduler = ManualScheduler()
        let controller = CleanKeyboardController(
            access: access, tap: tap, overlayHost: overlay, scheduler: scheduler, log: RecordingLogSink())

        controller.activate()
        #expect(controller.model.timerText == "5:00")

        scheduler.advance(by: .seconds(1))
        #expect(controller.isLocked)
        #expect(controller.model.timerText == "4:59")

        for _ in 0..<298 {
            scheduler.advance(by: .seconds(1))
        }
        #expect(controller.isLocked)
        #expect(controller.model.timerText == "0:01")

        scheduler.advance(by: .seconds(1))
        #expect(!controller.isLocked)
        #expect(controller.lastUnlockReason == .timeout)
        #expect(controller.model.timerText == "0:00")
        #expect(!tap.isActive)
        #expect(!overlay.isShown)
        #expect(scheduler.pending == 0)
    }

    @Test func missingAccessibilityRefusesLockAndShowsNoFakeOverlay() {
        let access = FakeAccess(granted: true, listen: false)
        let tap = FakeCleanKeyboardTap()
        let overlay = FakeCleanKeyboardOverlayHost()
        let scheduler = ManualScheduler()
        let controller = CleanKeyboardController(
            access: access, tap: tap, overlayHost: overlay, scheduler: scheduler, log: RecordingLogSink())
        var prompted = 0
        controller.onMissingAccessibility = { prompted += 1 }

        controller.activate()
        #expect(!controller.isLocked)
        #expect(tap.startCalls == 0)
        #expect(overlay.showCalls == 0)
        #expect(!overlay.isShown)
        #expect(prompted == 1)

        // Tap-creation refusal (e.g. stripped mask) also refuses lock and shows no fake overlay.
        access.listen = true
        tap.nextError = .keyAccessCleared(mask: 0)
        controller.activate()
        #expect(!controller.isLocked)
        #expect(tap.startCalls == 1)
        #expect(overlay.showCalls == 0)
        #expect(!overlay.isShown)
        #expect(prompted == 2)
    }

    @Test func recordingTapAndAppDelegateShutdownRecordCleanKeyboardSafely() throws {
        let scratch = Scratch("clean-keyboard-record")
        let timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--timing-file", timingURL.path(percentEncoded: false),
        ]
        let delegate = harness.start()

        delegate.executor?.perform(.cleanKeyboard, row: nil, origin: .panel)
        #expect(delegate.cleanKeyboard?.isLocked == true)

        delegate.shutdown()
        #expect(delegate.cleanKeyboard == nil)

        let timingText = try String(contentsOf: timingURL, encoding: .utf8)
        #expect(timingText.contains("clean_keyboard on"))
        #expect(timingText.contains("clean_keyboard off"))
    }

    @Test func accessDeniedSwitchPreventsLockAndOpensPermissionSheet() throws {
        let controllerTap = FakeCleanKeyboardTap()
        let controllerOverlay = FakeCleanKeyboardOverlayHost()
        let denied = DeniedAccess()
        let controller = CleanKeyboardController(
            access: denied, tap: controllerTap, overlayHost: controllerOverlay,
            scheduler: ManualScheduler(), log: RecordingLogSink())
        var missingPrompts = 0
        controller.onMissingAccessibility = { missingPrompts += 1 }
        controller.activate()
        #expect(!controller.isLocked)
        #expect(controllerTap.startCalls == 0)
        #expect(!controllerOverlay.isShown)
        #expect(missingPrompts == 1)

        let scratch = Scratch("clean-keyboard-denied")
        let timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.postEventAccess = FakeAccess(granted: true, listen: true)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--system-runner", "record",
            "--access-override", "denied",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--timing-file", timingURL.path(percentEncoded: false),
        ]
        let delegate = harness.start()

        #expect(delegate.access is DeniedAccess)
        delegate.executor?.perform(.cleanKeyboard, row: nil, origin: .panel)
        #expect(delegate.cleanKeyboard?.isLocked == false)
        #expect(delegate.onboardingPresenter?.isVisible == true)

        delegate.onboardingPresenter?.model?.notNow()
        delegate.shutdown()

        let timingText = try String(contentsOf: timingURL, encoding: .utf8)
        #expect(timingText.contains("onboarding shown trigger=pastePick"))
        #expect(!timingText.contains("clean_keyboard on"))
    }

    @Test func quicklinkPresetAndSmallWinsLabelsAndIcons() {
        let core = FakeCore()
        let settings = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        #expect(!settings.hasQuicklinkPreset(.openWithoutPaywall))
        settings.addQuicklinkPreset(.openWithoutPaywall)
        #expect(settings.hasQuicklinkPreset(.openWithoutPaywall))
        #expect(
            settings.quicklinks.contains {
                $0.name == "Open Without Paywall" && $0.urlTemplate == "https://archive.today/newest/{query}"
            })

        // Calling add again is idempotent.
        settings.addQuicklinkPreset(.openWithoutPaywall)
        #expect(settings.quicklinks.count == 1)

        #expect(LauncherController.searchScope(for: .downloads) == .downloads)
        #expect(LauncherController.searchScope(for: .recentFiles) == .recentFiles)
        #expect(CommandSymbols.byIconKey["files.downloads"] == "arrow.down.circle")
        #expect(CommandSymbols.byIconKey["files.recent"] == "clock.arrow.circlepath")
        #expect(CommandSymbols.byIconKey["system.clean_keyboard"] == "keyboard.badge.ellipsis")
        let bangRow = ResultRow(
            title: "GitHub",
            subtitle: "https://github.com/search?q=rust",
            iconKey: "https://github.com/search?q=rust",
            accessory: "!gh",
            kind: ResultRow.bangKind)
        #expect(CommandSymbols.symbol(for: bangRow) == "bolt.fill")
        #expect(kindLabel(for: ResultRow.bangKind) == "Shortcut")
    }
}
