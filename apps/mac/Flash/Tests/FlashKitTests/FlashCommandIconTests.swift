import AppKit
import FlashCore
import SwiftUI
import Testing

@testable import FlashKit

@MainActor
struct FlashCommandIconTests {
    private func row(_ key: String, kind: UInt16 = ResultRow.commandKind) -> ResultRow {
        ResultRow(title: "Row", iconKey: key, accessory: "", kind: kind)
    }

    @Test func flagshipCommandsGetTheirOwnPicture() {
        #expect(FlashCommandIcon.forResultRow(row("clipboard.history")) == .clipboard)
        #expect(FlashCommandIcon.forResultRow(row("snippets.search")) == .snippets)
        #expect(FlashCommandIcon.forResultRow(row("store.open")) == .store)
        #expect(FlashCommandIcon.forResultRow(row("calendar.schedule")) == .calendar)
        #expect(FlashCommandIcon.forResultRow(row("files.search")) == .files)
        #expect(FlashCommandIcon.forResultRow(row("navigation.switch_windows")) == .windows)
        #expect(FlashCommandIcon.forResultRow(row("emoji.search")) == .emoji)
        #expect(FlashCommandIcon.forResultRow(row("flash.settings")) == .settings)
        #expect(FlashCommandIcon.forResultRow(row(CommandSymbols.whatsNewIconKey)) == .whatsNew)
        #expect(FlashCommandIcon.forResultRow(row("system.lock")) == .lock)
        #expect(FlashCommandIcon.forResultRow(row("system.toggle_dark_mode")) == .darkMode)
        #expect(FlashCommandIcon.forResultRow(row("system.monitor")) == .monitor)
        #expect(FlashCommandIcon.forResultRow(row("system.shut_down")) == .power)
        #expect(FlashCommandIcon.forResultRow(row("timers.show")) == .timers)
        #expect(FlashCommandIcon.forResultRow(row("quicklinks.search")) == .quicklinks)
        #expect(FlashCommandIcon.forResultRow(row("notes.open")) == .notes)
    }

    @Test func otherSystemCommandsShareTheMachinedTileWithTheirSymbol() {
        #expect(FlashCommandIcon.forResultRow(row("system.empty_trash")) == .machined(symbol: "trash"))
        #expect(FlashCommandIcon.forResultRow(row("system.unknown_command")) == nil, "no symbol, no picture")
    }

    @Test func kindsWithoutAKeyFallBackToTheirFamily() {
        #expect(FlashCommandIcon.forResultRow(row("", kind: ResultRow.calcKind)) == .calculator)
        #expect(FlashCommandIcon.forResultRow(row("", kind: ResultRow.snippetKind)) == .snippets)
        #expect(FlashCommandIcon.forResultRow(row("", kind: ResultRow.quicklinkKind)) == .quicklinks)
        #expect(FlashCommandIcon.forResultRow(row("com.apple.Safari", kind: ResultRow.appKind)) == nil)
        #expect(FlashCommandIcon.forResultRow(row("files.duplicate_finder")) == nil, "a tool keeps its symbol")
    }

    @Test func settingsExtensionsShareTheLauncherIcons() {
        #expect(FlashCommandIcon.forSettingsPage(.clipboard) == .clipboard)
        #expect(FlashCommandIcon.forSettingsPage(.windowManagement) == .windows)
        #expect(FlashCommandIcon.forSettingsPage(.plugins) == .store)
        #expect(FlashCommandIcon.forSettingsPage(.general) == nil, "core pages keep their quiet tile")
    }

    @Test func iconsAreFullColourCachedAndDrawnForBothScales() throws {
        let size = PanelChromeMetrics.rowAppIconSize
        let image = FlashCommandIconCache.image(.clipboard, points: size)
        #expect(!image.isTemplate, "a template would be tinted white and lose its colours")
        #expect(image.size == NSSize(width: size, height: size))
        #expect(FlashCommandIconCache.image(.clipboard, points: size) === image, "drawn once, then reused")
        let widths = Set(image.representations.map(\.pixelsWide))
        #expect(widths == [Int(size), Int(size * 2)])
    }

    @Test func everySceneDrawsAnOpaqueSquircleWithClearCorners() throws {
        for icon in FlashCommandIcon.scenes + [.machined(symbol: "trash")] {
            let image = try #require(FlashCommandIconArt.cgImage(icon, pixels: 64), "\(icon)")
            let rep = NSBitmapImageRep(cgImage: image)
            let corner = try #require(rep.colorAt(x: 0, y: 0))
            let middle = try #require(rep.colorAt(x: 32, y: 32))
            #expect(corner.alphaComponent < 0.05, "\(icon): the squircle leaves the corner clear")
            #expect(middle.alphaComponent > 0.95, "\(icon): the tile is solid")
        }
    }

    @Test func aRoundedSpecClearsTheWindowAndClipsItsContent() throws {
        let controller = HostedWindowController(
            spec: HostedWindowSpec(
                title: "T", identifier: "flash.test", size: NSSize(width: 300, height: 200), autosaveName: nil,
                unifiedToolbar: true, cornerRadius: SettingsSidebarMetrics.windowCornerRadius),
            activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil, registry: HostedWindows())
        controller.orderFront = { _ in }
        controller.isKey = { _ in true }
        controller.show(Text("x"), model: nil)
        defer { controller.close() }
        let window = try #require(controller.window)
        #expect(!window.isOpaque && window.backgroundColor == .clear)
        let layer = try #require(window.contentView?.layer)
        #expect(layer.cornerRadius == SettingsSidebarMetrics.windowCornerRadius)
        #expect(layer.cornerCurve == .continuous && layer.masksToBounds)
        #expect(window.styleMask.contains(.titled), "the traffic lights stay the system's own")
        let concentric = SettingsSidebarMetrics.windowCornerRadius - SettingsSidebarMetrics.inset
        #expect(SettingsSidebarMetrics.radius == concentric, "the sidebar's corner follows the window's")
    }

    @Test func aPlainSpecKeepsTheSystemCorner() throws {
        let controller = HostedWindowController(
            spec: HostedWindowSpec(
                title: "T", identifier: "flash.test", size: NSSize(width: 300, height: 200), autosaveName: nil),
            activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil, registry: HostedWindows())
        controller.orderFront = { _ in }
        controller.isKey = { _ in true }
        controller.show(Text("x"), model: nil)
        defer { controller.close() }
        let window = try #require(controller.window)
        #expect(window.isOpaque)
        #expect(window.backgroundColor == FlashColor.bgWindow)
    }
}
