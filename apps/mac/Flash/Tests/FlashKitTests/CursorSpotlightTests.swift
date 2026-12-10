import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Presentation Cursor Spotlight")
@MainActor
struct CursorSpotlightTests {
    @Test func radiusClampsStrictlyBetween24And120PointsWithNonFiniteGuard() {
        #expect(CursorSpotlightModel.clampRadius(-20) == 24)
        #expect(CursorSpotlightModel.clampRadius(0) == 24)
        #expect(CursorSpotlightModel.clampRadius(24) == 24)
        #expect(CursorSpotlightModel.clampRadius(44) == 44)
        #expect(CursorSpotlightModel.clampRadius(120) == 120)
        #expect(CursorSpotlightModel.clampRadius(300) == 120)
        #expect(CursorSpotlightModel.clampRadius(.nan) == CursorSpotlightMetrics.defaultRadius)
        #expect(CursorSpotlightModel.clampRadius(.infinity) == CursorSpotlightMetrics.defaultRadius)

        let model = CursorSpotlightModel(isEnabled: true, radius: 200, style: .champagneRing)
        #expect(model.radius == 120)
        #expect(model.adjustRadius(delta: 30) == 120)
        #expect(model.adjustRadius(delta: -200) == 24)
        #expect(model.adjustRadius(delta: 20) == 44)
    }

    @Test func styleCyclesAcrossAllThreePresetsAndUpdatesSummaryText() {
        let model = CursorSpotlightModel()
        #expect(!model.isEnabled)
        #expect(model.radius == 44)
        #expect(model.style == .champagneRing)
        #expect(model.summaryText == "Cursor Spotlight \u{00B7} Off")

        #expect(model.toggle())
        #expect(model.summaryText == "Cursor Spotlight \u{00B7} 44pt \u{00B7} Champagne")

        #expect(model.cycleStyle() == .amberHalo)
        #expect(model.summaryText == "Cursor Spotlight \u{00B7} 44pt \u{00B7} Amber")

        #expect(model.cycleStyle() == .crimsonPointer)
        #expect(model.summaryText == "Cursor Spotlight \u{00B7} 44pt \u{00B7} Crimson")

        #expect(model.cycleStyle() == .champagneRing)
        #expect(model.summaryText == "Cursor Spotlight \u{00B7} 44pt \u{00B7} Champagne")

        _ = model.adjustRadius(delta: 12)
        #expect(model.summaryText == "Cursor Spotlight \u{00B7} 56pt \u{00B7} Champagne")
    }

    @Test func centeredBoundsHandlePositiveOriginAndNegativeMultiMonitorCoordinates() {
        let expectedPadding = CursorSpotlightMetrics.ringStrokeWidth + CursorSpotlightMetrics.outerHaloPadding
        let expectedExtent = (44 + expectedPadding) * 2
        let expectedHalf = expectedExtent / 2

        let originBounds = CursorSpotlightModel.bounds(around: .zero, radius: 44)
        #expect(
            originBounds == NSRect(x: -expectedHalf, y: -expectedHalf, width: expectedExtent, height: expectedExtent))

        let positive = CursorSpotlightModel.bounds(around: NSPoint(x: 640, y: 360), radius: 44)
        #expect(positive.midX == 640)
        #expect(positive.midY == 360)
        #expect(positive.width == expectedExtent)
        #expect(positive.height == expectedExtent)

        // Secondary display placed left and below primary monitor uses negative coordinates.
        let negative = CursorSpotlightModel.bounds(around: NSPoint(x: -1280, y: -420), radius: 60)
        #expect(negative.midX == -1280)
        #expect(negative.midY == -420)
        let largerExtent = (60 + expectedPadding) * 2
        #expect(negative.width == largerExtent)
        #expect(negative.height == largerExtent)

