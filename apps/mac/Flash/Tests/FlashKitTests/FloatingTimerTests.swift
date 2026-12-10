import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Floating Timer & Stopwatch HUD")
@MainActor
struct FloatingTimerTests {
    @Test func clockFormattingHandlesCountdownTenthsHoursAndPartialSecondCeiling() {
        #expect(FloatingTimerModel.formatClock(ms: 0, includeTenths: false) == "00:00")
        #expect(FloatingTimerModel.formatClock(ms: 1, includeTenths: false) == "00:01")
        #expect(FloatingTimerModel.formatClock(ms: 100, includeTenths: false) == "00:01")
        #expect(FloatingTimerModel.formatClock(ms: 1_000, includeTenths: false) == "00:01")
        #expect(FloatingTimerModel.formatClock(ms: 65_000, includeTenths: false) == "01:05")
        #expect(FloatingTimerModel.formatClock(ms: 3_661_000, includeTenths: false) == "1:01:01")

        #expect(FloatingTimerModel.formatClock(ms: 0, includeTenths: true) == "00:00.0")
        #expect(FloatingTimerModel.formatClock(ms: 1_250, includeTenths: true) == "00:01.2")
        #expect(FloatingTimerModel.formatClock(ms: 72_490, includeTenths: true) == "01:12.4")
        #expect(FloatingTimerModel.formatClock(ms: 3_661_900, includeTenths: true) == "1:01:01.9")

        #expect(FloatingTimerModel.clampCountdownSeconds(1) == 10)
        #expect(FloatingTimerModel.clampCountdownSeconds(10) == 10)
        #expect(FloatingTimerModel.clampCountdownSeconds(1_500) == 1_500)
        #expect(FloatingTimerModel.clampCountdownSeconds(99_999) == 28_800)
    }

    @Test func driftFreeMonotonicTickPauseResumeAndSingleShotCompletion() {
        let driver = RecordingFloatingTimerDriver()
        var nowMs: Int64 = 10_000
        let controller = FloatingTimerController(driver: driver, nowMsProvider: { nowMs })

        #expect(!driver.isShown)
        #expect(!driver.isTicking)
        #expect(controller.state == .idle)

        // Start a 10-second countdown (minimum clamped duration).
        controller.startCountdown(seconds: 5, label: "Quick 10s")
        #expect(controller.model.targetMs == 10_000)
        #expect(controller.model.remainingMs == 10_000)
        #expect(controller.state == .running)
        #expect(driver.isShown)
        #expect(driver.isTicking)

        // Advance 3.5 seconds monotonically -> zero drift.
        nowMs += 3_500
        controller.tick()
        #expect(controller.model.remainingMs == 6_500)
        #expect(!controller.model.justCompleted)
        #expect(abs(controller.model.progress01 - 0.35) < 0.001)
        #expect(controller.model.formatReadout() == "00:07")

        // Pause settles elapsed time and immediately disables active timer.
        nowMs += 1_500
        controller.togglePlayPause()
        #expect(controller.state == .paused)
        #expect(controller.model.remainingMs == 5_000)
        #expect(!driver.isTicking)

        // Time passing while paused never advances countdown.
        nowMs += 60_000
        controller.tick()
        #expect(controller.model.remainingMs == 5_000)

        // Resume and cross zero -> justCompleted fires ONCE and stops ticking.
        controller.togglePlayPause()
        #expect(controller.state == .running)
        #expect(driver.isTicking)

        nowMs += 5_200
        controller.tick()
        #expect(controller.state == .completed)
        #expect(controller.model.remainingMs == 0)
        #expect(controller.model.justCompleted)
        #expect(controller.model.progress01 == 1.0)
        #expect(controller.summaryText == "00:00 \u{00B7} Done")
        #expect(!driver.isTicking)

        // Next tick clears single-shot justCompleted flag.
        nowMs += 500
        controller.tick()
        #expect(!controller.model.justCompleted)
        #expect(controller.state == .completed)
    }

