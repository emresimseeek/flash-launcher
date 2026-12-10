import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("External & Per-Display Monitor Brightness HUD")
@MainActor
struct MonitorBrightnessTests {
    private static func makeSampleDisplays() -> [MonitorDisplayItem] {
        [
            MonitorDisplayItem(
                displayID: 100,
                slotKey: "builtin-1",
                displayIndex: 1,
                displayName: "Built-in Retina XDR",
                resolutionLabel: "3024\u{00D7}1964",
                isBuiltIn: true,
                isMain: true,
                controlMode: .hardware,
                brightnessPercent: 100,
                screenFrame: CGRect(x: 0, y: 0, width: 1512, height: 982)
            ),
            MonitorDisplayItem(
                displayID: 200,
                slotKey: "external-1",
                displayIndex: 2,
                displayName: "LG UltraFine 5K SN998877",
                resolutionLabel: "5120\u{00D7}2880",
                isBuiltIn: false,
                isMain: false,
                controlMode: .softwareDimmer,
                brightnessPercent: 100,
                screenFrame: CGRect(x: 1512, y: 0, width: 2560, height: 1440)
            ),
            MonitorDisplayItem(
                displayID: 300,
                slotKey: "external-2",
                displayIndex: 3,
                displayName: "Dell U2723QE EDID-4412",
                resolutionLabel: "3840\u{00D7}2160",
                isBuiltIn: false,
                isMain: false,
                controlMode: .softwareDimmer,
                brightnessPercent: 100,
                screenFrame: CGRect(x: 4072, y: 0, width: 1920, height: 1080)
            ),
        ]
    }

    @Test func multiDisplayIndependentControlAndSyncAllMode() {
        let driver = RecordingMonitorBrightnessDriver(stubDisplays: Self.makeSampleDisplays())
        let store = MemoryMonitorBrightnessStore()
        let controller = MonitorBrightnessController(driver: driver, store: store)
        controller.show()

        #expect(controller.model.displays.count == 3)
        #expect(!controller.model.isSynced)
        #expect(controller.activeDimmerCount == 0)

        // Independent control: dimming display 200 leaves displays 100 and 300 untouched.
        controller.setBrightness(displayID: 200, percent: 65)
        #expect(controller.model.displays[0].brightnessPercent == 100)
        #expect(controller.model.displays[1].brightnessPercent == 65)
        #expect(controller.model.displays[2].brightnessPercent == 100)
        #expect(controller.activeDimmerCount == 1)

        // Enabling Sync All aligns every display to the selected display (200 -> 65%).
        controller.toggleSync()
        #expect(controller.model.isSynced)
        #expect(controller.model.displays.allSatisfy { $0.brightnessPercent == 65 })
        // Only the 2 software-dimmer external displays hold active dimmers (hardware display 100 has 0 dimmer).
        #expect(controller.activeDimmerCount == 2)

        // Adjusting any display while synced updates every display together.
        controller.stepSelected(delta: -5)
        #expect(controller.model.displays.allSatisfy { $0.brightnessPercent == 60 })
    }

    @Test func blackoutFloorCeilingProtectionPresetsAndResetAll() {
        // Strict 25% floor and 100% ceiling; software dimmer alpha strictly capped at <= 0.75.
        #expect(MonitorBrightnessModel.clampBrightness(-50) == 25)
        #expect(MonitorBrightnessModel.clampBrightness(0) == 25)
        #expect(MonitorBrightnessModel.clampBrightness(24) == 25)
        #expect(MonitorBrightnessModel.clampBrightness(140) == 100)
        #expect(MonitorBrightnessModel.dimmerAlpha(for: 0, mode: .softwareDimmer) == 0.75)
        #expect(MonitorBrightnessModel.dimmerAlpha(for: 25, mode: .softwareDimmer) == 0.75)
        #expect(MonitorBrightnessModel.dimmerAlpha(for: 100, mode: .softwareDimmer) == 0)
        #expect(MonitorBrightnessModel.dimmerAlpha(for: 35, mode: .hardware) == 0)

        let driver = RecordingMonitorBrightnessDriver(stubDisplays: Self.makeSampleDisplays())
        let controller = MonitorBrightnessController(driver: driver)
        controller.show()
        controller.toggleSync()

        // Presets apply cleanly across all displays when synced.
        controller.applyPreset(.night)
        #expect(controller.model.displays.allSatisfy { $0.brightnessPercent == 35 })
        #expect(controller.activeDimmerCount == 2)

        controller.applyPreset(.studio)
        #expect(controller.model.displays.allSatisfy { $0.brightnessPercent == 80 })

        // Attempting to step below 25% clamps safely at 25% (no pitch-black lockout).
        controller.setBrightness(displayID: 200, percent: 5)
        #expect(controller.model.displays.allSatisfy { $0.brightnessPercent == 25 })
        #expect(driver.dimmerAlphasByDisplayID[200] == 0.75)

        // Reset All restores every display to 100% and clears every software dimmer.
        controller.resetAll()
        #expect(controller.model.displays.allSatisfy { $0.brightnessPercent == 100 })
        #expect(controller.activeDimmerCount == 0)
        #expect(driver.clearDimmersCount >= 1)
    }

