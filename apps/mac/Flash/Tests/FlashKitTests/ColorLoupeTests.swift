import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Screen Color Loupe & Live Contrast")
@MainActor
struct ColorLoupeTests {
    @Test func wcagContrastEvaluatesExactThresholdsForAaaAaAaLargeAndFail() {
        let black = RgbColor(r: 0, g: 0, b: 0)
        let white = RgbColor(r: 255, g: 255, b: 255)

        let maxContrast = ColorLoupeModel.evaluateWcag(foreground: black, background: white)
        #expect(abs(maxContrast.ratio - 21.0) < 0.001)
        #expect(maxContrast.level == .aaa)
        #expect(maxContrast.badgeText == "AAA")
        #expect(maxContrast.formatLine() == "21.00:1 AAA")

        // Symmetry: swapping FG and BG preserves contrast ratio identically.
        let reversed = ColorLoupeModel.evaluateWcag(foreground: white, background: black)
        #expect(abs(reversed.ratio - maxContrast.ratio) < 0.0001)

        // Identical colours produce 1.00:1 Fail.
        let same = ColorLoupeModel.evaluateWcag(foreground: white, background: white)
        #expect(abs(same.ratio - 1.0) < 0.001)
        #expect(same.level == .fail)
        #expect(same.formatLine() == "1.00:1 Fail")

        // #767676 on #FFFFFF is the canonical WCAG 2.1 AA (~4.54:1) boundary.
        let aaGray = RgbColor(r: 118, g: 118, b: 118)
        let aaResult = ColorLoupeModel.evaluateWcag(foreground: aaGray, background: white)
        #expect(aaResult.ratio >= 4.5 && aaResult.ratio < 7.0)
        #expect(aaResult.level == .aa)
        #expect(aaResult.badgeText == "AA")

        // #949494 on #FFFFFF passes AA Large (~3.03:1) but not normal AA.
        let aaLargeGray = RgbColor(r: 148, g: 148, b: 148)
        let aaLargeResult = ColorLoupeModel.evaluateWcag(foreground: aaLargeGray, background: white)
        #expect(aaLargeResult.ratio >= 3.0 && aaLargeResult.ratio < 4.5)
        #expect(aaLargeResult.level == .aaLarge)
        #expect(aaLargeResult.badgeText == "AA Large")

        // #AAAAAA on #FFFFFF fails (~2.32:1).
        let failGray = RgbColor(r: 170, g: 170, b: 170)
        let failResult = ColorLoupeModel.evaluateWcag(foreground: failGray, background: white)
        #expect(failResult.ratio < 3.0)
        #expect(failResult.level == .fail)
    }

    @Test func formattingHexRgbHslCssVarAndSafeHexParsing() {
        let red = RgbColor(r: 255, g: 0, b: 0)
        let green = RgbColor(r: 0, g: 255, b: 0)
        let blue = RgbColor(r: 0, g: 0, b: 255)
        let amber = RgbColor(r: 245, g: 166, b: 35)

        #expect(red.formatHex() == "#FF0000")
        #expect(red.formatRgb() == "rgb(255, 0, 0)")
        #expect(red.formatHsl() == "hsl(0, 100%, 50%)")
        #expect(green.formatHsl() == "hsl(120, 100%, 50%)")
        #expect(blue.formatHsl() == "hsl(240, 100%, 50%)")
        #expect(amber.formatHex() == "#F5A623")
        #expect(amber.formatRgb() == "rgb(245, 166, 35)")
        #expect(amber.formatHsl() == "hsl(37, 91%, 55%)")
        #expect(amber.formatCssVar() == "--flash-color: #F5A623;")
        #expect(amber.formatCssVar(name: "accent") == "--accent: #F5A623;")

        #expect(RgbColor.parseHex("#F5A623") == amber)
        #expect(RgbColor.parseHex("  f5a623 \n") == amber)
        #expect(RgbColor.parseHex("#f0a") == RgbColor(r: 255, g: 0, b: 170))
        #expect(RgbColor.parseHex("000") == RgbColor(r: 0, g: 0, b: 0))
        #expect(RgbColor.parseHex("") == nil)
        #expect(RgbColor.parseHex("#12345") == nil)
        #expect(RgbColor.parseHex("#GGGGGG") == nil)
        #expect(RgbColor.parseHex("#12345678") == nil)
    }

    @Test func ramHistoryDeduplicatesAndCapsAtEightEntries() {
        let model = ColorLoupeModel()
        for idx: UInt8 in 1...10 {
            model.recordHistory(RgbColor(r: idx, g: idx, b: idx))
        }
        #expect(model.history.count == ColorLoupeMetrics.maxHistory)
        #expect(model.history.first == RgbColor(r: 10, g: 10, b: 10))
        #expect(model.history.last == RgbColor(r: 3, g: 3, b: 3))

        // Re-picking an existing colour promotes it to index 0 without duplicating.
        let promoted = RgbColor(r: 5, g: 5, b: 5)
        model.recordHistory(promoted)
        #expect(model.history.count == ColorLoupeMetrics.maxHistory)
        #expect(model.history.first == promoted)
        #expect(model.history.filter { $0 == promoted }.count == 1)
    }

