import AppKit
import FlashCore
import FlashKit
import Foundation
import Synchronization
import Testing

@Suite("Plugin Views")
@MainActor
struct PluginViewsTests {
    @Test func documentPaneRendersBlocksKeepsTextKit2AndHandlesLinkFocus() {
        let pane = DocumentPane(frame: NSRect(x: 0, y: 0, width: 600, height: 300))
        let runs: [DocRun] = [
            DocRun(block: .title, level: 0, blockNo: 1, style: [], number: 0, text: "Overview", target: ""),
            DocRun(block: .meta, level: 0, blockNo: 2, style: .metaLabel, number: 0, text: "Author", target: ""),
            DocRun(block: .meta, level: 0, blockNo: 2, style: [], number: 0, text: "Ada", target: ""),
            DocRun(block: .heading, level: 2, blockNo: 3, style: [], number: 0, text: "Details", target: ""),
            DocRun(
                block: .paragraph, level: 0, blockNo: 4, style: .link, number: 0, text: "Flash",
                target: "https://example.com/docs"),
            DocRun(block: .tableRow, level: 0, blockNo: 5, style: .headerCell, number: 0, text: "Col A", target: ""),
            DocRun(block: .tableRow, level: 0, blockNo: 5, style: .headerCell, number: 0, text: "Col B", target: ""),
            DocRun(block: .code, level: 0, blockNo: 6, style: [], number: 0, text: "let x = 1", target: ""),
        ]
        pane.show(runs: runs)
        #expect(pane.bodyText.contains("Overview"))
        #expect(pane.bodyText.contains("Col A"))
        #expect(pane.bodyText.contains("let x = 1"))
        #expect(pane.usesTextKit2)

        #expect(pane.moveLinkFocus(reverse: false))
        #expect(pane.focusedLinkHost == "example.com")
        #expect(pane.usesTextKit2)
    }

    @Test func gridSelectionMovesInTwoDimensionsWithPartialLastRow() {
        // 12 items in 5 columns: row 0 = 0..4, row 1 = 5..9, row 2 = 10..11.
        #expect(PluginGridView.nextIndex(current: 0, count: 12, columns: 5, rowDelta: 0, colDelta: 1) == 1)
        #expect(PluginGridView.nextIndex(current: 1, count: 12, columns: 5, rowDelta: 1, colDelta: 0) == 6)
        #expect(PluginGridView.nextIndex(current: 9, count: 12, columns: 5, rowDelta: 1, colDelta: 0) == 11)
        #expect(PluginGridView.nextIndex(current: 11, count: 12, columns: 5, rowDelta: -1, colDelta: 0) == 6)
        #expect(PluginGridView.nextIndex(current: 0, count: 12, columns: 5, rowDelta: 0, colDelta: -1) == 0)
    }

    @Test func formModelEncodesDefaultsDatesAndAppliesPageState() {
        let records: [FormRecord] = [
            FormRecord(
                kind: .title, fieldKind: nil, flags: 0, fieldNo: 0, limit: 0, id: "", title: "New Issue", value: "",
                hint: ""),
            FormRecord(
                kind: .submit, fieldKind: nil, flags: 0, fieldNo: 0, limit: 0, id: "", title: "Create", value: "",
                hint: ""),
            FormRecord(
                kind: .field, fieldKind: .text, flags: 1, fieldNo: 0, limit: 256, id: "title", title: "Title",
                value: "Bug", hint: "Title\nRequired"),
            FormRecord(
                kind: .field, fieldKind: .toggle, flags: 8, fieldNo: 1, limit: 0, id: "pinned", title: "Pinned",
                value: "1", hint: ""),
            FormRecord(
                kind: .field, fieldKind: .date, flags: 2, fieldNo: 2, limit: 0, id: "due", title: "Due", value: "",
                hint: ""),
        ]
        let tz = TimeZone(secondsFromGMT: 3 * 3600)!
        let model = PluginFormModel(records: records, timeZone: tz)
        #expect(model.title == "New Issue")
        #expect(model.submitTitle == "Create")
        model.dateValues[2] = Date(timeIntervalSince1970: 1_764_921_600)
        model.dateEnabled[2] = true

        let encoded = model.encodeValues()
        #expect(encoded["title"] == "Bug")
        #expect(encoded["pinned"] == "1")
        #expect(encoded["due"]?.hasSuffix("+03:00") == true)

        model.apply(state: [
            PageStateRecord(kind: .error, fieldNo: 0, text: "Required", value: ""),
            PageStateRecord(kind: .submitting, fieldNo: PageStateRecord.noField, text: "", value: ""),
        ])
        #expect(model.errors[0] == "Required")
        #expect(model.isSubmitting)
    }

