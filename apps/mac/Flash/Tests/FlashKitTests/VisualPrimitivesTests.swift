import AppKit
import FlashCore
import PDFKit
import Testing

@testable import FlashKit

@Suite("API 1.14 Composable Native Visual Primitives")
@MainActor
struct VisualPrimitivesTests {
    @Test("PluginVisualsState decodes all 14 API 1.14 layout record kinds cleanly")
    func decodesAllApi114LayoutRecords() {
        let records: [LayoutRecord] = [
            LayoutRecord(
                kind: .gauge, flags: 1 | (1 << 8), row: 0, count: (1200 << 16) | 500, text: "100 Mbps",
                imageRef: "Download"),
            LayoutRecord(kind: .rangeBar, flags: 6, row: 1, count: (200 << 16) | 800, text: "12°", imageRef: "21°"),
            LayoutRecord(kind: .compass, flags: 1, row: 2, count: 225, text: "SW", imageRef: "18 km/h"),
            LayoutRecord(kind: .arcGauge, flags: 3, row: 3, count: 650, text: "UV 6", imageRef: ""),
            LayoutRecord(kind: .strip, flags: 3, row: 4, count: 0, text: "Now\t19°", imageRef: "sun"),
            LayoutRecord(kind: .strip, flags: 3, row: 4, count: 1, text: "14:00\t21°", imageRef: "cloud"),
            LayoutRecord(kind: .contrast, flags: 15, row: 5, count: 2100, text: "#000000\t#FFFFFF", imageRef: "Flash"),
            LayoutRecord(kind: .imagePreview, flags: 1, row: 6, count: 0, text: "Icon", imageRef: "<svg></svg>"),
            LayoutRecord(kind: .placement, flags: (0 << 8) | 0, row: 0, count: (4 << 8) | 5, text: "", imageRef: ""),
            LayoutRecord(kind: .backdrop, flags: 1, row: 0, count: 0, text: "clear-day", imageRef: ""),
            LayoutRecord(kind: .progress, flags: 1, row: 0, count: 750, text: "Downloading", imageRef: ""),
            LayoutRecord(kind: .timeline, flags: 2, row: 7, count: 400, text: "09:00", imageRef: "17:00"),
            LayoutRecord(kind: .countdown, flags: 1, row: 8, count: 300, text: "1700000300000", imageRef: "Tea"),
            LayoutRecord(kind: .documentPage, flags: 12, row: 9, count: 3, text: "Page 3", imageRef: "/tmp/doc.pdf"),
            LayoutRecord(kind: .rowHierarchy, flags: 2, row: 10, count: 3, text: "", imageRef: ""),
        ]
        let info = BlockLayoutInfo(kind: .dashboard, columns: 6, filterTabs: true, multilineInput: true)
        let rich = PluginRichUIState(info: info, records: records)
        let visuals = rich.visuals

        #expect(!visuals.isEmpty)
        #expect(rich.info.filterTabs)
        #expect(rich.info.multilineInput)
        #expect(visuals.gaugesByRow[0]?.display == "100 Mbps")
        #expect(visuals.gaugesByRow[0]?.isSpeedMbps == true)
        #expect(visuals.gaugesByRow[0]?.angleDecideg == 1200)
        #expect(visuals.rangesByRow[1]?.startPermille == 200)
        #expect(visuals.rangesByRow[1]?.endPermille == 800)
        #expect(visuals.compassesByRow[2]?.degrees == 225)
        #expect(visuals.arcsByRow[3]?.permille == 650)
        #expect(visuals.stripsByRow[4]?.count == 2)
        #expect(visuals.contrastsByRow[5]?.formattedRatio == "21.00:1")
        #expect(visuals.contrastsByRow[5]?.passesAAANormal == true)
        #expect(visuals.imagesByRow[6]?.checkerboard == true)
        #expect(visuals.placementsByRow[0] == PluginVisualsState.Placement(x: 0, y: 0, w: 4, h: 5))
        #expect(visuals.backdrop?.name == "clear-day")
        #expect(visuals.progress?.permille == 750)
        #expect(visuals.timelinesByRow[7]?.permille == 400)
        #expect(visuals.countdownsByRow[8]?.formattedRemaining(nowEpochMs: 1_700_000_000_000) == "05:00")
        #expect(visuals.documentPagesByRow[9]?.page == 3)
        #expect(visuals.documentPagesByRow[9]?.totalPages == 12)
        #expect(visuals.hierarchyByRow[10] == PluginVisualsState.RowHierarchy(indent: 3, disclosure: 2))
    }

