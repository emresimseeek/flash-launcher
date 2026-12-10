import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Menu Bar Organizer & Auto-Hide Spacer HUD")
@MainActor
struct MenuBarOrganizerTests {
    @Test func defaultDisabledStateHasZeroStatusItemsAndZeroTimers() {
        let driver = RecordingMenuBarOrganizerDriver()
        let store = MemoryMenuBarOrganizerStore()
        let controller = MenuBarOrganizerController(driver: driver, store: store)

        #expect(!controller.model.isEnabled)
        #expect(!controller.model.isCollapsed)
        #expect(controller.model.state == .disabled)
        #expect(controller.activeStatusItemCount == 0)
        #expect(!controller.hasAutoRehideTimer)
        #expect(driver.applyCalls.isEmpty)
        #expect(driver.scheduleTimerCount == 0)
    }

    @Test func enableCollapseExpandSpacerLengthsAndDividerStyles() {
        let driver = RecordingMenuBarOrganizerDriver()
        let store = MemoryMenuBarOrganizerStore()
        let controller = MenuBarOrganizerController(driver: driver, store: store)

        // Enable organizer: creates 2 status items (divider + spacer), expanded length = 0.
        #expect(controller.setEnabled(true))
        #expect(controller.activeStatusItemCount == 2)
        #expect(controller.model.state == .expanded)
        #expect(
            driver.applyCalls.last
                == .init(enabled: true, collapsed: false, spacerLength: 0, dividerGlyph: ">")
        )

