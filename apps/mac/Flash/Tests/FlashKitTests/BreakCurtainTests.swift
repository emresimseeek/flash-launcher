import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Calm Break & Guided Box-Breathing Multi-Monitor Curtain")
@MainActor
struct BreakCurtainTests {
    @Test func clampsDurationBoundsPresetsAndFormatsMmSs() {
        #expect(BreakCurtainModel.clampDurationSeconds(-5) == 10)
        #expect(BreakCurtainModel.clampDurationSeconds(0) == 10)
        #expect(BreakCurtainModel.clampDurationSeconds(9) == 10)
        #expect(BreakCurtainModel.clampDurationSeconds(10) == 10)
        #expect(BreakCurtainModel.clampDurationSeconds(120) == 120)
        #expect(BreakCurtainModel.clampDurationSeconds(600) == 600)
        #expect(BreakCurtainModel.clampDurationSeconds(9_999) == 600)

        #expect(BreakPreset.eyeRest20s.defaultDurationSeconds == 20)
        #expect(BreakPreset.stretch2m.defaultDurationSeconds == 120)
        #expect(BreakPreset.pause5m.defaultDurationSeconds == 300)

        #expect(BreakCurtainModel.formatTime(remainingMs: 0) == "00:00")
        #expect(BreakCurtainModel.formatTime(remainingMs: 1) == "00:01")
        #expect(BreakCurtainModel.formatTime(remainingMs: 20_000) == "00:20")
        #expect(BreakCurtainModel.formatTime(remainingMs: 120_000) == "02:00")
        #expect(BreakCurtainModel.formatTime(remainingMs: 300_000) == "05:00")
        #expect(BreakCurtainModel.formatTime(remainingMs: 600_000) == "10:00")

        let model = BreakCurtainModel()
        let lowSnap = model.start(preset: .eyeRest20s, durationSeconds: 2, nowMs: 1_000)
        #expect(lowSnap.totalSeconds == 10)
        #expect(lowSnap.remainingFormatted == "00:10")

        let highSnap = model.start(preset: .pause5m, durationSeconds: 999, nowMs: 1_000)
        #expect(highSnap.totalSeconds == 600)
        #expect(highSnap.remainingFormatted == "10:00")
    }

    @Test func boxBreathingFollowsDeterministic4442CycleAndPhaseProgress() {
        let s0 = BreakCurtainModel.breathingState(elapsedMs: 0)
        #expect(s0.phase == .inhale)
        #expect(abs(s0.phaseProgress01 - 0.0) < 0.0001)
        #expect(abs(s0.ringExpansion01 - 0.0) < 0.0001)

        let s2 = BreakCurtainModel.breathingState(elapsedMs: 2_000)
        #expect(s2.phase == .inhale)
        #expect(abs(s2.phaseProgress01 - 0.5) < 0.0001)
        #expect(abs(s2.ringExpansion01 - 0.5) < 0.0001)

        let s4 = BreakCurtainModel.breathingState(elapsedMs: 4_000)
        #expect(s4.phase == .hold)
        #expect(abs(s4.phaseProgress01 - 0.0) < 0.0001)
        #expect(abs(s4.ringExpansion01 - 1.0) < 0.0001)

        let s6 = BreakCurtainModel.breathingState(elapsedMs: 6_000)
        #expect(s6.phase == .hold)
        #expect(abs(s6.phaseProgress01 - 0.5) < 0.0001)
        #expect(abs(s6.ringExpansion01 - 1.0) < 0.0001)

        let s8 = BreakCurtainModel.breathingState(elapsedMs: 8_000)
        #expect(s8.phase == .exhale)
        #expect(abs(s8.phaseProgress01 - 0.0) < 0.0001)
        #expect(abs(s8.ringExpansion01 - 1.0) < 0.0001)

        let s10 = BreakCurtainModel.breathingState(elapsedMs: 10_000)
        #expect(s10.phase == .exhale)
        #expect(abs(s10.phaseProgress01 - 0.5) < 0.0001)
        #expect(abs(s10.ringExpansion01 - 0.5) < 0.0001)

        let s12 = BreakCurtainModel.breathingState(elapsedMs: 12_000)
        #expect(s12.phase == .rest)
        #expect(abs(s12.phaseProgress01 - 0.0) < 0.0001)
        #expect(abs(s12.ringExpansion01 - 0.0) < 0.0001)

        let s13 = BreakCurtainModel.breathingState(elapsedMs: 13_000)
        #expect(s13.phase == .rest)
        #expect(abs(s13.phaseProgress01 - 0.5) < 0.0001)
        #expect(abs(s13.ringExpansion01 - 0.0) < 0.0001)

        // Full 14,000 ms wraps cleanly back to Inhale 0.0.
        let s14 = BreakCurtainModel.breathingState(elapsedMs: 14_000)
        #expect(s14.phase == .inhale)
        #expect(abs(s14.phaseProgress01 - 0.0) < 0.0001)
    }