    @Test func fileSaverCopiesAndMarksDownloadedThroughWriter() throws {
        final class RecordingWriter: QuarantineWriter, @unchecked Sendable {
            var marked: URL?
            func markDownloaded(at url: URL) throws { marked = url }
        }
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("flash-saver-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let src = dir.appendingPathComponent("src.txt")
        let dst = dir.appendingPathComponent("dst.txt")
        try Data("hello views".utf8).write(to: src)

        let writer = RecordingWriter()
        try PluginFileSaver.copyAndMark(sourcePath: src.path, destinationURL: dst, writer: writer)
        #expect(try Data(contentsOf: dst) == Data("hello views".utf8))
        #expect(writer.marked == dst)

        // --save-to and --pick-files only activate in timing mode (--timing-file present).
        #expect(PluginFileSaver.saveToOverride(arguments: ["Flash", "--save-to", "/tmp"]) == nil)
        #expect(PluginFileSaver.pickFilesOverride(arguments: ["Flash", "--pick-files", "/tmp/a"]) == nil)
        #expect(
            PluginFileSaver.saveToOverride(arguments: ["Flash", "--timing-file", "/tmp/t", "--save-to", "/tmp"])
                == URL(fileURLWithPath: "/tmp"))
        #expect(
            PluginFileSaver.pickFilesOverride(
                arguments: ["Flash", "--timing-file", "/tmp/t", "--pick-files", "/tmp/a,/tmp/b"])
                == ["/tmp/a", "/tmp/b"])
    }

    @Test func imageLoaderDeliversToAllWaitersForInFlightKey() async throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("flash-img-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let imgURL = dir.appendingPathComponent("dot.png")
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 4, pixelsHigh: 4, bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        let png = rep.representation(using: .png, properties: [:])!
        try png.write(to: imgURL)

        let gate = DispatchSemaphore(value: 0)
        let loader = PluginImageLoader { _, _ in
            _ = gate.wait(timeout: .now() + .seconds(2))
            return ImageOpenResult(state: .ready, imageType: .png, sizeBytes: UInt32(png.count), path: imgURL.path)
        }

        var delivered: [Bool] = []
        await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
            var remaining = 2
            let finish: @MainActor (NSImage?) -> Void = { img in
                delivered.append(img != nil)
                remaining -= 1
                if remaining == 0 {
                    cont.resume()
                }
            }
            // Prefetch starts the in-flight decode; willDisplay joins the same key.
            loader.load(plugin: "me/p", imageRef: "dot.png", maxPixelSize: 64, completion: finish)
            loader.load(plugin: "me/p", imageRef: "dot.png", maxPixelSize: 64, completion: finish)
            gate.signal()
        }
        #expect(delivered == [true, true])
    }

    @Test func dashboardNavigationMovesAcrossHeroKpiGridAndSecondaryRows() {
        // Layout: hero (0), 4 KPI cards in 3 cols (1..4 -> row 1: 1,2,3; row 2: 4), 2 secondary rows (5, 6).
        // Total = 7 items.
        #expect(
            PluginDashboardView.nextIndex(
                current: 0, heroCount: 1, kpiCount: 4, totalCount: 7, columns: 3, rowDelta: 1, colDelta: 0) == 1)
        #expect(
            PluginDashboardView.nextIndex(
                current: 1, heroCount: 1, kpiCount: 4, totalCount: 7, columns: 3, rowDelta: 0, colDelta: 1) == 2)
        #expect(
            PluginDashboardView.nextIndex(
                current: 2, heroCount: 1, kpiCount: 4, totalCount: 7, columns: 3, rowDelta: -1, colDelta: 0) == 0)
        #expect(
            PluginDashboardView.nextIndex(
                current: 1, heroCount: 1, kpiCount: 4, totalCount: 7, columns: 3, rowDelta: 1, colDelta: 0) == 4)
        #expect(
            PluginDashboardView.nextIndex(
                current: 4, heroCount: 1, kpiCount: 4, totalCount: 7, columns: 3, rowDelta: 1, colDelta: 0) == 5)
        #expect(
            PluginDashboardView.nextIndex(
                current: 5, heroCount: 1, kpiCount: 4, totalCount: 7, columns: 3, rowDelta: 1, colDelta: 0) == 6)
        #expect(
            PluginDashboardView.nextIndex(
                current: 5, heroCount: 1, kpiCount: 4, totalCount: 7, columns: 3, rowDelta: -1, colDelta: 0) == 4)
    }

    @Test func dashboardViewRendersHeroMetricsSparklinesAndSecondaryRowsAndTracksSelection() {
        let dash = PluginDashboardView(frame: NSRect(x: 0, y: 0, width: 720, height: 420))
        var selectedRows: [Int] = []
        dash.onSelect = { selectedRows.append($0) }

        let items: [PluginDashboardItem] = [
            PluginDashboardItem(
                rowIndex: 0, title: "Download", subtitle: "Measured just now", isHero: true,
                metric: PluginRichUIState.Metric(value: "412.6 Mbps", tone: 1, progressPermille: 825),
                sparkline: PluginRichUIState.Sparkline(tone: 1, values: [0, 400, 800, 1000]),
                icon: "bolt"),
            PluginDashboardItem(
                rowIndex: 1, title: "Upload", subtitle: "Measured just now",
                metric: PluginRichUIState.Metric(value: "94.2 Mbps", tone: 2, progressPermille: 640),
                icon: "bolt"),
            PluginDashboardItem(
                rowIndex: 2, title: "Latency", subtitle: "Cloudflare",
                metric: PluginRichUIState.Metric(value: "14 ms", tone: 2, progressPermille: 920),
                icon: "clock"),
            PluginDashboardItem(
                rowIndex: 3, title: "Jitter", subtitle: "Variation",
                metric: PluginRichUIState.Metric(value: "2 ms", tone: 2, progressPermille: 980),
                icon: "clock"),
            PluginDashboardItem(rowIndex: 4, title: "Run Again", subtitle: "Cloudflare", icon: "refresh"),
        ]
        dash.show(layout: BlockLayoutInfo(kind: .dashboard, columns: 3), items: items, selectedRowIndex: nil)
        #expect(dash.selectedRowIndex == 0)

        #expect(dash.moveSelection(rowDelta: 1, colDelta: 0) == 1)
        #expect(dash.moveSelection(rowDelta: 0, colDelta: 1) == 2)
        #expect(dash.moveSelection(rowDelta: 1, colDelta: 0) == 4)
        #expect(selectedRows == [1, 2, 4])
    }

    @Test func swatchAndGlyphGridsSkipImageLoaderAndParseHexColors() {
        #expect(DashboardMetrics.color(fromHex: "#1E3A8A") != nil)
        #expect(DashboardMetrics.color(fromHex: "invalid") == nil)

        let imageOpens = Mutex(0)
        let loader = PluginImageLoader { _, _ in
            imageOpens.withLock { $0 += 1 }
            return nil
        }

        let swatchGrid = PluginGridView(frame: NSRect(x: 0, y: 0, width: 720, height: 420))
        swatchGrid.show(
            plugin: "flash/color-palette",
            layout: BlockLayoutInfo(kind: .grid, columns: 6, aspectW: 1, aspectH: 1, cellSwatch: true),
            cells: [
                PluginGridCell(rowIndex: 0, title: "Navy", imageRef: nil, swatchHex: "#1E3A8A", isLightInk: true),
                PluginGridCell(rowIndex: 1, title: "Rose", imageRef: nil, swatchHex: "#FFF1F2", isLightInk: false),
            ],
            selectedIndex: 0,
            loader: loader
        )
        swatchGrid.layoutSubtreeIfNeeded()
        #expect(imageOpens.withLock { $0 } == 0)

        let glyphGrid = PluginGridView(frame: NSRect(x: 0, y: 0, width: 720, height: 420))
        glyphGrid.show(
            plugin: "flash/symbols",
            layout: BlockLayoutInfo(kind: .grid, columns: 6, aspectW: 1, aspectH: 1, cellGlyph: true),
            cells: [
                PluginGridCell(rowIndex: 0, title: "Command", imageRef: nil, glyph: "⌘"),
                PluginGridCell(rowIndex: 1, title: "Option", imageRef: nil, glyph: "⌥"),
            ],
            selectedIndex: 0,
            loader: loader
        )
        glyphGrid.layoutSubtreeIfNeeded()
        #expect(imageOpens.withLock { $0 } == 0)
    }
}