        // Collapse in standard mode: spacerLength = 10_000, chevron glyph "<".
        #expect(controller.toggleCollapsed())
        #expect(controller.model.state == .collapsed)
        #expect(
            driver.applyCalls.last
                == .init(
                    enabled: true,
                    collapsed: true,
                    spacerLength: MenuBarOrganizerMetrics.collapsedStandardLength,
                    dividerGlyph: "<"
                )
        )

        // Switch width mode to notchSafe -> spacerLength = 3_200; switch divider style to pipe -> "|".
        controller.selectCollapseWidthMode(.notchSafe)
        controller.selectDividerStyle(.pipe)
        #expect(
            driver.applyCalls.last
                == .init(
                    enabled: true,
                    collapsed: true,
                    spacerLength: MenuBarOrganizerMetrics.collapsedNotchSafeLength,
                    dividerGlyph: "|"
                )
        )

        // Clicking divider expands icons (spacerLength = 0).
        driver.simulateDividerClick()
        #expect(!controller.model.isCollapsed)
        #expect(driver.applyCalls.last?.spacerLength == 0)

        // Disabling removes all status items immediately.
        #expect(!controller.setEnabled(false))
        #expect(controller.activeStatusItemCount == 0)
        #expect(driver.applyCalls.last?.enabled == false)
    }

    @Test func autoRehideTimerActiveOnlyWhileExpandedAndCancelsOnCollapseOrDisable() {
        let driver = RecordingMenuBarOrganizerDriver()
        let store = MemoryMenuBarOrganizerStore()
        let controller = MenuBarOrganizerController(driver: driver, store: store)

        // Configuring autoRehide while disabled starts 0 timers.
        controller.selectAutoRehide(.tenSeconds)
        #expect(!controller.hasAutoRehideTimer)
        #expect(driver.scheduleTimerCount == 0)

        // Enabling while expanded starts the 10s auto-rehide timer.
        _ = controller.setEnabled(true)
        #expect(controller.hasAutoRehideTimer)
        #expect(driver.scheduledRehideSeconds == 10)
        #expect(driver.scheduleTimerCount == 1)

        // Firing the timer collapses the menu bar and cancels/clears the timer.
        driver.triggerAutoRehide()
        #expect(controller.model.isCollapsed)
        #expect(!controller.hasAutoRehideTimer)
        #expect(driver.applyCalls.last?.spacerLength == MenuBarOrganizerMetrics.collapsedStandardLength)

        // Expanding restarts the timer; disabling cancels it cleanly.
        _ = controller.setCollapsed(false)
        #expect(controller.hasAutoRehideTimer)
        _ = controller.setEnabled(false)
        #expect(!controller.hasAutoRehideTimer)
        #expect(controller.activeStatusItemCount == 0)
    }

    @Test func atomicStoreRoundTripCorruptQuarantineAndNumericEnumOnlyLogging() throws {
        let scratch = Scratch("menubar-organizer-store")
        let fileURL = scratch.url.appending(path: MenuBarOrganizerMetrics.configFileName)
        let store = FileMenuBarOrganizerStore(fileURL: fileURL)

        // Missing file -> defaults (disabled).
        #expect(store.load() == MenuBarOrganizerConfig())

        let saved = MenuBarOrganizerConfig(
            isEnabled: true,
            isCollapsed: true,
            dividerStyle: .dot,
            autoRehide: .fiveSeconds,
            collapseWidthMode: .notchSafe
        )
        store.save(saved)
        #expect(store.load() == saved)

        // Corrupt JSON is quarantined to `.corrupt` and falls back safely.
        try "corrupted{{{".write(to: fileURL, atomically: true, encoding: .utf8)
        #expect(store.load() == MenuBarOrganizerConfig())
        #expect(FileManager.default.fileExists(atPath: store.corruptBackupURL.path(percentEncoded: false)))

        // Numeric/enum-only logging check.
        let driver = RecordingMenuBarOrganizerDriver()
        let log = RecordingLogSink()
        let controller = MenuBarOrganizerController(driver: driver, store: MemoryMenuBarOrganizerStore(), log: log)
        controller.show()
        _ = controller.setEnabled(true)
        controller.selectDividerStyle(.dot)
        controller.selectAutoRehide(.fiveSeconds)
        _ = controller.toggleCollapsed()
        controller.hide()

        #expect(
            log.lines.contains {
                $0.contains("menubar_organizer")
                    && $0.contains("enabled=1")
                    && $0.contains("collapsed=1")
                    && $0.contains("style=dot")
                    && $0.contains("auto_hide=5s")
                    && $0.contains("action=collapse")
            }
        )
        let combined = log.lines.joined(separator: "\n")
        #expect(!combined.contains("menubar-organizer.json"))
        #expect(!combined.contains(scratch.url.path(percentEncoded: false)))
    }

    @Test func liveOverlayZeroPanelWhenHiddenEscAndShutdownCleanup() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveMenuBarOrganizerDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            usesSystemStatusBar: false
        )
        let controller = MenuBarOrganizerController(driver: liveDriver, store: MemoryMenuBarOrganizerStore())
        defer { controller.shutdown() }

        // Hidden & disabled: 0 HUD panel, 0 status items, 0 timers.
        #expect(liveDriver.hudPanel == nil)
        #expect(liveDriver.activeStatusItemCount == 0)
        #expect(!liveDriver.hasAutoRehideTimer)

        controller.show()
        _ = controller.setEnabled(true)
        controller.selectAutoRehide(.thirtySeconds)
        let hud = try #require(liveDriver.hudPanel)
        #expect(liveDriver.isShown)
        #expect(liveDriver.activeStatusItemCount == 2)
        #expect(liveDriver.hasAutoRehideTimer)
        #expect(hud.renderedStatusText == "Expanded")
        #expect(hud.isFloatingPanel)
        #expect(hud.canBecomeKey)
        #expect(!hud.canBecomeMain)

        // Esc closes HUD panel cleanly.
        hud.cancelOperation(nil)
        #expect(liveDriver.hudPanel == nil)
        #expect(!liveDriver.isShown)

        // Shutdown removes status items and cancels timer unconditionally.
        controller.shutdown()
        #expect(liveDriver.activeStatusItemCount == 0)
        #expect(!liveDriver.hasAutoRehideTimer)
        #expect(liveDriver.hudPanel == nil)
    }

    @Test func appDelegateWiresMenuBarOrganizerCommandsMenuAndShutdown() throws {
        let scratch = Scratch("menubar-organizer-delegate")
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

        let organizer = try #require(delegate.menuBarOrganizer)
        #expect(!organizer.isShown)
        #expect(!organizer.model.isEnabled)
        #expect(organizer.activeStatusItemCount == 0)
        #expect(!delegate.model.isMenuBarOrganizerVisible)

        // `menubar_organizer` toggles HUD open/closed.
        delegate.runFlashCommand("menubar_organizer")
        #expect(organizer.isShown)
        #expect(delegate.model.isMenuBarOrganizerVisible)

        // `menubar_organizer_toggle` enables & collapses, then expands.
        delegate.runFlashCommand("menubar_organizer_toggle")
        #expect(organizer.model.isEnabled)
        #expect(organizer.model.isCollapsed)
        #expect(organizer.activeStatusItemCount == 2)
        #expect(delegate.model.isMenuBarOrganizerCollapsed)

        delegate.menuActions.toggleMenuBarOrganizerCollapsed()
        #expect(!organizer.model.isCollapsed)

        delegate.menuActions.toggleMenuBarOrganizerEnabled()
        #expect(!organizer.model.isEnabled)
        #expect(organizer.activeStatusItemCount == 0)

        delegate.shutdown()
        #expect(delegate.menuBarOrganizer == nil)
        #expect(!delegate.model.isMenuBarOrganizerVisible)
        #expect(!delegate.model.isMenuBarOrganizerEnabled)
    }
}