        // Clamps out-of-range radius and guards non-finite coordinates safely.
        let safeBounds = CursorSpotlightModel.bounds(
            around: NSPoint(x: CGFloat.nan, y: CGFloat.infinity),
            radius: 999
        )
        let maxExtent = (CursorSpotlightMetrics.maxRadius + expectedPadding) * 2
        #expect(safeBounds.width == maxExtent)
        #expect(safeBounds.midX == 0)
        #expect(safeBounds.midY == 0)
    }

    @Test func controllerToggleStyleCycleResizeAndZeroDriverActivityWhenOff() {
        let driver = RecordingCursorSpotlightDriver()
        var currentCursor = NSPoint(x: 500, y: 400)
        var statuses: [String] = []

        let controller = CursorSpotlightController(
            driver: driver,
            mouseLocationProvider: { currentCursor }
        )
        controller.onStatus = { statuses.append($0) }

        #expect(!controller.isEnabled)
        #expect(!driver.isShown)
        #expect(!driver.isTracking)

        // Toggle on shows spotlight around current cursor.
        #expect(controller.toggle())
        #expect(controller.isEnabled)
        #expect(driver.isShown)
        #expect(driver.isTracking)
        #expect(driver.lastPoint == currentCursor)
        #expect(driver.lastStyle == .champagneRing)
        #expect(driver.lastRadius == 44)
        #expect(statuses.last == "Cursor Spotlight \u{00B7} 44pt \u{00B7} Champagne")

        // Cycle style and resize while active.
        currentCursor = NSPoint(x: -800, y: 300)
        #expect(controller.cycleStyle() == .amberHalo)
        #expect(driver.lastStyle == .amberHalo)
        #expect(driver.lastPoint == currentCursor)

        #expect(controller.adjustRadius(delta: 24) == 68)
        #expect(driver.lastRadius == 68)

        // Toggle off hides overlay and stops tracking immediately.
        #expect(!controller.toggle())
        #expect(!controller.isEnabled)
        #expect(!driver.isShown)
        #expect(!driver.isTracking)
        #expect(driver.hideCount == 1)
        #expect(statuses.last == "Cursor Spotlight \u{00B7} Off")
    }

    @Test func liveOverlayDriverCreatesClickThroughNonActivatingPanelAndCleansUpZeroTimers() throws {
        var cursor = NSPoint(x: 320, y: 240)
        let driver = LiveCursorSpotlightDriver(
            mouseLocationProvider: { cursor },
            ordersOnScreen: false,
            startsTimer: true
        )
        defer { driver.hide() }

        #expect(driver.panel == nil)
        #expect(!driver.isShown)
        #expect(!driver.isTracking)

        driver.showOrUpdate(radius: 44, style: .crimsonPointer, around: cursor)
        let panel = try #require(driver.panel)
        #expect(driver.isShown)
        #expect(driver.isTracking)
        #expect(panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(!panel.hasShadow)
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .screenSaver)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.stationary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))
        #expect(panel.surfaceFrame.midX == 320)
        #expect(panel.surfaceFrame.midY == 240)

        // Cursor movement tick glides panel smoothly into negative secondary-monitor coordinates.
        cursor = NSPoint(x: -640, y: 120)
        driver.trackCursorTick()
        #expect(panel.surfaceFrame.midX == -640)
        #expect(panel.surfaceFrame.midY == 120)

        // Hide immediately invalidates timer and releases panel.
        driver.hide()
        #expect(driver.panel == nil)
        #expect(!driver.isShown)
        #expect(!driver.isTracking)
    }

    @Test func appDelegateWiresCursorSpotlightCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("cursor-spotlight-delegate")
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

        let spotlight = try #require(delegate.cursorSpotlight)
        #expect(!spotlight.isEnabled)
        #expect(!delegate.model.isCursorSpotlightEnabled)
        #expect(delegate.model.cursorSpotlightSummary == "Cursor Spotlight \u{00B7} Off")

        // Flash command toggles spotlight on.
        delegate.runFlashCommand("cursor_spotlight")
        #expect(spotlight.isEnabled)
        #expect(delegate.model.isCursorSpotlightEnabled)
        #expect(delegate.model.cursorSpotlightSummary == "Cursor Spotlight \u{00B7} 44pt \u{00B7} Champagne")

        // Style command cycles to Amber Halo.
        delegate.runFlashCommand("cursor_spotlight_style")
        #expect(spotlight.style == .amberHalo)
        #expect(delegate.model.cursorSpotlightSummary == "Cursor Spotlight \u{00B7} 44pt \u{00B7} Amber")

        // Menu actions resize and pick Crimson Pointer.
        delegate.menuActions.adjustCursorSpotlightRadius(true)
        #expect(spotlight.radius == 56)
        delegate.menuActions.setCursorSpotlightStyle(.crimsonPointer)
        #expect(spotlight.style == .crimsonPointer)
        #expect(delegate.model.cursorSpotlightSummary == "Cursor Spotlight \u{00B7} 56pt \u{00B7} Crimson")

        // Shutdown unconditionally stops tracking and clears references.
        delegate.shutdown()
        #expect(delegate.cursorSpotlight == nil)
        #expect(!delegate.model.isCursorSpotlightEnabled)
        #expect(delegate.model.cursorSpotlightSummary == "Cursor Spotlight \u{00B7} Off")
        #expect(!spotlight.isEnabled)
    }
}
