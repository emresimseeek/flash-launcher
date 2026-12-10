import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Battery Health, Cycle Count & Charge-Target Alert HUD")
@MainActor
struct BatteryHealthTests {
    @Test func healthThresholdsFormattingAndDesktopFallback() {
        #expect(BatteryHealthModel.computeMaxCapacityPercent(maxMah: 4_850, designMah: 5_103) == 95)
        #expect(BatteryHealthModel.computeMaxCapacityPercent(maxMah: 0, designMah: 5_103) == nil)

        let normal = BatteryReading(
            hasBattery: true, currentPercent: 84, isCharging: true, isPluggedIn: true, maxCapacityPercent: 80)
        let fair = BatteryReading(
            hasBattery: true, currentPercent: 70, isCharging: false, isPluggedIn: false, maxCapacityPercent: 79)
        let fairLow = BatteryReading(
            hasBattery: true, currentPercent: 60, isCharging: false, isPluggedIn: false, maxCapacityPercent: 60)
        let service = BatteryReading(
            hasBattery: true, currentPercent: 50, isCharging: false, isPluggedIn: false, maxCapacityPercent: 59)

        #expect(BatteryHealthModel.condition(for: normal) == .normal)
        #expect(BatteryHealthModel.condition(for: fair) == .fair)
        #expect(BatteryHealthModel.condition(for: fairLow) == .fair)
        #expect(BatteryHealthModel.condition(for: service) == .serviceRecommended)
        #expect(BatteryHealthModel.condition(for: .desktopAC) == .desktopNoBattery)

        #expect(BatteryHealthModel.formatMinutesRemaining(135) == "2h 15m")
        #expect(BatteryHealthModel.formatMinutesRemaining(45) == "45m")
        #expect(BatteryHealthModel.formatMinutesRemaining(nil) == "--")
        #expect(BatteryHealthModel.formatWatts(28.44) == "+28.4 W")
        #expect(BatteryHealthModel.formatWatts(-11.26) == "-11.3 W")
        #expect(BatteryHealthModel.formatCelsius(31.42) == "31.4 C")

        // Desktop Mac graceful AC Power display.
        let model = BatteryHealthModel()
        _ = model.applyReading(.desktopAC)
        let snap = model.snapshot(isShown: true)
        #expect(snap.heroTitle == "AC Power")
        #expect(snap.heroSubtitle == "No Internal Battery")
        #expect(!snap.isTargetReached)
        #expect(snap.targetBannerText == nil)
    }

    @Test func chargeTargetAlertTriggersOnceAndRespectsHysteresisAndUnplugReset() {
        let model = BatteryHealthModel()
        model.setChargeTarget(.pct80)

        // Below threshold -> no alert.
        #expect(
            !model.applyReading(
                BatteryReading(hasBattery: true, currentPercent: 79, isCharging: true, isPluggedIn: true)))
        #expect(!model.isTargetReached)