    @Test("Native AppKit visual primitive views configure and render without error")
    func nativeVisualViewsConfigureCleanly() {
        let gauge = PluginGaugeView(frame: NSRect(x: 0, y: 0, width: 148, height: 148))
        gauge.configure(
            PluginVisualsState.Gauge(
                display: "420 Mbps", label: "Download", permille: 720, angleDecideg: 1728, tone: 1, isSpeedMbps: true))
        #expect(gauge.accessibilityLabel() == "Download 420 Mbps")

        let range = PluginRangeBarView(frame: NSRect(x: 0, y: 0, width: 220, height: 24))
        range.configure(
            PluginVisualsState.RangeBar(
                startPermille: 250, endPermille: 800, lowLabel: "11°", highLabel: "22°", tone: 6))
        #expect(range.accessibilityLabel() == "11° to 22°")

        let compass = PluginCompassView(frame: NSRect(x: 0, y: 0, width: 76, height: 76))
        compass.configure(PluginVisualsState.Compass(degrees: 90, label: "E", sublabel: "14 km/h", tone: 1))
        #expect(compass.accessibilityLabel() == "E 90 degrees 14 km/h")

        let contrast = PluginContrastPreviewView(frame: NSRect(x: 0, y: 0, width: 240, height: 72))
        contrast.configure(
            PluginVisualsState.Contrast(
                foregroundHex: "#FFFFFF", backgroundHex: "#111827", sample: "Aa", ratioX100: 1774, passFlags: 15))
        #expect(contrast.accessibilityLabel() == "Contrast 17.74:1")

        let strip = PluginStripView(frame: NSRect(x: 0, y: 0, width: 300, height: 68))
        strip.configure([
            PluginVisualsState.StripItem(label: "Now", value: "19°", icon: "sun", tone: 3),
            PluginVisualsState.StripItem(label: "15:00", value: "20°", icon: "cloud", tone: 3),
        ])
        #expect((strip.subviews.first as? NSStackView)?.arrangedSubviews.count == 2)
    }