    @Test func monotonicTickExtendSkipAndOneShotJustCompleted() {
        let model = BreakCurtainModel()
        let start = model.start(preset: .eyeRest20s, nowMs: 10_000)
        #expect(start.isActive)
        #expect(start.remainingMs == 20_000)
        #expect(abs(start.progress01 - 0.0) < 0.0001)

        // Clock moving backward is ignored monotonically.
        let backward = model.tick(nowMs: 9_000)
        #expect(backward.remainingMs == 20_000)
        #expect(!backward.justCompleted)

        // Advance 10 s -> 50% progress, 00:10 remaining.
        let mid = model.tick(nowMs: 20_000)
        #expect(mid.isActive)
        #expect(mid.remainingMs == 10_000)
        #expect(mid.remainingFormatted == "00:10")
        #expect(abs(mid.progress01 - 0.5) < 0.0001)
        #expect(!mid.justCompleted)

        // Extend by +30 s -> total 50 s, remaining 40 s.
        let extended = model.extend()
        #expect(extended.isActive)
        #expect(extended.totalSeconds == 50)
        #expect(extended.remainingMs == 40_000)
        #expect(extended.remainingFormatted == "00:40")

        // Advance past end -> one-shot justCompleted == true and inactive.
        let done = model.tick(nowMs: 65_000)
        #expect(!done.isActive)
        #expect(done.justCompleted)
        #expect(done.remainingMs == 0)
        #expect(abs(done.progress01 - 1.0) < 0.0001)

        // Subsequent tick does NOT re-fire justCompleted.
        let afterDone = model.tick(nowMs: 66_000)
        #expect(!afterDone.isActive)
        #expect(!afterDone.justCompleted)

        // Skip immediately ends an active break without marking justCompleted.
        _ = model.start(preset: .stretch2m, nowMs: 70_000)
        let skipped = model.skip()
        #expect(!skipped.isActive)
        #expect(!skipped.justCompleted)
        #expect(model.summaryText == "Calm Break \u{00B7} Off")
    }

    @Test func controllerHandlesExtendSkipAutoCompleteAndPrivacySafeLogs() {
        let driver = RecordingBreakCurtainDriver()
        driver.simulatedScreenCount = 2
        let log = RecordingLogSink()
        var clockMs: Int64 = 1_000
        var statuses: [String] = []

        let controller = BreakCurtainController(
            driver: driver,
            nowMs: { clockMs },
            log: log
        )
        controller.onStatus = { statuses.append($0) }

        #expect(!controller.isActive)
        #expect(!driver.isActive)

        // Start 20s Eye Rest.
        _ = controller.start(preset: .eyeRest20s)
        #expect(controller.isActive)
        #expect(driver.isActive)
        #expect(driver.overlayCount == 2)

        // Extend via driver button callback (+30s -> 50s total).
        driver.onExtend?()
        #expect(controller.model.totalSeconds == 50)

        // Tick past 50s -> auto-completes and tears down driver.
        clockMs += 50_000
        driver.onTick?()
        #expect(!controller.isActive)
        #expect(!driver.isActive)
        #expect(driver.tearDownCount == 1)
        #expect(statuses.last == "Calm break complete")

        // Start 2m Stretch then skip immediately via Esc callback.
        _ = controller.start(preset: .stretch2m)
        #expect(controller.isActive)
        driver.onSkip?()
        #expect(!controller.isActive)
        #expect(!driver.isActive)
        #expect(driver.tearDownCount == 2)
        #expect(statuses.last == "Calm break skipped")

        // Logs record preset, durationSeconds, and skipped flags cleanly.
        #expect(log.lines.contains { $0.contains("preset=eye_rest_20s") && $0.contains("skipped=0") })
        #expect(log.lines.contains { $0.contains("preset=stretch_2m") && $0.contains("skipped=1") })
    }