        // Crossing 80% while plugged in triggers one-shot alert.
        #expect(
            model.applyReading(
                BatteryReading(hasBattery: true, currentPercent: 80, isCharging: true, isPluggedIn: true)))
        #expect(model.isTargetReached)

        // Repeated polls at 80%/81% do NOT spam alerts.
        #expect(
            !model.applyReading(
                BatteryReading(hasBattery: true, currentPercent: 80, isCharging: true, isPluggedIn: true)))
        #expect(
            !model.applyReading(
                BatteryReading(hasBattery: true, currentPercent: 81, isCharging: true, isPluggedIn: true)))

        // Small fluctuation down to 78% (within 3% hysteresis) stays latched.
        #expect(
            !model.applyReading(
                BatteryReading(hasBattery: true, currentPercent: 78, isCharging: true, isPluggedIn: true)))
        #expect(
            !model.applyReading(
                BatteryReading(hasBattery: true, currentPercent: 80, isCharging: true, isPluggedIn: true)))

        // Dropping to <= 77% (target - 3) resets hysteresis so next 80% triggers again.
        #expect(
            !model.applyReading(
                BatteryReading(hasBattery: true, currentPercent: 77, isCharging: false, isPluggedIn: true)))
        #expect(
            model.applyReading(
                BatteryReading(hasBattery: true, currentPercent: 80, isCharging: true, isPluggedIn: true)))

        // Unplugging resets hysteresis immediately.
        #expect(
            !model.applyReading(
                BatteryReading(hasBattery: true, currentPercent: 80, isCharging: false, isPluggedIn: false)))
        #expect(!model.isTargetReached)
        #expect(
            model.applyReading(
                BatteryReading(hasBattery: true, currentPercent: 80, isCharging: true, isPluggedIn: true)))
    }

    @Test func atomicJsonStoreRoundTripAndCorruptQuarantine() throws {
        let scratch = Scratch("battery-health-store")
        let url = scratch.url.appending(path: BatteryHealthMetrics.storeFileName)
        let store = FileBatteryHealthStore(fileURL: url)

        #expect(store.load() == BatteryHealthConfig(chargeTarget: .off))

        let saved = BatteryHealthConfig(chargeTarget: .pct80)
        store.save(saved)
        #expect(store.load() == saved)

        // Corrupt JSON is quarantined to `.corrupt` and defaults cleanly.
        try Data("invalid-json{".utf8).write(to: url, options: [.atomic])
        #expect(store.load() == BatteryHealthConfig(chargeTarget: .off))
        #expect(FileManager.default.fileExists(atPath: store.corruptBackupURL.path(percentEncoded: false)))
    }

    @Test func controllerTimerLifecyclePrivacyLogsAndLivePanelProperties() throws {
        let rec = RecordingBatteryHealthDriver(
            seededReading: BatteryReading(
                hasBattery: true,
                currentPercent: 82,
                isCharging: true,
                isPluggedIn: true,
                cycleCount: 142,
                maxCapacityPercent: 94,
                designCapacityMah: 5_103,
                maxCapacityMah: 4_800,
                temperatureCelsius: 31.2,
                watts: 28.4,
                minutesRemaining: 35
            )
        )
        let log = RecordingLogSink()
        let controller = BatteryHealthController(store: InMemoryBatteryHealthStore(), driver: rec, log: log)

        // Zero timer and zero panel while hidden with charge target Off.
        #expect(!controller.isShown)
        #expect(!rec.hasRefreshTimer)

        // Showing HUD reads battery and arms timer; hiding with target Off disarms timer.
        #expect(controller.toggle())
        #expect(controller.isShown)
        #expect(rec.hasRefreshTimer)
        #expect(rec.readCount == 1)

        #expect(!controller.toggle())
        #expect(!controller.isShown)
        #expect(!rec.hasRefreshTimer)

        // Enabling 80% target keeps 60s timer armed even while panel is hidden, and detects target reached.
        #expect(controller.toggleTarget80() == .pct80)
        #expect(rec.hasRefreshTimer)
        #expect(controller.model.isTargetReached)

        // Turning target back Off while hidden disarms timer completely.
        #expect(controller.toggleTarget80() == .off)
        #expect(!rec.hasRefreshTimer)

        // Verify numeric-only privacy-safe log lines.
        #expect(
            log.lines.contains {
                $0.contains("battery_health")
                    && $0.contains("pct=82")
                    && $0.contains("target=80")
                    && $0.contains("reached=1")
            }
        )

        // Live driver holds zero panel and zero timer while hidden.
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveBatteryHealthDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            usesSystemIOKit: false,
            startsTimer: false
        )
        defer { liveDriver.tearDown() }

        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.hasRefreshTimer)

        let model = BatteryHealthModel(config: BatteryHealthConfig(chargeTarget: .pct80))
        _ = model.applyReading(rec.seededReading)
        liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true))

        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(panel.renderedHeroTitle == "82%")
        #expect(panel.isTargetBannerVisible)
        #expect(panel.isFloatingPanel)
        #expect(panel.isMovable)
        #expect(panel.isMovableByWindowBackground)
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        liveDriver.hide()
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
    }

    @Test func appDelegateWiresBatteryHealthCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("battery-health-delegate")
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

        let hud = try #require(delegate.batteryHealth)
        #expect(!hud.isShown)
        #expect(hud.chargeTarget == .off)
        #expect(!delegate.model.isBatteryHealthVisible)

        // Open, refresh, and toggle 80% target via Flash commands.
        delegate.runFlashCommand("battery_health")
        #expect(hud.isShown)
        #expect(delegate.model.isBatteryHealthVisible)

        delegate.runFlashCommand("battery_health_refresh")
        delegate.runFlashCommand("battery_target_80")
        #expect(hud.chargeTarget == .pct80)
        #expect(delegate.model.batteryChargeTarget == .pct80)

        // Menu actions update target and hide panel cleanly.
        delegate.menuActions.selectBatteryChargeTarget(.pct85)
        #expect(hud.chargeTarget == .pct85)
        delegate.menuActions.toggleBatteryHealth()
        #expect(!hud.isShown)
        #expect(!delegate.model.isBatteryHealthVisible)

        // Shutdown cleans up timers and references cleanly.
        delegate.shutdown()
        #expect(delegate.batteryHealth == nil)
        #expect(!delegate.model.isBatteryHealthVisible)
        #expect(delegate.model.batteryChargeTarget == .off)
    }
}