    @Test("Speed Test dashboard Actions (Cmd+K and footer button) opens menu instead of copying")
    func speedTestDashboardActionsOpensMenu() {
        let f = ControllerFixture()
        let gaugeLayout = BlockLayoutInfo(kind: .dashboard, columns: 6)
        let gaugeRecord = LayoutRecord(
            kind: .gauge,
            flags: 1 | (1 << 8),
            row: 1,
            count: (1800 << 16) | 720,
            text: "511.0 Mbps",
            imageRef: "Measured just now · Press Enter to re-test"
        )
        let pageHost = PluginPageHost(
            core: f.core,
            readBlockLayout: { _, _ in (gaugeLayout, [gaugeRecord]) }
        )
        pageHost.onActivateGridRow = { [weak controller = f.controller] row in
            controller?.session.select(row: row)
            controller?.updateFooter()
        }
        f.controller.pageHost = pageHost

        let speedActions: [RowAction] = [
            RowAction(
                kind: .activate, pick: .primary, shortcut: Shortcut(.enter),
                title: "Run Again", footer: "Run Again"),
            RowAction(
                kind: .activate, pick: .alternate, shortcut: Shortcut(.enter, hasPrimary: true),
                title: "Copy All Results", footer: "Copy All Results"),
            RowAction(
                kind: .activate, pick: .primary, shortcut: nil,
                title: "Copy Download Speed", footer: "", actionIndex: 2),
            RowAction(
                kind: .activate, pick: .primary, shortcut: nil,
                title: "Copy Upload Speed", footer: "", actionIndex: 3),
        ]
        let runAgainKey = "pluginrows:flash/speed-test#run-again"
        f.core.state.withLock {
            $0.itemKeys = ["pluginrows:flash/speed-test#download", runAgainKey]
            $0.rowActions[runAgainKey] = speedActions
        }

        f.controller.plugins = [
            InstalledPlugin(state: .ready, id: "flash/speed-test", name: "Speed Test")
        ]
        f.controller.show()
        f.controller.enter(.plugin("flash/speed-test"))
        let q = f.session.latestQueryNo
        f.session.deliver(
            FakeBlock(
                queryNo: q,
                blockNo: 1,
                rows: [
                    ResultRow(
                        title: "Download: 511 Mbps", subtitle: "", iconKey: "", accessory: "",
                        kind: ResultRow.pluginItemKind),
                    ResultRow(
                        title: "Run Again", subtitle: "Last run just now", iconKey: "", accessory: "",
                        kind: ResultRow.pluginItemKind),
                ]))

        #expect(f.session.selection == 1)
        #expect(f.controller.content.actionsButton.isHidden == false)
        #expect(f.core.state.withLock { $0.activations }.isEmpty)

        // Cmd+K opens the Actions popup list without activating/copying.
        #expect(f.controller.panel.perform(.actions))
        #expect(f.controller.actionsAreOpen)
        #expect(!f.controller.content.actionList.isHidden)
        #expect(
            f.controller.content.actionList.shown.map(\.name)
                == ["Run Again", "Copy All Results", "Copy Download Speed", "Copy Upload Speed"])
        #expect(f.core.state.withLock { $0.activations }.isEmpty)