    @Test func atomicJsonStoreRoundTripAndCorruptQuarantineRecovery() throws {
        let scratch = Scratch("monitor-brightness-store")
        let fileURL = scratch.url.appending(path: MonitorBrightnessMetrics.configFileName)
        let store = FileMonitorBrightnessStore(fileURL: fileURL)

        // Missing file returns clean defaults.
        #expect(store.load() == MonitorBrightnessConfig())

        // Atomic save + reload clamps and preserves only privacy-safe slot keys.
        let saved = MonitorBrightnessConfig(
            syncAllDisplays: true,
            brightnessBySlot: ["builtin-1": 80, "external-1": 10]
        )
        store.save(saved)
        let reloaded = store.load()
        #expect(reloaded.syncAllDisplays)
        #expect(reloaded.brightnessBySlot["builtin-1"] == 80)
        #expect(reloaded.brightnessBySlot["external-1"] == 25)

        // Corrupt JSON is quarantined to `.corrupt` and returns defaults without crashing.
        try "{not valid json".write(to: fileURL, atomically: true, encoding: .utf8)
        let recovered = store.load()
        #expect(recovered == MonitorBrightnessConfig())
        #expect(FileManager.default.fileExists(atPath: store.corruptBackupURL.path(percentEncoded: false)))
    }

    @Test func zeroSensitiveMonitorNameSerialOrEdidLoggingNegativeTest() {
        let driver = RecordingMonitorBrightnessDriver(stubDisplays: Self.makeSampleDisplays())
        let log = RecordingLogSink()
        let controller = MonitorBrightnessController(driver: driver, log: log)

        controller.show()
        controller.setBrightness(displayID: 200, percent: 60)
        controller.toggleSync()
        controller.applyPreset(.evening)
        controller.resetAll()
        controller.hide()

        // Numeric-only telemetry is logged.
        #expect(
            log.lines.contains {
                $0.contains("monitor_brightness")
                    && $0.contains("shown=1")
                    && $0.contains("displays=3")
                    && $0.contains("action=open")
            }
        )
        #expect(log.lines.contains { $0.contains("synced=1") && $0.contains("action=preset") })
        #expect(log.lines.contains { $0.contains("action=reset_all") })

