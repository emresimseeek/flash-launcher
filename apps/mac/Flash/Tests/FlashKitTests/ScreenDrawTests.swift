import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Live Screen Annotation & Quick Drawing Overlay")
@MainActor
struct ScreenDrawTests {
    @Test func cyclesToolsInksClampsThicknessAndFormatsSummary() {
        #expect(ScreenDrawModel.clampThickness(0) == 2)
        #expect(ScreenDrawModel.clampThickness(4) == 4)
        #expect(ScreenDrawModel.clampThickness(50) == 12)
        #expect(ScreenDrawModel.clampThickness(CGFloat.nan) == 4)
        #expect(ScreenDrawModel.clampThickness(CGFloat.infinity) == 4)

        let model = ScreenDrawModel()
        #expect(!model.isActive)
        #expect(model.summaryText == "Screen Draw \u{00B7} Off")
        #expect(model.tool == .freehand)
        #expect(model.ink == .champagne)
        #expect(model.thicknessPt == 4)

        #expect(model.cycleTool() == .arrow)
        #expect(model.cycleTool() == .rectangle)
        #expect(model.cycleTool() == .highlight)
        #expect(model.cycleTool() == .freehand)

        #expect(model.cycleInk() == .amber)
        #expect(model.cycleInk() == .crimson)
        #expect(model.cycleInk() == .emerald)
        #expect(model.cycleInk() == .champagne)

        #expect(model.adjustThickness(delta: 20) == 12)
        #expect(model.adjustThickness(delta: -20) == 2)
        #expect(model.setThickness(4) == 4)

        model.setActive(true)
        model.selectTool(.arrow)
        model.selectInk(.amber)
        for offset in 0..<3 {
            let x = CGFloat(offset * 50)
            model.beginStroke(at: CGPoint(x: x, y: 10))
            model.endStroke(at: CGPoint(x: x + 40, y: 60))
        }
        #expect(model.summaryText == "Screen Draw \u{00B7} Arrow \u{00B7} Amber \u{00B7} 4pt \u{00B7} 3 strokes")
    }

    @Test func computesSymmetricalArrowHeadWingGeometry() throws {
        // Horizontal arrow pointing right from (0, 0) to (100, 0).
        let rightHead = try #require(
            ScreenDrawModel.computeArrowHead(
                from: CGPoint(x: 0, y: 0),
                to: CGPoint(x: 100, y: 0),
                thicknessPt: 4
            )
        )
        #expect(rightHead.tip == CGPoint(x: 100, y: 0))
        #expect(rightHead.leftWing.x < 100)
        #expect(rightHead.rightWing.x < 100)
        // Symmetrical across horizontal axis.
        #expect(abs(rightHead.leftWing.x - rightHead.rightWing.x) < 0.001)
        #expect(abs(rightHead.leftWing.y + rightHead.rightWing.y) < 0.001)
        #expect(abs(rightHead.leftWing.y) > 1.0)

