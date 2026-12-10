import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Night Warmth & Extra Dim")
@MainActor
struct NightDimTests {
    @Test func dimPercentClampsStrictlyBetweenZeroAndSeventyAndNeverGoesBlack() {
        #expect(NightDimModel.clampDimPercent(-50) == 0)
        #expect(NightDimModel.clampDimPercent(0) == 0)
        #expect(NightDimModel.clampDimPercent(35) == 35)
        #expect(NightDimModel.clampDimPercent(70) == 70)
        #expect(NightDimModel.clampDimPercent(100) == 70)
        #expect(NightDimModel.clampDimPercent(999) == 70)

        let model = NightDimModel(isEnabled: true, warmthKelvin: 2700, dimPercent: 95)
        #expect(model.dimPercent == 70)
        #expect(model.stepDim(by: 20) == 70)
        #expect(model.stepDim(by: -100) == 0)
        #expect(model.setDim(percent: 100) == 70)

        let maxTint = model.overlayTint
        #expect(maxTint.dimAlpha <= 0.70)
        #expect(maxTint.alpha <= NightDimMetrics.maxCombinedAlpha)
        #expect(maxTint.alpha < 0.80)
    }

    @Test func warmthKelvinClampsBetween2700And6500WithPresetsAndStatusLabels() {
        #expect(NightDimModel.clampKelvin(1200) == 2700)
        #expect(NightDimModel.clampKelvin(2700) == 2700)
        #expect(NightDimModel.clampKelvin(4500) == 4500)
        #expect(NightDimModel.clampKelvin(6500) == 6500)
        #expect(NightDimModel.clampKelvin(9000) == 6500)

        let model = NightDimModel()
        #expect(!model.isEnabled)
        #expect(model.warmthKelvin == 6500)
        #expect(model.dimPercent == 0)
        #expect(model.statusText == "Off")

        model.setEnabled(true)
        model.setPreset(.night)
        #expect(model.warmthKelvin == 2700)
        #expect(model.dimPercent == 50)
        #expect(model.statusText == "Night 2700K \u{00B7} Dim 50%")

        _ = model.setDim(percent: 35)
        #expect(model.statusText == "Night 2700K \u{00B7} Dim 35%")

        model.setPreset(.amber)
        #expect(model.warmthKelvin == 3400)
        #expect(model.dimPercent == 35)
        #expect(model.statusText == "Amber 3400K \u{00B7} Dim 35%")

        model.setPreset(.warm)
        #expect(model.warmthKelvin == 4500)
        #expect(model.dimPercent == 20)
        #expect(model.statusText == "Warm 4500K \u{00B7} Dim 20%")

        model.setPreset(.daylight)
        #expect(model.warmthKelvin == 6500)
        #expect(model.dimPercent == 0)
        #expect(model.statusText == "Daylight 6500K \u{00B7} Dim 0%")

        _ = model.stepWarmth(by: -5000)
        #expect(model.warmthKelvin == 2700)
        _ = model.stepWarmth(by: 5000)
        #expect(model.warmthKelvin == 6500)

        model.reset()
        #expect(!model.isEnabled)
        #expect(model.warmthKelvin == 6500)
        #expect(model.dimPercent == 0)
        #expect(model.statusText == "Off")
    }

    @Test func overlayTintIsDeterministicMonotonicAcrossKelvinAndDim() {
        let neutral = NightDimModel.computeTint(warmthKelvin: 6500, dimPercent: 0)
        #expect(neutral.alpha == 0)
        #expect(neutral.dimAlpha == 0)
        #expect(neutral.warmthAlpha == 0)
        #expect(neutral.warmthFraction == 0)

        let pureDim = NightDimModel.computeTint(warmthKelvin: 6500, dimPercent: 40)
        #expect(pureDim.red == 0)
        #expect(pureDim.green == 0)
        #expect(pureDim.blue == 0)
        #expect(abs(pureDim.dimAlpha - 0.40) < 0.0001)
        #expect(abs(pureDim.alpha - 0.40) < 0.0001)

        let warm = NightDimModel.computeTint(warmthKelvin: 4500, dimPercent: 0)
        let amber = NightDimModel.computeTint(warmthKelvin: 3400, dimPercent: 0)
        let night = NightDimModel.computeTint(warmthKelvin: 2700, dimPercent: 0)
        #expect(warm.warmthFraction < amber.warmthFraction)
        #expect(amber.warmthFraction < night.warmthFraction)
        #expect(warm.warmthAlpha < amber.warmthAlpha)
        #expect(amber.warmthAlpha < night.warmthAlpha)
        #expect(night.red > night.green && night.green > night.blue)

        let nightDim35 = NightDimModel.computeTint(warmthKelvin: 2700, dimPercent: 35)
        let nightDim70 = NightDimModel.computeTint(warmthKelvin: 2700, dimPercent: 70)
        #expect(night.alpha < nightDim35.alpha)
        #expect(nightDim35.alpha < nightDim70.alpha)
        #expect(nightDim70.alpha <= NightDimMetrics.maxCombinedAlpha)
    }

