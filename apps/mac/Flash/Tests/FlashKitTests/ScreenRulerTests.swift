import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@Suite("Screen Ruler")
@MainActor
struct ScreenRulerTests {
    private static let testScreen = NSRect(x: 0, y: 0, width: 1440, height: 900)

    private func makeKeyEvent(keyCode: Int, modifiers: NSEvent.ModifierFlags, characters: String = "") -> NSEvent {
        NSEvent.keyEvent(
            with: .keyDown,
            location: .zero,
            modifierFlags: modifiers,
            timestamp: 1,
            windowNumber: 0,
            context: nil,
            characters: characters,
            charactersIgnoringModifiers: characters,
            isARepeat: false,
            keyCode: UInt16(keyCode)
        )!
    }

    @Test func coordinatesDistanceAndScalePixelsCalculateAccurately() {
        let m1x = ScreenRulerMeasurement(
            start: CGPoint(x: 100, y: 50),
            end: CGPoint(x: 420, y: 230),
            scaleFactor: 1
        )
        #expect(m1x.roundedWidthPt == 320)
        #expect(m1x.roundedHeightPt == 180)
        #expect(m1x.roundedDiagonalPt == 367)
        #expect(m1x.widthPx == 320)
        #expect(m1x.heightPx == 180)
        #expect(m1x.rect == CGRect(x: 100, y: 50, width: 320, height: 180))
        #expect(m1x.ptSummary == "320 \u{00D7} 180 pt")
        #expect(m1x.pxSummary == "320 \u{00D7} 180 px @1x")

        let m2x = ScreenRulerMeasurement(
            start: CGPoint(x: 420, y: 230),
            end: CGPoint(x: 100, y: 50),
            scaleFactor: 2
        )
        #expect(m2x.roundedWidthPt == 320)
        #expect(m2x.roundedHeightPt == 180)
        #expect(m2x.widthPx == 640)
        #expect(m2x.heightPx == 360)
        #expect(m2x.pxSummary == "640 \u{00D7} 360 px @2x")
        #expect(m2x.compactDimensionsText == "320\u{00D7}180")
        #expect(m2x.cssSummary == "width: 320px; height: 180px;")
        #expect(m2x.swiftCGSizeSummary == "CGSize(width: 320, height: 180)")
        #expect(m2x.formatted(.compactDimensions) == "320\u{00D7}180")
        #expect(m2x.formatted(.dimensionsPt) == "320 \u{00D7} 180 pt")
        #expect(m2x.formatted(.dimensionsPx) == "640 \u{00D7} 360 px @2x")
        #expect(m2x.formatted(.css) == "width: 320px; height: 180px;")
        #expect(m2x.formatted(.swiftCGSize) == "CGSize(width: 320, height: 180)")

        // Zero or negative scale falls back safely to 1x.
        let fallback = ScreenRulerMeasurement(
            start: .zero,
            end: CGPoint(x: 40, y: 20),
            scaleFactor: 0
        )
        #expect(fallback.scaleFactor == 1)
        #expect(fallback.pxSummary == "40 \u{00D7} 20 px @1x")
    }