    @Test func multiScreenOverlayDriverSyncsMonitorsHandlesEscAndTearsDownCleanly() throws {
        let center = NotificationCenter()
        var screens: [NSRect] = [
            NSRect(x: 0, y: 0, width: 1512, height: 982),
            NSRect(x: -1920, y: 0, width: 1920, height: 1080),
        ]
        let driver = MultiScreenBreakCurtainDriver(
            screenFramesProvider: { screens },
            notificationCenter: center,
            ordersOnScreen: false,
            startsTimer: false,
            installsKeyMonitor: false
        )
        defer { driver.tearDown() }

        // Inactive: zero windows, zero observers, zero timers, zero key monitors.
        #expect(!driver.isActive)
        #expect(driver.overlayCount == 0)
        #expect(!driver.hasScreenObserver)
        #expect(!driver.hasActiveTimer)
        #expect(!driver.hasKeyMonitor)

        var skipCount = 0
        driver.onSkip = { skipCount += 1 }

        let model = BreakCurtainModel()
        let snap = model.start(preset: .eyeRest20s, nowMs: 1_000)
        driver.showOrUpdate(snapshot: snap)

        #expect(driver.isActive)
        #expect(driver.overlayCount == 2)
        #expect(driver.hasScreenObserver)

        let primary = try #require(driver.windows.first)
        let secondary = driver.windows[1]
        #expect(primary.isPrimaryScreen)
        #expect(primary.canBecomeKey)
        #expect(!primary.canBecomeMain)
        #expect(!primary.ignoresMouseEvents)
        #expect(primary.level == .screenSaver)
        #expect(primary.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(primary.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(primary.collectionBehavior.contains(.ignoresCycle))

        #expect(!secondary.isPrimaryScreen)
        #expect(!secondary.canBecomeKey)
        #expect(secondary.ignoresMouseEvents)
        #expect(secondary.level == .screenSaver)
        #expect(secondary.surfaceFrame == NSRect(x: -1920, y: 0, width: 1920, height: 1080))
        #expect(secondary.constrainFrameRect(secondary.surfaceFrame, to: nil) == secondary.surfaceFrame)

        // Esc / cancelOperation on primary panel skips immediately.
        primary.cancelOperation(nil)
        #expect(skipCount == 1)

        // Screen unplug notification reconciles window count dynamically (2 -> 1).
        screens = [NSRect(x: 0, y: 0, width: 1512, height: 982)]
        center.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)
        #expect(driver.overlayCount == 1)