    @Test func extendAddsMinutesCapsAtEightHoursAndResumesFromCompletedToPaused() {
        let driver = RecordingFloatingTimerDriver()
        var nowMs: Int64 = 1_000
        let controller = FloatingTimerController(driver: driver, nowMsProvider: { nowMs })

        controller.startCountdown(seconds: 10, label: "Sprint")
        nowMs += 10_000
        controller.tick()
        #expect(controller.state == .completed)

        // Extending a completed timer by +1m transitions to paused with 60s remaining.
        driver.onExtend1m?()
        #expect(controller.state == .paused)
        #expect(controller.model.remainingMs == 60_000)
        #expect(controller.model.targetMs == 60_000)
        #expect(!controller.model.justCompleted)

        // +5m adds 300s cleanly.
        driver.onExtend5m?()
        #expect(controller.model.remainingMs == 360_000)

        // Huge extension clamps cleanly at 28,800 seconds (8 hours).
        controller.extend(seconds: 100_000)
        #expect(controller.model.remainingMs == 28_800_000)
        #expect(controller.model.formatReadout() == "8:00:00")

        // Reset restores idle state with zero ticking.
        driver.onReset?()
        #expect(controller.state == .idle)
        #expect(!driver.isTicking)
    }

    @Test func stopwatchCountsIndefinitelyAndCapsLapsAtTwenty() {
        let driver = RecordingFloatingTimerDriver()
        var nowMs: Int64 = 5_000
        let controller = FloatingTimerController(driver: driver, nowMsProvider: { nowMs })

        controller.startStopwatch()
        #expect(controller.mode == .stopwatch)
        #expect(controller.state == .running)
        #expect(driver.isTicking)

        nowMs += 12_300
        controller.tick()
        #expect(controller.model.elapsedMs == 12_300)
        #expect(controller.model.formatReadout() == "00:12.3")
        #expect(controller.summaryText == "00:12.3 \u{00B7} Stopwatch")

        // Record 25 laps -> strictly capped at 20.
        for lapIndex in 1...25 {
            nowMs += 1_000
            controller.tick()
            let added = controller.recordLap()
            if lapIndex <= FloatingTimerMetrics.maxLaps {
                #expect(added)
            } else {
                #expect(!added)
            }
        }
        #expect(controller.model.laps.count == 20)
        #expect(controller.summaryText.hasSuffix("\u{00B7} 20 laps"))

        // Switching back to countdown resets ticking cleanly.
        controller.switchMode(.countdown)
        #expect(controller.mode == .countdown)
        #expect(controller.state == .idle)
        #expect(!driver.isTicking)
    }

    @Test func countdownSpanningSleepCompletesOnceOnTheFirstTickAfterWake() {
        let driver = RecordingFloatingTimerDriver()
        var nowMs: Int64 = 10_000
        let controller = FloatingTimerController(driver: driver, nowMsProvider: { nowMs })
        var statusCount = 0
        controller.onStatus = { _ in statusCount += 1 }

        controller.startPreset(.focus25)
        #expect(statusCount == 1)
        nowMs += 1_000
        controller.tick()
        #expect(controller.model.remainingMs == 1_499_000)

        // One hour asleep reaches the model as a single gap on the first tick after wake.
        nowMs += 3_600_000
        controller.tick()
        #expect(controller.state == .completed)
        #expect(controller.model.remainingMs == 0)
        #expect(controller.model.justCompleted)
        #expect(!driver.isTicking)
        #expect(driver.tickingHistory == [true, false])
        #expect(statusCount == 2)

        // The completion never repeats on later ticks.
        nowMs += 100
        controller.tick()
        #expect(controller.state == .completed)
        #expect(!controller.model.justCompleted)
        #expect(driver.tickingHistory == [true, false])
        #expect(statusCount == 2)
    }