    @Test func controllerTogglePresetsStepsResetAndZeroOverlayWhenDisabled() {
        let driver = RecordingNightDimDriver(simulatedScreenCount: 2)
        var statuses: [String] = []
        let controller = NightDimController(driver: driver)
        controller.onStatus = { statuses.append($0) }

        #expect(!controller.isEnabled)
        #expect(!driver.isActive)
        #expect(driver.overlayCount == 0)

        // First toggle from neutral defaults enables Warm preset across all attached displays.
        #expect(controller.toggle())
        #expect(controller.isEnabled)
        #expect(controller.warmthKelvin == NightDimMetrics.warmKelvin)
        #expect(controller.dimPercent == NightDimMetrics.warmDimPercent)
        #expect(driver.isActive)
        #expect(driver.overlayCount == 2)
        #expect(statuses.last == "Warm 4500K \u{00B7} Dim 20%")

        // Applying Night preset updates live tint immediately.
        controller.setPreset(.night)
        #expect(controller.isEnabled)
        #expect(controller.warmthKelvin == 2700)
        #expect(controller.dimPercent == 50)
        #expect(driver.lastTint == controller.model.overlayTint)

        // Stepping dimmer clamps safely at 70%.
        _ = controller.stepDim(by: 50)
        #expect(controller.dimPercent == 70)

        // Daylight preset disables the overlay so zero windows stay open.
        controller.setPreset(.daylight)
        #expect(!controller.isEnabled)
        #expect(!driver.isActive)
        #expect(driver.overlayCount == 0)

        // Stepping warmer from off automatically enables overlay.
        _ = controller.stepWarmth(by: -1000)
        #expect(controller.isEnabled)
        #expect(controller.warmthKelvin == 5500)
        #expect(driver.isActive)

        // Reset restores neutral daylight and clears all overlays.
        controller.reset()
        #expect(!controller.isEnabled)
        #expect(controller.warmthKelvin == 6500)
        #expect(controller.dimPercent == 0)
        #expect(!driver.isActive)
        #expect(driver.overlayCount == 0)
    }

    @Test func multiScreenDriverCreatesClickThroughWindowsAndSyncsOnScreenChanges() {
        let center = NotificationCenter()
        var displays: [NSRect] = [
            NSRect(x: 0, y: 0, width: 1512, height: 982),
            NSRect(x: 1512, y: 0, width: 2560, height: 1440),
        ]
        let driver = MultiScreenNightDimDriver(
            screenFramesProvider: { displays },
            notificationCenter: center,
            ordersWindowsOnScreen: false
        )

        #expect(driver.overlayCount == 0)
        #expect(!driver.isActive)

        let tint = NightDimModel.computeTint(warmthKelvin: 2700, dimPercent: 35)
        driver.apply(tint: tint)

        #expect(driver.isActive)
        #expect(driver.overlayCount == 2)
        for (window, expectedFrame) in zip(driver.windows, displays) {
            #expect(window.ignoresMouseEvents)
            #expect(!window.canBecomeKey)
            #expect(!window.canBecomeMain)
            #expect(!window.hasShadow)
            #expect(window.level == .screenSaver)
            #expect(window.collectionBehavior.contains(.canJoinAllSpaces))
            #expect(window.collectionBehavior.contains(.fullScreenAuxiliary))
            #expect(window.collectionBehavior.contains(.stationary))
            #expect(window.collectionBehavior.contains(.ignoresCycle))
            #expect(window.surfaceFrame == expectedFrame)
            #expect(window.appliedTint == tint)
            #expect(window.isShown)
        }

        // Attach a third monitor and fire didChangeScreenParametersNotification.
        displays.append(NSRect(x: -1920, y: 0, width: 1920, height: 1080))
        center.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)
        #expect(driver.overlayCount == 3)
        #expect(driver.windows[2].surfaceFrame == displays[2])
        #expect(driver.windows[2].ignoresMouseEvents)

        // Detach monitors down to 1 and sync.
        displays = [NSRect(x: 0, y: 0, width: 1512, height: 982)]
        driver.syncScreens()
        #expect(driver.overlayCount == 1)
        #expect(driver.windows[0].surfaceFrame == displays[0])

        // Disable removes every overlay window cleanly.
        driver.removeAll()
        #expect(driver.overlayCount == 0)
        #expect(!driver.isActive)
    }

    @Test func appDelegateWiresNightDimCommandsMenuPresetsStepsAndShutdownCleanup() throws {
        let scratch = Scratch("night-dim-delegate")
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

        let overlay = try #require(delegate.nightDim)
        #expect(!overlay.isEnabled)
        #expect(!delegate.model.isNightDimEnabled)
        #expect(delegate.model.nightDimSummary == "Off")

        // Flash command toggles Night Warmth & Extra Dim on.
        delegate.runFlashCommand("night_dim")
        #expect(overlay.isEnabled)
        #expect(delegate.model.isNightDimEnabled)
        #expect(delegate.model.nightDimSummary == "Warm 4500K \u{00B7} Dim 20%")

        // Menu preset switches to Night 2700K and step dimmer clamps safely.
        delegate.menuActions.applyNightDimPreset(.night)
        #expect(overlay.warmthKelvin == 2700)
        #expect(overlay.dimPercent == 50)
        delegate.menuActions.stepNightDim(true)
        #expect(overlay.dimPercent == 60)
        delegate.menuActions.stepNightWarmth(false)
        #expect(overlay.warmthKelvin == 3100)

        // Reset command restores neutral off state.
        delegate.runFlashCommand("night_dim_reset")
        #expect(!overlay.isEnabled)
        #expect(!delegate.model.isNightDimEnabled)
        #expect(delegate.model.nightDimSummary == "Off")

        // Re-enable, then verify shutdown unconditionally disables overlays and clears references.
        delegate.menuActions.applyNightDimPreset(.amber)
        #expect(overlay.isEnabled)
        delegate.shutdown()
        #expect(delegate.nightDim == nil)
        #expect(!delegate.model.isNightDimEnabled)
        #expect(delegate.model.nightDimSummary == "Off")
        #expect(!overlay.isEnabled)
    }
}