        // Clicking Actions button toggles the menu cleanly without activating/copying.
        f.controller.content.actionsButton.onClick?()
        #expect(!f.controller.actionsAreOpen)
        f.controller.content.actionsButton.onClick?()
        #expect(f.controller.actionsAreOpen)
        f.controller.closeActions()
        #expect(f.core.state.withLock { $0.activations }.isEmpty)
    }

    @Test(
        "PDF Studio mounts on studio://open, filters/opens recents by keyboard, rotates, duplicates, and parses ranges")
    func pdfStudioKeyboardFirstFlow() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("flash-pdf-test-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let pdfURL = dir.appendingPathComponent("Akbank_Dekont.pdf")
        let generated = PDFDocument()
        let page = PDFPage()
        generated.insert(page, at: 0)
        #expect(generated.write(to: pdfURL))

        let studio = PdfStudioSurfaceView(frame: NSRect(x: 0, y: 0, width: 1000, height: 640))
        studio.configure(initialPath: PdfStudioSurfaceView.studioSentinelPath, queryText: "")
        studio.loadRecentPdfs(in: [("Test", dir)])
        #expect(studio.filteredRecents.count == 1)
        #expect(studio.filteredRecents[0].name == "Akbank_Dekont.pdf")

        // Keyboard filter + Enter opens the PDF directly inside PDFView without touching the mouse.
        studio.applySearchQuery("akbank")
        #expect(studio.filteredRecents.count == 1)
        #expect(studio.handleEnterKey(hasQuery: true))
        #expect(studio.document?.pageCount == 1)
        #expect(studio.sourceURL?.resolvingSymlinksInPath() == pdfURL.resolvingSymlinksInPath())

        // Keyboard tools: rotate + duplicate + page range parsing + Esc back to recents.
        #expect(studio.performStudioAction(id: "rotate-cw"))
        #expect(studio.document?.page(at: 0)?.rotation == 90)
        #expect(studio.performStudioAction(id: "duplicate"))
        #expect(studio.document?.pageCount == 2)
        #expect(PdfStudioSurfaceView.parsePageIndices("1-2", pageCount: 2) == [0, 1])
        #expect(PdfStudioSurfaceView.parsePageIndices("odd", pageCount: 4) == [0, 2])
        #expect(PdfStudioSurfaceView.parsePageIndices("even", pageCount: 4) == [1, 3])
        #expect(studio.studioActions().contains(where: { $0.id == "export-png" }))
        #expect(studio.handleEscapeKey(hasQuery: false))
        #expect(studio.document == nil)
    }

    @Test("Mini Browser address normalization maps domains to HTTPS and queries to Google search")
    func webPanelAddressNormalization() {
        #expect(WebPanelController.normalizeAddressInput("haremaltin.com") == "https://haremaltin.com")
        #expect(WebPanelController.normalizeAddressInput("https://apple.com") == "https://apple.com")
        #expect(WebPanelController.normalizeAddressInput("localhost:3000") == "http://localhost:3000")
        #expect(
            WebPanelController.normalizeAddressInput("gram altın fiyatı").hasPrefix(
                "https://www.google.com/search?q="))
        #expect(WebPanelController.normalizeAddressInput("   ") == "")
    }

    @Test("RichUIHost and PageHost mount cleanly without Auto Layout cycles across window resizes")
    func richUIHostAndConnectSurfaceLayoutWithoutCycles() {
        let content = PanelContentView()
        content.frame = NSRect(x: 0, y: 0, width: 750, height: 480)
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 750, height: 480),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.contentView = content

        let richHost = PluginRichOverlayController()
        let splitState = PluginRichUIState(
            info: BlockLayoutInfo(kind: .list, columns: 0, splitView: true, hasFilter: true, filterTabs: true),
            records: [
                LayoutRecord(kind: .filterOption, flags: 1, row: 0, count: 0, text: "All", imageRef: "all"),
                LayoutRecord(kind: .filterOption, flags: 0, row: 0, count: 0, text: "Docs", imageRef: "docs"),
            ]
        )
        richHost.apply(state: splitState, rowCount: 3, in: content)

        // Rapidly resize across base, studio, and browser sizes (the exact sequence that previously
        // triggered an infinite _postWindowNeedsLayout loop when anchored to manually-framed scroll).
        for size in [
            NSSize(width: 960, height: 640), NSSize(width: 1120, height: 760), NSSize(width: 750, height: 480),
        ] {
            window.setContentSize(size)
            content.frame = NSRect(origin: .zero, size: size)
            content.layoutSubtreeIfNeeded()
        }

        // Verify zero explicit Auto Layout constraints on content.body reference manually-framed
        // scroll/footer/fieldSeparator (AppKit's own NSAutoresizingMaskLayoutConstraint is expected).
        let manualViews: Set<ObjectIdentifier> = [
            ObjectIdentifier(content.scroll),
            ObjectIdentifier(content.footer),
            ObjectIdentifier(content.fieldSeparator),
        ]
        for constraint in content.body.constraints where type(of: constraint) == NSLayoutConstraint.self {
            if let first = constraint.firstItem as? NSView {
                #expect(!manualViews.contains(ObjectIdentifier(first)))
            }
            if let second = constraint.secondItem as? NSView {
                #expect(!manualViews.contains(ObjectIdentifier(second)))
            }
        }
        richHost.clear()

        // Verify PluginConnectSurfaceView mounts, lays out, and configures cleanly.
        let connect = PluginConnectSurfaceView()
        connect.configure(pluginName: "Notion")
        connect.translatesAutoresizingMaskIntoConstraints = false
        content.body.addSubview(connect)
        NSLayoutConstraint.activate([
            connect.leadingAnchor.constraint(equalTo: content.body.leadingAnchor),
            connect.trailingAnchor.constraint(equalTo: content.body.trailingAnchor),
            connect.topAnchor.constraint(equalTo: content.body.topAnchor, constant: PanelMetrics.listTop),
            connect.bottomAnchor.constraint(equalTo: content.body.bottomAnchor, constant: -PanelMetrics.footerHeight),
        ])
        content.layoutSubtreeIfNeeded()
        connect.tokenField.stringValue = "ntn_test_token_123"
        connect.showStatus("Connecting…")
        connect.removeFromSuperview()
    }
}