    @Test func stopwatchKeepsTheTimeSpentAsleep() {
        let driver = RecordingFloatingTimerDriver()
        var nowMs: Int64 = 5_000
        let controller = FloatingTimerController(driver: driver, nowMsProvider: { nowMs })

        controller.startStopwatch()
        nowMs += 2_000
        controller.tick()
        nowMs += 3_600_000
        controller.tick()
        #expect(controller.model.elapsedMs == 3_602_000)
        #expect(controller.model.formatReadout() == "1:00:02.0")
        #expect(controller.state == .running)
    }

    @Test func defaultClockConvertsSleepCountingNanosecondsToWholeMilliseconds() {
        #expect(FloatingTimerController.sleepCountingMilliseconds(fromNanoseconds: 0) == 0)
        #expect(FloatingTimerController.sleepCountingMilliseconds(fromNanoseconds: 1_999_999) == 1)
        #expect(FloatingTimerController.sleepCountingMilliseconds(fromNanoseconds: 3_600_000_000_000) == 3_600_000)
        #expect(FloatingTimerController.sleepCountingMilliseconds(fromNanoseconds: UInt64.max) == 18_446_744_073_709)
    }

    @Test func liveOverlayPanelIsDraggableNonActivatingTopRightDockedAndZeroTimerWhenPaused() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let driver = LiveFloatingTimerDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false
        )
        defer { driver.hide() }

        #expect(driver.panel == nil)
        #expect(!driver.isShown)
        #expect(!driver.isTicking)

        let model = FloatingTimerModel()
        driver.show(snapshot: model.snapshot())
        let panel = try #require(driver.panel)
        #expect(driver.isShown)
        #expect(!driver.isTicking)
        #expect(panel.isMovable)
        #expect(panel.isMovableByWindowBackground)
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        let docked = FloatingTimerOverlayPanel.topRightFrame(in: visible)
        #expect(docked.origin.x == visible.maxX - FloatingTimerMetrics.pillWidth - FloatingTimerMetrics.screenMargin)
        #expect(docked.origin.y == visible.maxY - FloatingTimerMetrics.pillHeight - FloatingTimerMetrics.screenMargin)

        driver.setTicking(true)
        #expect(driver.isTicking)
        driver.setTicking(false)
        #expect(!driver.isTicking)

        driver.setTicking(true)
        driver.hide()
        #expect(!driver.isShown)
        #expect(!driver.isTicking)
    }

    @Test func appDelegateWiresFloatingTimerCommandsPresetsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("floating-timer-delegate")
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

        let timerHud = try #require(delegate.floatingTimer)
        #expect(!timerHud.isShown)
        #expect(!timerHud.isTicking)
        #expect(!delegate.model.isFloatingTimerVisible)

        // Flash command toggles HUD visible without starting an idle timer.
        delegate.runFlashCommand("floating_timer")
        #expect(timerHud.isShown)
        #expect(!timerHud.isTicking)
        #expect(delegate.model.isFloatingTimerVisible)

        // Start a 5-minute preset via menu action.
        delegate.menuActions.startFloatingTimerPreset(.break5)
        #expect(timerHud.state == .running)
        #expect(timerHud.isTicking)
        #expect(timerHud.model.targetMs == 300_000)

        // Extend +1m and pause via menu actions.
        delegate.menuActions.extendFloatingTimer(FloatingTimerMetrics.extend1mSeconds)
        #expect(timerHud.model.remainingMs > 300_000)
        delegate.menuActions.toggleFloatingTimerPlayPause()
        #expect(timerHud.state == .paused)
        #expect(!timerHud.isTicking)

        // Start stopwatch via Flash command.
        delegate.runFlashCommand("floating_stopwatch")
        #expect(timerHud.mode == .stopwatch)
        #expect(timerHud.state == .running)
        #expect(timerHud.isTicking)

        // Shutdown unconditionally stops ticking, hides HUD, and clears references.
        delegate.shutdown()
        #expect(delegate.floatingTimer == nil)
        #expect(!delegate.model.isFloatingTimerVisible)
        #expect(!timerHud.isShown)
        #expect(!timerHud.isTicking)
    }
}