        // Negative privacy test: NEVER log monitor names, serial numbers, or EDID strings.
        let forbiddenTokens = [
            "Built-in Retina XDR",
            "LG UltraFine",
            "SN998877",
            "Dell U2723QE",
            "EDID-4412",
        ]
        let combinedLogs = log.lines.joined(separator: "\n")
        for token in forbiddenTokens {
            #expect(!combinedLogs.contains(token))
            #expect(!controller.summaryText.contains(token))
        }
    }

    @Test func liveOverlayZeroDimmerAt100PercentEscAndShutdownTeardown() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveMonitorBrightnessDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            usesSystemDisplays: false
        )
        defer { liveDriver.tearDown() }

        // Hidden and 100%: zero HUD panel and zero dimmer panels.
        #expect(liveDriver.hudPanel == nil)
        #expect(liveDriver.activeDimmerCount == 0)

        let displays = Self.makeSampleDisplays()
        liveDriver.syncDimmerPanels(for: displays)
        #expect(liveDriver.activeDimmerCount == 0)

        // Dimming external software display 200 creates exactly 1 click-through dimmer panel.
        let dimmed = displays.map { $0.displayID == 200 ? $0.withBrightness(60) : $0 }
        liveDriver.syncDimmerPanels(for: dimmed)
        #expect(liveDriver.activeDimmerCount == 1)

        // Show HUD overlay and verify NSPanel properties & Esc dismissal.
        let snap = MonitorBrightnessSnapshot(
            isShown: true,
            displays: dimmed,
            selectedIndex: 0,
            isSynced: false,
            activeDimmerCount: liveDriver.activeDimmerCount,
            statusMessage: nil,
            summaryText: "Brightness \u{00B7} 3 displays"
        )
        liveDriver.showOrUpdate(snapshot: snap)
        let hud = try #require(liveDriver.hudPanel)
        #expect(liveDriver.isShown)
        #expect(hud.renderedRowCount == 3)
        #expect(hud.isFloatingPanel)
        #expect(hud.canBecomeKey)
        #expect(!hud.canBecomeMain)
        #expect(hud.level == .floating)

        var closed = false
        hud.onClose = { closed = true }
        hud.cancelOperation(nil)
        #expect(closed)

        // Returning all displays to 100% removes all dimmer panels; tearDown removes HUD too.
        liveDriver.syncDimmerPanels(for: displays)
        #expect(liveDriver.activeDimmerCount == 0)
        liveDriver.tearDown()
        #expect(liveDriver.hudPanel == nil)
        #expect(liveDriver.activeDimmerCount == 0)
    }

    @Test func appDelegateWiresMonitorBrightnessCommandsMenuAndShutdown() throws {
        let scratch = Scratch("monitor-brightness-delegate")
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

        let brightness = try #require(delegate.monitorBrightness)
        #expect(!brightness.isShown)
        #expect(brightness.activeDimmerCount == 0)
        #expect(!delegate.model.isMonitorBrightnessVisible)

        // Flash command toggles HUD open and closed.
        delegate.runFlashCommand("monitor_brightness")
        #expect(brightness.isShown)
        #expect(delegate.model.isMonitorBrightnessVisible)

        delegate.runFlashCommand("monitor_brightness_sync")
        #expect(delegate.model.isMonitorBrightnessSynced)

        delegate.runFlashCommand("monitor_brightness_reset")
        #expect(brightness.activeDimmerCount == 0)

        delegate.menuActions.toggleMonitorBrightness()
        #expect(!brightness.isShown)

        delegate.menuActions.toggleMonitorBrightness()
        #expect(brightness.isShown)
        delegate.shutdown()
        #expect(delegate.monitorBrightness == nil)
        #expect(!delegate.model.isMonitorBrightnessVisible)
    }

    @Test func sliderTicksReuseExistingRowViewsWithoutDestroyingSlider() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let panel = MonitorBrightnessOverlayPanel(screenFrameProvider: { visible }, ordersOnScreen: false)
        let displays = [
            MonitorDisplayItem(
                displayID: 1,
                slotKey: "builtin-1",
                displayIndex: 1,
                displayName: "Built-in Display",
                resolutionLabel: "3024x1964",
                isBuiltIn: true,
                isMain: true,
                controlMode: .hardware,
                brightnessPercent: 100,
                screenFrame: visible
            ),
            MonitorDisplayItem(
                displayID: 2,
                slotKey: "external-1",
                displayIndex: 2,
                displayName: "Studio Display",
                resolutionLabel: "2560x1440",
                isBuiltIn: false,
                isMain: false,
                controlMode: .softwareDimmer,
                brightnessPercent: 80,
                screenFrame: NSRect(x: 1440, y: 0, width: 2560, height: 1440)
            ),
        ]
        let model = MonitorBrightnessModel()
        model.load(displays: displays, config: MonitorBrightnessConfig(), shown: true)
        panel.showOrUpdate(snapshot: model.snapshot(activeDimmerCount: 1))
        let initialIDs = panel.rowIdentities
        #expect(initialIDs.count == 2)

        // Simulate continuous slider ticks: row views must be updated in place (identical object identities).
        _ = model.setBrightness(displayID: 2, percent: 65)
        panel.showOrUpdate(snapshot: model.snapshot(activeDimmerCount: 1))
        #expect(panel.rowIdentities == initialIDs)

        _ = model.setBrightness(displayID: 2, percent: 50)
        panel.showOrUpdate(snapshot: model.snapshot(activeDimmerCount: 1))
        #expect(panel.rowIdentities == initialIDs)
    }

    @Test func showAppliesSavedHardwareLevelAndHotplugUpdatesDimmers() {
        let builtIn = MonitorDisplayItem(
            displayID: 10,
            slotKey: "builtin-1",
            displayIndex: 1,
            displayName: "Built-in",
            resolutionLabel: "3024x1964",
            isBuiltIn: true,
            isMain: true,
            controlMode: .hardware,
            brightnessPercent: 100,
            screenFrame: NSRect(x: 0, y: 0, width: 1440, height: 900)
        )
        let external = MonitorDisplayItem(
            displayID: 20,
            slotKey: "external-1",
            displayIndex: 2,
            displayName: "External",
            resolutionLabel: "2560x1440",
            isBuiltIn: false,
            isMain: false,
            controlMode: .softwareDimmer,
            brightnessPercent: 100,
            screenFrame: NSRect(x: 1440, y: 0, width: 2560, height: 1440)
        )
        let savedConfig = MonitorBrightnessConfig(
            syncAllDisplays: false,
            brightnessBySlot: ["builtin-1": 65, "external-1": 55]
        )
        let store = MemoryMonitorBrightnessStore(config: savedConfig)
        let driver = RecordingMonitorBrightnessDriver(stubDisplays: [builtIn, external])
        let controller = MonitorBrightnessController(driver: driver, store: store)

        // Opening must actually apply persisted hardware brightness and external dimmer levels.
        controller.show()
        #expect(driver.applyCalls.contains(where: { $0.displayID == 10 && $0.brightnessPercent == 65 }))
        #expect(driver.applyCalls.contains(where: { $0.displayID == 20 && $0.brightnessPercent == 55 }))
        #expect(driver.activeDimmerCount == 1)

        // Hotplug unplugging the external display tears down its dimmer immediately.
        driver.simulateDisplayHotplug([builtIn])
        #expect(driver.activeDimmerCount == 0)

        // Hotplug re-attaching the external display restores its saved dimmer automatically.
        driver.simulateDisplayHotplug([builtIn, external])
        #expect(driver.activeDimmerCount == 1)
    }
}