    @Test func gcdAspectRatiosAndAnglesNormalizeAcrossQuadrants() {
        #expect(ScreenRulerMeasurement.gcd(1920, 1080) == 120)
        #expect(ScreenRulerMeasurement.gcd(320, 180) == 20)

        let wide = ScreenRulerMeasurement(start: .zero, end: CGPoint(x: 320, y: 180))
        #expect(wide.aspectRatioText == "16:9")

        let classic = ScreenRulerMeasurement(start: .zero, end: CGPoint(x: 1024, y: 768))
        #expect(classic.aspectRatioText == "4:3")

        let square = ScreenRulerMeasurement(start: .zero, end: CGPoint(x: 200, y: 200))
        #expect(square.aspectRatioText == "1:1")
        #expect(square.angleDegrees == 45)
        #expect(square.angleText == "45\u{00B0}")

        let right = ScreenRulerMeasurement(start: .zero, end: CGPoint(x: 100, y: 0))
        #expect(right.angleDegrees == 0)
        #expect(right.aspectRatio == nil)

        let down = ScreenRulerMeasurement(start: .zero, end: CGPoint(x: 0, y: 100))
        #expect(down.angleDegrees == 90)
        #expect(down.aspectRatio == nil)

        let left = ScreenRulerMeasurement(start: .zero, end: CGPoint(x: -100, y: 0))
        #expect(left.angleDegrees == 180)

        let up = ScreenRulerMeasurement(start: .zero, end: CGPoint(x: 0, y: -100))
        #expect(up.angleDegrees == 270)

        let upRight = ScreenRulerMeasurement(start: .zero, end: CGPoint(x: 100, y: -100))
        #expect(upRight.angleDegrees == 315)

        let zero = ScreenRulerMeasurement(start: CGPoint(x: 5, y: 5), end: CGPoint(x: 5, y: 5))
        #expect(zero.angleDegrees == 0)
    }

    @Test func shiftLocksHorizontalOrVerticalAxisAndUpdatesLive() {
        let start = CGPoint(x: 50, y: 80)

        let horizontal = ScreenRulerMeasurement.applyAxisLock(
            from: start, to: CGPoint(x: 250, y: 120), shiftHeld: true)
        #expect(horizontal.lock == .horizontal)
        #expect(horizontal.point == CGPoint(x: 250, y: 80))

        let vertical = ScreenRulerMeasurement.applyAxisLock(
            from: start, to: CGPoint(x: 80, y: 310), shiftHeld: true)
        #expect(vertical.lock == .vertical)
        #expect(vertical.point == CGPoint(x: 50, y: 310))

        let unlocked = ScreenRulerMeasurement.applyAxisLock(
            from: start, to: CGPoint(x: 250, y: 120), shiftHeld: false)
        #expect(unlocked.lock == .none)
        #expect(unlocked.point == CGPoint(x: 250, y: 120))

        // Mid-drag Shift toggle updates activeMeasurement immediately.
        var model = ScreenRulerModel(scaleFactor: 2)
        model.beginDrag(at: start, shiftHeld: false)
        model.updateDrag(to: CGPoint(x: 250, y: 120), shiftHeld: false)
        #expect(model.activeMeasurement?.roundedHeightPt == 40)
        #expect(model.activeMeasurement?.axisLock == ScreenRulerAxisLock.none)

        model.setShiftHeld(true)
        #expect(model.activeMeasurement?.roundedWidthPt == 200)
        #expect(model.activeMeasurement?.roundedHeightPt == 0)
        #expect(model.activeMeasurement?.axisLock == .horizontal)
        #expect(model.activeMeasurement?.detailSummary.contains("H-lock") == true)
    }

    @Test func savedHistoryCapsAtMaxSavedAndFiltersTinyClicks() {
        var model = ScreenRulerModel(scaleFactor: 2)

        // Sub-pixel click does not save a measurement.
        model.beginDrag(at: CGPoint(x: 10, y: 10), shiftHeld: false)
        let tiny = model.endDrag(at: CGPoint(x: 10.2, y: 10.2), shiftHeld: false)
        #expect(tiny == nil)
        #expect(model.savedMeasurements.isEmpty)

        // Committing 10 valid drags keeps the newest 8.
        for index in 1...10 {
            model.beginDrag(at: .zero, shiftHeld: false)
            let width = CGFloat(index * 10)
            let committed = model.endDrag(at: CGPoint(x: width, y: 20), shiftHeld: false)
            #expect(committed?.roundedWidthPt == index * 10)
        }
        #expect(model.savedMeasurements.count == ScreenRulerMetrics.maxSavedMeasurements)
        #expect(model.savedMeasurements.first?.roundedWidthPt == 100)
        #expect(model.savedMeasurements.last?.roundedWidthPt == 30)

        model.clearSaved()
        #expect(model.savedMeasurements.isEmpty)
    }