        // Tear down clears every window, observer, timer, and monitor.
        driver.tearDown()
        #expect(!driver.isActive)
        #expect(driver.overlayCount == 0)
        #expect(!driver.hasScreenObserver)
        #expect(!driver.hasActiveTimer)
        #expect(!driver.hasKeyMonitor)
    }

    @Test func countdownTicksUpdateContentWithoutRequeryingScreensOrReorderingPanels() throws {
        let center = NotificationCenter()
        var screens: [NSRect] = [
            NSRect(x: 0, y: 0, width: 1512, height: 982),
            NSRect(x: -1920, y: 0, width: 1920, height: 1080),
        ]
        var screenQueries = 0
        let driver = MultiScreenBreakCurtainDriver(
            screenFramesProvider: {
                screenQueries += 1
                return screens
            },
            notificationCenter: center,
            ordersOnScreen: false,
            startsTimer: false,
            installsKeyMonitor: false
        )
        defer { driver.tearDown() }

        let model = BreakCurtainModel()
        driver.showOrUpdate(snapshot: model.start(preset: .eyeRest20s, nowMs: 1_000))
        #expect(screenQueries == 1)
        let primary = try #require(driver.windows.first)
        let secondary = driver.windows[1]
        #expect(primary.orderFrontCount == 1)
        #expect(secondary.orderFrontCount == 1)
        #expect(primary.keyReassertCount == 0)

        // Twenty 50 ms ticks plus an extend redraw the countdown only. A panel that was never ordered on screen
        // reports isKeyWindow == false, so each update takes key back on the primary panel (Esc keeps skipping)
        // without ordering it front again.
        for step in 1...20 {
            driver.showOrUpdate(snapshot: model.tick(nowMs: 1_000 + Int64(step) * 50))
        }
        driver.showOrUpdate(snapshot: model.extend())
        #expect(screenQueries == 1)
        #expect(primary.orderFrontCount == 1)
        #expect(secondary.orderFrontCount == 1)
        #expect(primary.keyReassertCount == 21)
        #expect(secondary.keyReassertCount == 0)

        // A display change reconciles once, orders only the new panel, and keeps the existing ones as they are.
        screens.append(NSRect(x: 1512, y: 0, width: 1920, height: 1080))
        center.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)
        #expect(screenQueries == 2)
        #expect(driver.overlayCount == 3)
        #expect(primary.orderFrontCount == 1)
        #expect(secondary.orderFrontCount == 1)
        #expect(driver.windows[2].orderFrontCount == 1)
    }

    @Test func primaryPanelTakesKeyBackOnlyWhenShownAndNotKey() {
        // A primary panel that lost key to another app takes it back; one that is still key is left alone.
        #expect(BreakCurtainPanel.needsKeyReassert(isPrimaryScreen: true, isShown: true, isKey: false))
        #expect(!BreakCurtainPanel.needsKeyReassert(isPrimaryScreen: true, isShown: true, isKey: true))
        // Secondary curtains never become key, and a torn-down or not-yet-shown panel never grabs focus.
        #expect(!BreakCurtainPanel.needsKeyReassert(isPrimaryScreen: false, isShown: true, isKey: false))
        #expect(!BreakCurtainPanel.needsKeyReassert(isPrimaryScreen: true, isShown: false, isKey: false))

        let panel = BreakCurtainPanel(
            contentRect: NSRect(x: 0, y: 0, width: 1512, height: 982),
            isPrimaryScreen: true,
            ordersOnScreen: false
        )
        panel.reassertKeyIfNeeded()
        #expect(panel.keyReassertCount == 0, "a panel that was never shown does not take key")
        let model = BreakCurtainModel()
        panel.render(snapshot: model.start(preset: .eyeRest20s, nowMs: 1_000), frame: panel.surfaceFrame)
        panel.reassertKeyIfNeeded()
        #expect(panel.keyReassertCount == 1)
        #expect(panel.orderFrontCount == 1, "taking key back does not order the panel front again")
        panel.tearDown()
        panel.reassertKeyIfNeeded()
        #expect(panel.keyReassertCount == 1, "a torn-down panel does not take key")
    }

    @Test func appDelegateWiresBreakCurtainCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("break-curtain-delegate")
        let timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", timingURL.path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let curtain = try #require(delegate.breakCurtain)
        #expect(!curtain.isActive)
        #expect(!delegate.model.isBreakCurtainActive)

        // Start preset commands and verify active state.
        delegate.runFlashCommand("break_eye_rest")
        #expect(curtain.isActive)
        #expect(curtain.model.preset == .eyeRest20s)
        #expect(delegate.model.isBreakCurtainActive)

        delegate.runFlashCommand("break_stretch")
        #expect(curtain.model.preset == .stretch2m)

        delegate.runFlashCommand("break_pause")
        #expect(curtain.model.preset == .pause5m)

        // Toggle command skips when active.
        delegate.runFlashCommand("break_curtain")
        #expect(!curtain.isActive)
        #expect(!delegate.model.isBreakCurtainActive)

        // Start via menu action then verify shutdown tears everything down cleanly.
        delegate.menuActions.startBreakCurtain(.eyeRest20s)
        #expect(curtain.isActive)
        delegate.shutdown()
        #expect(delegate.breakCurtain == nil)
        #expect(!delegate.model.isBreakCurtainActive)
        #expect(!curtain.isActive)
    }
}