    @Test func controllerPinSwapFormatCycleAndSamplerCopyFlow() {
        let driver = RecordingColorLoupeDriver()
        var copied: [String] = []
        var statuses: [String] = []

        let controller = ColorLoupeController(
            driver: driver,
            copyText: { copied.append($0) }
        )
        controller.onStatus = { statuses.append($0) }

        #expect(!controller.isShown)
        #expect(controller.toggle())
        #expect(controller.isShown)

        // Pick foreground black and background white via zero-permission sampler seam.
        driver.nextSampledColor = RgbColor(r: 0, g: 0, b: 0)
        controller.pick(target: .foreground)
        #expect(controller.model.foreground == RgbColor(r: 0, g: 0, b: 0))
        #expect(copied.last == "#000000")

        driver.nextSampledColor = RgbColor(r: 255, g: 255, b: 255)
        controller.pick(target: .background)
        #expect(controller.model.background == RgbColor(r: 255, g: 255, b: 255))
        #expect(copied.last == "#FFFFFF")
        #expect(controller.model.contrast.level == .aaa)
        #expect(abs(controller.model.contrast.ratio - 21.0) < 0.001)

        // Swap FG and BG cleanly.
        driver.onSwapPair?()
        #expect(controller.model.foreground == RgbColor(r: 255, g: 255, b: 255))
        #expect(controller.model.background == RgbColor(r: 0, g: 0, b: 0))

        // Cycle formats: HEX -> RGB -> HSL -> HEX.
        #expect(controller.cycleFormat() == .rgb)
        #expect(controller.model.formattedActiveColor == "rgb(255, 255, 255)")
        #expect(controller.cycleFormat() == .hsl)
        #expect(controller.model.formattedActiveColor == "hsl(0, 0%, 100%)")
        #expect(controller.cycleFormat() == .hex)

        // Cancelled sampler (nil) leaves state untouched.
        driver.nextSampledColor = nil
        let previousColor = controller.model.activeColor
        controller.pick(target: .active)
        #expect(controller.model.activeColor == previousColor)
        #expect(!statuses.isEmpty)
    }

    @Test func liveOverlayPanelIsNonActivatingDraggableTopRightDockedAndConvertsSRGB() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let driver = LiveColorLoupeDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false
        )
        defer { driver.hide() }

        #expect(driver.panel == nil)
        #expect(!driver.isShown)

        let model = ColorLoupeModel()
        driver.show(snapshot: model.snapshot(isShown: true))
        let panel = try #require(driver.panel)
        #expect(driver.isShown)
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

        let docked = ColorLoupeOverlayPanel.topRightFrame(in: visible)
        #expect(docked.origin.x == visible.maxX - ColorLoupeMetrics.panelWidth - ColorLoupeMetrics.screenMargin)
        #expect(docked.origin.y == visible.maxY - ColorLoupeMetrics.panelHeight - ColorLoupeMetrics.screenMargin)

        // Round-trip sRGB conversion via ColorLoupeMetrics.
        let sample = RgbColor(r: 214, g: 207, b: 194)
        let ns = ColorLoupeMetrics.nsColor(for: sample)
        #expect(ColorLoupeMetrics.rgbColor(from: ns) == sample)

        driver.hide()
        #expect(!driver.isShown)
    }

    @Test func appDelegateWiresColorLoupeCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("color-loupe-delegate")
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

        let loupe = try #require(delegate.colorLoupe)
        #expect(!loupe.isShown)
        #expect(!delegate.model.isColorLoupeVisible)

        // Flash command toggles panel visible.
        delegate.runFlashCommand("color_loupe")
        #expect(loupe.isShown)
        #expect(delegate.model.isColorLoupeVisible)

        // Swap FG/BG and cycle format via commands and menu actions.
        let initialFg = loupe.model.foreground
        let initialBg = loupe.model.background
        delegate.runFlashCommand("color_loupe_swap")
        #expect(loupe.model.foreground == initialBg)
        #expect(loupe.model.background == initialFg)

        delegate.menuActions.cycleColorLoupeFormat()
        #expect(loupe.model.format == .rgb)

        // Shutdown hides panel and clears references cleanly.
        delegate.shutdown()
        #expect(delegate.colorLoupe == nil)
        #expect(!delegate.model.isColorLoupeVisible)
        #expect(!loupe.isShown)
    }
}