    @Test func controllerLifecycleShortcutsAndHeadlessPanelBehavior() throws {
        var shownCount = 0
        var dismissedCount = 0
        var copiedTexts: [String] = []
        let controller = ScreenRulerController(
            presentPanel: { _ in shownCount += 1 },
            dismissPanel: { _ in dismissedCount += 1 },
            copyTextHandler: { copiedTexts.append($0) },
            screenProvider: { (Self.testScreen, 2) }
        )

        // Zero panel allocation until shown.
        #expect(controller.panel == nil)
        #expect(!controller.isActive)

        controller.show()
        let panel = try #require(controller.panel)
        #expect(controller.isActive)
        #expect(shownCount == 1)
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(!panel.isOpaque)
        #expect(panel.backgroundColor == .clear)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))

        // Drag a 320 x 180 region on @2x display and verify HUD labels.
        controller.beginDrag(at: CGPoint(x: 100, y: 100), shiftHeld: false)
        controller.updateDrag(to: CGPoint(x: 420, y: 280), shiftHeld: false)
        #expect(panel.canvasView.primaryLabel.stringValue == "320 \u{00D7} 180 pt")
        #expect(panel.canvasView.secondaryLabel.stringValue == "640 \u{00D7} 360 px @2x")
        #expect(panel.canvasView.detailLabel.stringValue.contains("16:9"))

        let finished = controller.endDrag(at: CGPoint(x: 420, y: 280), shiftHeld: false)
        #expect(finished?.roundedWidthPt == 320)
        #expect(controller.savedMeasurements.count == 1)

        // C copies compact WxH.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_C, modifiers: [], characters: "c")))
        #expect(copiedTexts.last == "320\u{00D7}180")
        #expect(controller.feedbackText == "Copied 320\u{00D7}180")

        // Cmd+C copies CSS dimensions.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_C, modifiers: .command, characters: "c")))
        #expect(copiedTexts.last == "width: 320px; height: 180px;")

        // Shift+C copies pixel dimensions.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_C, modifiers: .shift, characters: "C")))
        #expect(copiedTexts.last == "640 \u{00D7} 360 px @2x")

        // Option+C copies Swift CGSize.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_C, modifiers: .option, characters: "c")))
        #expect(copiedTexts.last == "CGSize(width: 320, height: 180)")

        // Delete clears saved measurements.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_Delete, modifiers: [])))
        #expect(controller.savedMeasurements.isEmpty)

        // Esc dismisses cleanly.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_Escape, modifiers: [])))
        #expect(!controller.isActive)
        #expect(dismissedCount == 1)

        // Toggle reopens and shutdown releases panel and state.
        controller.toggle()
        #expect(controller.isActive)
        #expect(shownCount == 2)
        controller.shutdown()
        #expect(!controller.isActive)
        #expect(controller.panel == nil)
        #expect(dismissedCount == 2)
    }

    @Test func appDelegateWiresScreenRulerMenuAndLauncherCommand() throws {
        let scratch = Scratch("screen-ruler-delegate")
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

        let ruler = try #require(delegate.screenRuler)
        #expect(ruler.panel == nil)
        #expect(!ruler.isActive)

        // Trigger via menuActions.
        delegate.menuActions.openScreenRuler()
        #expect(ruler.isActive)
        ruler.dismiss()
        #expect(!ruler.isActive)

        // Trigger via flash command "screen_ruler".
        delegate.runFlashCommand("screen_ruler")
        #expect(ruler.isActive)

        // Trigger via launcher callback.
        ruler.dismiss()
        delegate.controller?.onOpenScreenRuler?()
        #expect(ruler.isActive)

        delegate.shutdown()
        #expect(delegate.screenRuler == nil)
    }
}
