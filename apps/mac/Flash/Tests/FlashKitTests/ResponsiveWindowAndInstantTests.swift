import AppKit
import CoreGraphics
import FlashCore
import Testing

@testable import FlashKit

@Suite("Responsive Window Presets & Zero-Enter Instant Keywords")
@MainActor
struct ResponsiveWindowAndInstantTests {
    @Test("Base responsive sizes match the 4 display fixtures")
    func baseResponsiveDisplayFixtures() {
        // 14" MacBook logical points (1512 x 944) -> 700 x 453
        let mbp14 = responsiveBaseSize(for: CGRect(x: 0, y: 0, width: 1512, height: 944), size: .default)
        #expect(mbp14 == CGSize(width: 700, height: 453))

        // 1080p desktop work area (1920 x 1040) -> 806 x 499
        let fhd = responsiveBaseSize(for: CGRect(x: 0, y: 0, width: 1920, height: 1040), size: .default)
        #expect(fhd == CGSize(width: 806, height: 499))

        // 2K 100% display work area (2560 x 1400) -> 960 x 600
        let qhd = responsiveBaseSize(for: CGRect(x: 0, y: 0, width: 2560, height: 1400), size: .default)
        #expect(qhd == CGSize(width: 960, height: 600))

        // 2K at 125% scaling -> logical 2048 x 1112 -> 860 x 534
        let qhd125 = responsiveBaseSize(for: CGRect(x: 0, y: 0, width: 2048, height: 1112), size: .default)
        #expect(qhd125 == CGSize(width: 860, height: 534))
    }

    @Test("Window size multiplier and studio/browser presets expand and cap at 90% of work area")
    func presetsAndMultipliers() {
        let visible = CGRect(x: 0, y: 0, width: 1920, height: 1040)
        let compact = responsivePresetSize(for: visible, size: .compact, preset: .default)
        let standard = responsivePresetSize(for: visible, size: .default, preset: .default)
        let large = responsivePresetSize(for: visible, size: .large, preset: .default)
        #expect(compact.width < standard.width && standard.width < large.width)
        #expect(compact.height < standard.height && standard.height < large.height)

        let studio = responsivePresetSize(for: visible, size: .default, preset: .studio)
        let browser = responsivePresetSize(for: visible, size: .default, preset: .browser)
        #expect(studio.width > standard.width && studio.height > standard.height)
        #expect(browser.width > studio.width && browser.height > studio.height)

        // Small screen caps every preset at 90% of work area.
        let small = CGRect(x: 0, y: 0, width: 1000, height: 650)
        let capped = responsivePresetSize(for: small, size: .large, preset: .browser)
        #expect(capped.width <= 900)
        #expect(capped.height <= 585)
    }

    @Test("Compact empty root keeps search-row height while expanded presets grow with fixed top edge")
    func compactRootAndFixedTopEdge() {
        let screen = ScreenFrames(
            frame: CGRect(x: 0, y: 0, width: 1920, height: 1080),
            visibleFrame: CGRect(x: 0, y: 0, width: 1920, height: 1040)
        )
        let bare = responsivePanelFrame(on: screen, size: .default, preset: .default, compact: true, grown: false)
        let expanded = responsivePanelFrame(on: screen, size: .default, preset: .default, compact: false, grown: true)
        let studio = responsivePanelFrame(on: screen, size: .default, preset: .studio, compact: false, grown: true)

        #expect(bare.height == PanelMetrics.searchRowHeight)
        #expect(bare.width == expanded.width)
        #expect(bare.maxY == expanded.maxY)
        #expect(expanded.maxY == studio.maxY)
        #expect(studio.width > expanded.width)
        #expect(
            PanelMetrics.visibleRows(forPanelHeight: studio.height)
                > PanelMetrics.visibleRows(forPanelHeight: expanded.height))
    }

    @Test("Zero-Enter matches ready instant plugins on keyword + space and ignores non-instant or unready ones")
    func instantPluginMatching() {
        let symbols = InstalledPlugin(
            state: .ready, isInstant: true, id: "flash/symbols", name: "Symbols", keyword: "sym")
        let speedTest = InstalledPlugin(
            state: .ready, isInstant: false, id: "flash/speed-test", name: "Speed Test", keyword: "speedtest")
        let offWeather = InstalledPlugin(
            state: .off, isInstant: true, id: "flash/weather", name: "Weather", keyword: "weather")
        let list = [symbols, speedTest, offWeather]

        #expect(LauncherController.matchInstantPlugin(for: "sym", plugins: list) == nil)
        #expect(LauncherController.matchInstantPlugin(for: "speedtest ", plugins: list) == nil)
        #expect(LauncherController.matchInstantPlugin(for: "weather istanbul", plugins: list) == nil)

        let bareSpace = LauncherController.matchInstantPlugin(for: "sym ", plugins: list)
        #expect(bareSpace?.plugin.id == "flash/symbols")
        #expect(bareSpace?.keyword == "sym")
        #expect(bareSpace?.remainder == "")

        let withQuery = LauncherController.matchInstantPlugin(for: "SYM arrow", plugins: list)
        #expect(withQuery?.plugin.id == "flash/symbols")
        #expect(withQuery?.keyword == "SYM")
        #expect(withQuery?.remainder == "arrow")
    }

    @Test("Zero-Enter enters instant plugin scope and empty Backspace restores keyword to root")
    func instantEntryAndBackspaceRestore() {
        let fixture = ControllerFixture()
        let symbols = InstalledPlugin(
            state: .ready, isInstant: true, windowPreset: .studio, id: "flash/symbols",
            name: "Unicode Symbols", keyword: "sym")
        fixture.controller.updatePlugins([symbols])
        fixture.controller.show()

        fixture.controller.content.field.stringValue = "sym arrow"
        fixture.controller.controlTextDidChange(
            Notification(name: NSControl.textDidChangeNotification, object: fixture.controller.content.field))

        #expect(fixture.session.scope == .plugin("flash/symbols"))
        #expect(fixture.controller.content.field.stringValue == "arrow")
        #expect(fixture.controller.activeWindowPreset == .studio)

        // Clearing field and pressing Backspace pops back to root restoring "sym" (no space).
        fixture.controller.content.field.stringValue = ""
        let editor = NSTextView()
        let handled = fixture.controller.control(
            fixture.controller.content.field,
            textView: editor,
            doCommandBy: #selector(NSResponder.deleteBackward(_:)))
        #expect(handled)
        #expect(fixture.session.scope == .root)
        #expect(fixture.controller.content.field.stringValue == "sym")
        #expect(fixture.controller.activeWindowPreset == .default)
    }
}