        // Vertical arrow pointing up from (50, 20) to (50, 140).
        let upHead = try #require(
            ScreenDrawModel.computeArrowHead(
                from: CGPoint(x: 50, y: 20),
                to: CGPoint(x: 50, y: 140),
                thicknessPt: 6
            )
        )
        #expect(upHead.leftWing.y < 140)
        #expect(upHead.rightWing.y < 140)
        #expect(abs(upHead.leftWing.y - upHead.rightWing.y) < 0.001)
        #expect(abs((upHead.leftWing.x - 50) + (upHead.rightWing.x - 50)) < 0.001)

        // Zero-length and non-finite vectors return nil safely.
        #expect(
            ScreenDrawModel.computeArrowHead(
                from: CGPoint(x: 10, y: 10),
                to: CGPoint(x: 10, y: 10),
                thicknessPt: 4
            ) == nil
        )
        #expect(
            ScreenDrawModel.computeArrowHead(
                from: CGPoint(x: CGFloat.nan, y: 0),
                to: CGPoint(x: 10, y: 10),
                thicknessPt: 4
            ) == nil
        )
    }

    @Test func handlesAllFourToolsNegativeCoordinatesUndoClearAndMemoryCaps() throws {
        let model = ScreenDrawModel()
        model.setActive(true)

        // Negative secondary screen coordinates + reversed drag box.
        model.selectTool(.rectangle)
        model.beginStroke(at: CGPoint(x: -1200, y: 300))
        model.continueStroke(to: CGPoint(x: -1500, y: 100))
        model.endStroke()
        let box = try #require(model.strokes.last)
        #expect(box.points.count == 2)
        #expect(box.shapeRect == CGRect(x: -1500, y: 100, width: 300, height: 200))

        // Highlight & freehand enforce 2,000-point cap per stroke.
        model.selectTool(.highlight)
        model.beginStroke(at: CGPoint(x: -100, y: -50))
        for i in 1...2_100 {
            model.continueStroke(to: CGPoint(x: CGFloat(-100 + i), y: -50))
        }
        model.endStroke()
        let hl = try #require(model.strokes.last)
        #expect(hl.points.count == ScreenDrawMetrics.maxPointsPerStroke)

        // Undo cancels in-progress stroke before popping committed strokes.
        model.selectTool(.freehand)
        model.beginStroke(at: CGPoint(x: 10, y: 10))
        #expect(model.activeStroke != nil)
        #expect(model.undo())
        #expect(model.activeStroke == nil)
        #expect(model.strokes.count == 2)
        #expect(model.undo())
        #expect(model.strokes.count == 1)
        model.clear()
        #expect(model.strokes.isEmpty)
        #expect(!model.undo())

        // 200-stroke cap drops oldest strokes cleanly.
        model.selectTool(.arrow)
        for i in 0..<205 {
            model.beginStroke(at: CGPoint(x: CGFloat(i), y: 0))
            model.endStroke(at: CGPoint(x: CGFloat(i + 20), y: 20))
        }
        #expect(model.strokes.count == ScreenDrawMetrics.maxStrokes)
        #expect(model.strokes.first?.startPoint?.x == 5)
        #expect(model.strokes.last?.startPoint?.x == 204)
    }

    @Test func controllerAndMultiScreenOverlayHandleNegativeScreensShortcutsAndTeardown() throws {
        let center = NotificationCenter()
        var screens: [NSRect] = [
            NSRect(x: 0, y: 0, width: 1512, height: 982),
            NSRect(x: -1920, y: -100, width: 1920, height: 1080),
        ]
        let driver = MultiScreenDrawDriver(
            screenFramesProvider: { screens },
            notificationCenter: center,
            ordersOnScreen: false,
            installsKeyMonitor: false
        )
        let log = RecordingLogSink()
        let controller = ScreenDrawController(driver: driver, log: log)
        defer { controller.shutdown() }

        // Inactive: zero panels, zero observers, zero key monitors.
        #expect(!controller.isActive)
        #expect(driver.overlayCount == 0)
        #expect(!driver.hasScreenObserver)
        #expect(!driver.hasKeyMonitor)

        // Activate across 2 screens including negative coordinates.
        #expect(controller.toggle())
        #expect(controller.isActive)
        #expect(driver.overlayCount == 2)
        #expect(driver.hasScreenObserver)

        let primary = try #require(driver.windows.first)
        let secondary = driver.windows[1]
        #expect(primary.isPrimaryScreen)
        #expect(primary.canBecomeKey)
        #expect(!primary.canBecomeMain)
        #expect(primary.level == .screenSaver)
        #expect(primary.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(primary.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(primary.collectionBehavior.contains(.ignoresCycle))

        #expect(!secondary.isPrimaryScreen)
        #expect(secondary.surfaceFrame == NSRect(x: -1920, y: -100, width: 1920, height: 1080))
        #expect(secondary.constrainFrameRect(secondary.surfaceFrame, to: nil) == secondary.surfaceFrame)

        // Draw through driver callbacks and verify stroke count.
        driver.onSelectTool?(.arrow)
        driver.onSelectInk?(.emerald)
        driver.onBeginStroke?(CGPoint(x: -1600, y: 100))
        driver.onContinueStroke?(CGPoint(x: -1400, y: 200))
        driver.onEndStroke?(CGPoint(x: -1400, y: 200))
        #expect(controller.model.strokes.count == 1)
        #expect(controller.model.tool == .arrow)
        #expect(controller.model.ink == .emerald)

        // Screen change notification reconciles panels cleanly (2 -> 1).
        screens = [NSRect(x: 0, y: 0, width: 1512, height: 982)]
        center.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)
        #expect(driver.overlayCount == 1)

        // Esc / cancelOperation immediately wipes strokes and tears down everything.
        primary.cancelOperation(nil)
        #expect(!controller.isActive)
        #expect(controller.model.strokes.isEmpty)
        #expect(driver.overlayCount == 0)
        #expect(!driver.hasScreenObserver)
        #expect(!driver.hasKeyMonitor)
        #expect(log.lines.contains { $0.contains("screen_draw active=1") && $0.contains("strokeCount=1") })
    }

    @Test func dragEventsRedrawStrokesWithoutRequeryingScreensOrReorderingPanels() throws {
        let center = NotificationCenter()
        let screens: [NSRect] = [
            NSRect(x: 0, y: 0, width: 1512, height: 982),
            NSRect(x: -1920, y: -100, width: 1920, height: 1080),
        ]
        var screenQueries = 0
        let driver = MultiScreenDrawDriver(
            screenFramesProvider: {
                screenQueries += 1
                return screens
            },
            notificationCenter: center,
            ordersOnScreen: false,
            installsKeyMonitor: false
        )
        let controller = ScreenDrawController(driver: driver)
        defer { controller.shutdown() }

        controller.start()
        #expect(screenQueries == 1)
        let primary = try #require(driver.windows.first)
        let secondary = driver.windows[1]
        #expect(primary.orderFrontCount == 1)
        #expect(secondary.orderFrontCount == 1)

        // A whole freehand stroke plus a tool change redraws content only.
        driver.onBeginStroke?(CGPoint(x: 100, y: 100))
        for step in 1...30 {
            driver.onContinueStroke?(CGPoint(x: 100 + CGFloat(step) * 4, y: 100 + CGFloat(step) * 2))
        }
        driver.onEndStroke?(CGPoint(x: 220, y: 160))
        driver.onSelectTool?(.rectangle)
        #expect(controller.model.strokes.count == 1)
        #expect(screenQueries == 1)
        #expect(primary.orderFrontCount == 1)
        #expect(secondary.orderFrontCount == 1)

        // A display change re-queries the screens once and keeps the panels that are still attached in front.
        center.post(name: NSApplication.didChangeScreenParametersNotification, object: nil)
        #expect(screenQueries == 2)
        #expect(primary.orderFrontCount == 1)
        #expect(secondary.orderFrontCount == 1)
    }

    @Test func appDelegateWiresScreenDrawCommandMenuAndShutdownCleanup() throws {
        let scratch = Scratch("screen-draw-delegate")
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

        let draw = try #require(delegate.screenDraw)
        #expect(!draw.isActive)
        #expect(!delegate.model.isScreenDrawActive)

        // Toggle active via Flash command.
        delegate.runFlashCommand("screen_draw")
        #expect(draw.isActive)
        #expect(delegate.model.isScreenDrawActive)

        // Toggle off via menu action, re-open, then verify clean shutdown.
        delegate.menuActions.toggleScreenDraw()
        #expect(!draw.isActive)
        #expect(!delegate.model.isScreenDrawActive)

        delegate.menuActions.toggleScreenDraw()
        #expect(draw.isActive)

        delegate.shutdown()
        #expect(delegate.screenDraw == nil)
        #expect(!delegate.model.isScreenDrawActive)
        #expect(!draw.isActive)
    }
}
