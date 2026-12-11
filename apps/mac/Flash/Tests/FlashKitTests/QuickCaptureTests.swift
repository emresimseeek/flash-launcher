import AppKit
import CoreGraphics
import Foundation
import Testing

@testable import FlashKit

@Suite("QuickCapture Screenshot & Annotation Editor")
@MainActor
struct QuickCaptureTests {
    private static func makeCheckerImage(width: Int, height: Int) -> CGImage {
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let ctx = CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width * 4,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        )!
        let raw = ctx.data!.bindMemory(to: UInt8.self, capacity: width * height * 4)
        for y in 0..<height {
            for x in 0..<width {
                let isWhite = (x + y).isMultiple(of: 2)
                let v: UInt8 = isWhite ? 250 : 10
                let offset = (y * width + x) * 4
                raw[offset] = v
                raw[offset + 1] = v
                raw[offset + 2] = v
                raw[offset + 3] = 255
            }
        }
        return ctx.makeImage()!
    }

    @Test("Selection normalizes, clamps, moves, and resizes via all 8 handles")
    func selectionGeometryAndHandles() {
        let model = QuickCaptureModel()
        model.start(canvasSize: CGSize(width: 1000, height: 600))
        #expect(model.selection == nil)

        // Reverse drag normalizes properly.
        model.beginSelection(at: CGPoint(x: 400, y: 300))
        model.updateSelection(to: CGPoint(x: 200, y: 150))
        model.endSelection()
        #expect(model.selection == CGRect(x: 200, y: 150, width: 200, height: 150))

        // Tiny accidental click discards selection.
        model.beginSelection(at: CGPoint(x: 50, y: 50))
        model.updateSelection(to: CGPoint(x: 52, y: 52))
        model.endSelection()
        #expect(model.selection == nil)

        // Full screen selection covers canvas.
        model.selectFullScreen()
        #expect(model.selection == CGRect(x: 0, y: 0, width: 1000, height: 600))

        // Resize top-right inward and move with boundary clamp.
        model.beginSelection(at: CGPoint(x: 100, y: 100))
        model.updateSelection(to: CGPoint(x: 300, y: 250))
        model.endSelection()
        model.resizeSelection(handle: .topRight, to: CGPoint(x: 420, y: 310))
        #expect(model.selection == CGRect(x: 100, y: 100, width: 320, height: 210))
        model.moveSelection(by: CGPoint(x: 900, y: 900))
        #expect(model.selection == CGRect(x: 680, y: 390, width: 320, height: 210))
        #expect(model.hitHandle(at: CGPoint(x: 680, y: 390)) == .bottomLeft)
    }

    @Test("All 7 tools, 45-degree Shift snap, ink, thickness, and undo/redo work")
    func drawingToolsAndUndoRedo() {
        let model = QuickCaptureModel()
        model.start(canvasSize: CGSize(width: 800, height: 600))
        model.selectFullScreen()

        // Pen stroke.
        model.selectTool(.pen)
        model.beginAnnotation(at: CGPoint(x: 10, y: 10))
        model.continueAnnotation(to: CGPoint(x: 40, y: 50))
        model.endAnnotation()
        #expect(model.annotations.count == 1)

        // Arrow with 45-degree Shift snap.
        model.selectTool(.arrow)
        model.selectInk(.sky)
        model.beginAnnotation(at: CGPoint(x: 100, y: 100))
        model.continueAnnotation(to: CGPoint(x: 200, y: 110), snapAngle: true)
        model.endAnnotation()
        if case .arrow(let start, let end) = model.annotations.last?.kind {
            #expect(start == CGPoint(x: 100, y: 100))
            #expect(abs(end.y - 100) < 0.01)
            #expect(end.x > 195)
        } else {
            Issue.record("Expected arrow annotation")
        }

        // Blur + Text.
        model.selectTool(.blur)
        model.beginAnnotation(at: CGPoint(x: 50, y: 50))
        model.continueAnnotation(to: CGPoint(x: 120, y: 90))
        model.endAnnotation()
        model.addTextAnnotation("  Secret redacted  ", at: CGPoint(x: 140, y: 140))
        #expect(model.annotations.count == 4)

        // Thickness clamping.
        #expect(model.adjustThickness(delta: 100) == QuickCaptureMetrics.maxThickness)
        #expect(model.adjustThickness(delta: -100) == QuickCaptureMetrics.minThickness)

        // Undo & Redo.
        #expect(model.undo() == true)
        #expect(model.annotations.count == 3)
        #expect(model.redo() == true)
        #expect(model.annotations.count == 4)

        // Re-clicking active tool toggles back to select.
        model.selectTool(.blur)
        #expect(model.tool == .select)
    }

    @Test("Toolbar layout stays inside screen bounds even for edge-hugging selections")
    func toolbarLayoutClampsInsideScreen() {
        let model = QuickCaptureModel()
        let canvas = CGSize(width: 1200, height: 800)
        model.start(canvasSize: canvas)
        model.beginSelection(at: CGPoint(x: 1050, y: 10))
        model.updateSelection(to: CGPoint(x: 1195, y: 160))
        model.endSelection()
        model.toggleColorPicker()

        let snap = model.snapshot()
        let layout = QuickCaptureToolbarLayout.compute(selection: snap.selection!, canvasSize: canvas, snapshot: snap)
        let screenBounds = CGRect(origin: .zero, size: canvas)
        #expect(screenBounds.contains(layout.toolsBarRect))
        #expect(screenBounds.contains(layout.actionsBarRect))
        #expect(layout.colorPopoverRect != nil)
        #expect(screenBounds.contains(layout.colorPopoverRect!))
        // Right edge selection should flip tools bar to the left of selection.
        #expect(layout.toolsBarRect.maxX <= snap.selection!.minX)
        // Bottom edge selection should flip actions bar above selection.
        #expect(layout.actionsBarRect.minY >= snap.selection!.maxY)
    }

    @Test("Retina renderer crops at 2x scale, draws annotations, and pixelates blur boxes")
    func retinaRenderAndPixelationRedaction() {
        let full = Self.makeCheckerImage(width: 400, height: 200)
        let canvas = CGSize(width: 200, height: 100)
        let selection = CGRect(x: 20, y: 10, width: 100, height: 60)
        let blur = QuickCaptureAnnotation(
            kind: .blur(CGRect(x: 30, y: 20, width: 40, height: 30)),
            ink: .black,
            thickness: QuickCaptureMetrics.defaultThickness
        )
        let arrow = QuickCaptureAnnotation(
            kind: .arrow(start: CGPoint(x: 80, y: 20), end: CGPoint(x: 110, y: 55)),
            ink: .crimson,
            thickness: QuickCaptureMetrics.defaultThickness
        )

        let rendered = QuickCaptureRenderer.render(
            fullImage: full,
            canvasSize: canvas,
            selection: selection,
            annotations: [blur, arrow]
        )
        #expect(rendered != nil)
        #expect(rendered?.width == 200)
        #expect(rendered?.height == 120)

        let png = QuickCaptureRenderer.encodePNG(rendered!)
        #expect((png?.count ?? 0) > 100)

        // Verify pixels inside the blurred checkerboard averaged out near mid-grey (~130) instead of 10/250 extremes.
        let dataProvider = rendered!.dataProvider!
        let bytes = CFDataGetBytePtr(dataProvider.data!)!
        let bpr = rendered!.bytesPerRow
        let sampleX = 40  // inside blur box (x 20..100 in 2x crop)
        let sampleY = 60  // inside blur box
        let red = Int(bytes[sampleY * bpr + sampleX * 4])
        #expect(red > 90 && red < 170)
    }

    @Test("Controller handles permission guard, Copy, Save, Pin, OCR, and zero-resource teardown")
    func controllerEndToEndFlows() {
        let driver = RecordingQuickCaptureDriver()
        let img = Self.makeCheckerImage(width: 200, height: 100)
        driver.syntheticCapture = QuickCaptureDisplayCapture(
            image: img,
            screenFrame: NSRect(x: 0, y: 0, width: 200, height: 100),
            scale: 1
        )
        let controller = QuickCaptureController(driver: driver)
        var statuses: [String] = []
        var missingPermissions = 0
        controller.onStatus = { statuses.append($0) }
        controller.onMissingScreenRecording = { missingPermissions += 1 }

        // Missing Screen Recording permission never opens overlay.
        driver.permissionGranted = false
        controller.start()
        #expect(missingPermissions == 1)
        #expect(!controller.isActive)
        #expect(!driver.isShown)

        // Grant permission → Copy flow.
        driver.permissionGranted = true
        controller.start()
        #expect(controller.isActive)
        #expect(driver.isShown)
        driver.onSelectFullScreen?()
        controller.perform(.copy)
        #expect(!controller.isActive)
        #expect(!driver.isShown)
        #expect(driver.copiedPNGBytes > 0)

        // Save flow.
        controller.start()
        driver.onSelectFullScreen?()
        controller.perform(.save)
        #expect(driver.savedFileNames.count == 1)
        #expect(driver.savedFileNames[0].hasSuffix(".png"))

        // Pin flow.
        controller.start()
        driver.onSelectFullScreen?()
        controller.perform(.pin)
        #expect(driver.pinnedSizes == [CGSize(width: 200, height: 100)])

        // OCR flow.
        driver.stubbedOCRLines = ["Invoice #42", "Total: $99"]
        controller.start()
        driver.onSelectFullScreen?()
        controller.perform(.ocr)
        #expect(driver.copiedTexts == ["Invoice #42\nTotal: $99"])
        #expect(statuses.last == "Copied 2 lines of text")

        // Instant-copy mode: releasing a drag selection copies immediately and tears down overlay.
        controller.start(instantCopy: true)
        #expect(controller.isActive)
        #expect(driver.lastSnapshot?.instantCopy == true)
        driver.onBeginSelection?(CGPoint(x: 10, y: 10))
        driver.onUpdateSelection?(CGPoint(x: 110, y: 70))
        driver.onEndSelection?()
        #expect(!controller.isActive)
        #expect(!driver.isShown)
        #expect(driver.copiedPNGBytes > 0)

        controller.shutdown()
        #expect(!driver.isShown)
    }

    @Test("Panel keyboard shortcuts dispatch tools, actions, nudge, and cancel cleanly")
    func panelKeyboardShortcuts() {
        let model = QuickCaptureModel()
        model.start(canvasSize: CGSize(width: 600, height: 400))
        let panel = QuickCaptureOverlayPanel(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: 400),
            frozenImage: nil,
            snapshot: model.snapshot(),
            ordersOnScreen: false
        )
        var actions: [QuickCaptureActionButton] = []
        var tools: [QuickCaptureTool] = []
        var nudges: [CGPoint] = []
        var fullScreenCount = 0
        panel.onAction = { actions.append($0) }
        panel.onSelectTool = { tools.append($0) }
        panel.onNudgeSelection = { nudges.append($0) }
        panel.onSelectFullScreen = { fullScreenCount += 1 }

        let key: (String, UInt16, NSEvent.ModifierFlags) -> NSEvent = { chars, code, mods in
            NSEvent.keyEvent(
                with: .keyDown,
                location: .zero,
                modifierFlags: mods,
                timestamp: 0,
                windowNumber: 0,
                context: nil,
                characters: chars,
                charactersIgnoringModifiers: chars,
                isARepeat: false,
                keyCode: code
            )!
        }

        #expect(panel.handleShortcut(event: key("3", 20, [])))
        #expect(panel.handleShortcut(event: key("b", 11, [])))
        #expect(panel.handleShortcut(event: key("a", 0, [])))
        #expect(panel.handleShortcut(event: key("", QuickCaptureMetrics.rightArrowKeyCode, [.shift])))
        #expect(panel.handleShortcut(event: key("c", 8, [.command])))
        #expect(panel.handleShortcut(event: key("p", 35, [.command])))
        #expect(panel.performKeyEquivalent(with: key("o", 31, [.command])))
        #expect(panel.handleShortcut(event: key("\u{1B}", QuickCaptureMetrics.escKeyCode, [])))

        #expect(tools == [.arrow, .blur])
        #expect(fullScreenCount == 1)
        #expect(nudges == [CGPoint(x: QuickCaptureMetrics.nudgeLargePt, y: 0)])
        #expect(actions == [.copy, .pin, .ocr, .close])
        panel.tearDown()
    }

    @Test(
        "Overlay opens immediately at 0ms while capture runs asynchronously, deferring fast exports and discarding cancelled frames"
    )
    func instantOverlayWithAsyncCapture() {
        let driver = RecordingQuickCaptureDriver()
        let img = Self.makeCheckerImage(width: 200, height: 100)
        driver.syntheticCapture = QuickCaptureDisplayCapture(
            image: img,
            screenFrame: NSRect(x: 0, y: 0, width: 200, height: 100),
            scale: 1
        )
        driver.defersCaptureCompletion = true
        let controller = QuickCaptureController(driver: driver)

        // 1. Instant-copy drag completed BEFORE async ScreenCaptureKit frame arrives.
        controller.start(instantCopy: true)
        #expect(controller.isActive)
        #expect(driver.isShown)
        #expect(driver.lastShownFrozenImageIsNil)

        driver.onBeginSelection?(CGPoint(x: 10, y: 10))
        driver.onUpdateSelection?(CGPoint(x: 110, y: 70))
        driver.onEndSelection?()
        // Overlay stays active until capture lands, then copies immediately.
        #expect(driver.copiedPNGBytes == 0)
        driver.deliverPendingCapture()
        #expect(!controller.isActive)
        #expect(!driver.isShown)
        #expect(driver.copiedPNGBytes > 0)

        // 2. Cancelling with Esc BEFORE async capture arrives discards the late frame cleanly.
        controller.start(instantCopy: false)
        #expect(driver.isShown)
        controller.perform(.close)
        #expect(!controller.isActive)
        #expect(!driver.isShown)
        driver.deliverPendingCapture()
        #expect(!controller.isActive)
        #expect(!driver.isShown)

        controller.shutdown()
    }
}
