import AppKit
import FlashCore
import Testing

@testable import FlashKit

@Suite @MainActor
struct ClipboardPreviewTests {
    @Test func textAndLinkPreviewFormatsMetadata() {
        let code = ClipboardPreviewContent.make(
            payload: ClipPayload(kind: .text, text: "swift build -c release", sourceApp: "Terminal"),
            sourceName: "Terminal")
        #expect(code.body == .text("swift build -c release"))
        #expect(code.sourceLabel == "Copied from Terminal")
        #expect(code.metaLabel == "22 chars \u{2022} Text")

        let link = ClipboardPreviewContent.make(
            payload: ClipPayload(kind: .text, text: "https://developer.apple.com/design"),
            sourceName: "Safari")
        #expect(link.sourceLabel == "Copied from Safari")
        #expect(link.metaLabel == "34 chars \u{2022} Link")
    }

    @Test func hexColorPreviewDetectsSwatch() {
        let preview = ClipboardPreviewContent.make(
            payload: ClipPayload(kind: .text, text: "#1d3b73"),
            sourceName: "Figma")
        #expect(preview.body == .color(rgba: 0x1D3B_73FF, description: "#1D3B73\nrgb(29, 59, 115)"))
        #expect(preview.sourceLabel == "Copied from Figma")
        #expect(preview.metaLabel == "#1D3B73 \u{2022} Color")
    }

    @Test func filesPreviewShortensHomeFolder() {
        let preview = ClipboardPreviewContent.make(
            payload: ClipPayload(kind: .files, filePaths: ["/Users/demo/Desktop/a.txt", "/Users/demo/Desktop/b.txt"]),
            sourceName: "Finder",
            homeFolder: "/Users/demo")
        #expect(preview.body == .files("~/Desktop/a.txt\n~/Desktop/b.txt"))
        #expect(preview.sourceLabel == "Copied from Finder")
        #expect(preview.metaLabel == "2 files \u{2022} Files")
    }

    @Test func splitPaneLayoutSplitsListAndPreviewCleanly() {
        let content = PanelContentView()
        content.frame = NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height)
        content.showsClipboardPreview = true
        content.show(.list)
        content.layoutSubtreeIfNeeded()

        #expect(!content.clipboardPreview.isHidden)
        #expect(!content.clipboardDivider.isHidden)
        #expect(content.clipboardDivider.frame.minX == ClipboardPreviewMetrics.listWidth)
        #expect(content.scroll.frame.maxX <= content.clipboardDivider.frame.minX)
        #expect(content.clipboardPreview.frame.minX == content.clipboardDivider.frame.maxX)
        #expect(content.clipboardPreview.frame.maxX == PanelMetrics.width)

        content.showsClipboardPreview = false
        content.layoutSubtreeIfNeeded()
        #expect(content.clipboardPreview.isHidden)
        #expect(content.scroll.frame.width == PanelMetrics.width - 2 * PanelMetrics.listSidePadding)
    }

    @Test func stackedClipCellPlacesTitleAboveSubtitle() {
        let cell = ResultCellView(
            frame: NSRect(x: 0, y: 0, width: ClipboardPreviewMetrics.listWidth, height: PanelMetrics.rowHeight))
        cell.show(
            ResultRow(title: "@property --beam-angle {", subtitle: "Xcode \u{2022} 2m ago", kind: ResultRow.clipKind),
            image: nil,
            folderText: "Xcode \u{2022} 2m ago",
            digit: nil,
            showsKind: false,
            stacked: true)
        cell.layoutSubtreeIfNeeded()

        #expect(cell.title.frame.maxY <= cell.folder.frame.minY)
        #expect(cell.title.frame.width > 180)
        #expect(cell.keycap.isHidden)
    }

    @Test func calcHeroSplitsCurrencyNoteFromExpressionCleanly() {
        let parsed = CalcHeroView.splitExpressionAndNote("100 usd to try \u{00B7} ECB reference rate via EUR")
        #expect(parsed.expression == "100 usd to try")
        #expect(parsed.note == "ECB reference rate via EUR")

        let plain = CalcHeroView.splitExpressionAndNote("15% of 2400")
        #expect(plain.expression == "15% of 2400")
        #expect(plain.note.isEmpty)
    }

    @Test func kindFilterCyclesWithTabDelta() {
        let content = PanelContentView()
        content.showsKindFilter = true
        var picked: ClipKinds = []
        content.onKindFilterChange = { picked = $0 }
        #expect(content.cycleKindFilter(delta: 1))
        #expect(picked == .text)
        #expect(content.cycleKindFilter(delta: -1))
        #expect(picked.isEmpty)
    }
}
