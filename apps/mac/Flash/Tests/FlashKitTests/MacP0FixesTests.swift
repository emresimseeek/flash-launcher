import AppKit
import FlashCore
import SwiftUI
import Testing

@testable import FlashKit

@MainActor
private struct MacP0Fixture {
    let core = FakeCore()
    let performer = FakePerformer()
    let runner = FakeRunner()
    let paster = FakePaster()
    let pasteboard = FakePasteboard()
    let scheduler = ManualScheduler()
    let log = RecordingLogSink()
    let session: SearchSession
    let controller: LauncherController
    let executor: ActionExecutor

    init() {
        session = SearchSession(core: core, performer: performer, scheduler: scheduler, log: log)
        controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler,
                notificationCenter: NotificationCenter())
        )
        executor = ActionExecutor(
            performer: performer, runner: runner, paster: paster, pasteboard: pasteboard, log: log)
        controller.executor = executor
        controller.core = core
    }
}

@MainActor
struct MacP0FixesTests {
    @Test func hostedDashboardHidesResultsScrollAndRestoresOnDismiss() {
        let core = FakeCore()
        let content = PanelContentView(appIcon: { nil })
        content.show(.list)
        #expect(!content.showsHostedPage)

        let info = BlockLayoutInfo(kind: .dashboard, columns: 3)
        let records = [
            LayoutRecord(kind: .hero, flags: 0, row: 0, count: 0, text: "", imageRef: ""),
            LayoutRecord(kind: .metric, flags: 1, row: 0, count: 500, text: "531 Mbps", imageRef: ""),
            LayoutRecord(kind: .metric, flags: 2, row: 1, count: 400, text: "338 Mbps", imageRef: ""),
        ]
        let host = PluginPageHost(core: core, readBlockLayout: { _, _ in (info, records) })
        host.applyBlockLayout(
            plugin: "flash/speed-test",
            queryNo: 1,
            blockNo: 1,
            rowCount: 2,
            titleAt: { $0 == 0 ? "Download: 531 Mbps" : "Upload: 338 Mbps" },
            in: content
        )
        #expect(content.showsHostedPage)

        host.dismissOverlay()
        #expect(!content.showsHostedPage)
    }

    @Test func overlaySuspensionHidesRichSplitDetailForWebPanel() {
        let core = FakeCore()
        let content = PanelContentView(appIcon: { nil })
        content.show(.list)

        let info = BlockLayoutInfo(kind: .list, splitView: true)
        let host = PluginPageHost(core: core, readBlockLayout: { _, _ in (info, []) })
        host.applyBlockLayout(
            plugin: "flash/web-search",
            queryNo: 1,
            blockNo: 1,
            rowCount: 1,
            titleAt: { _ in "Search Google" },
            in: content
        )
        host.richUI.showSplitDetail(
            runs: [DocRun(block: .paragraph, level: 0, blockNo: 1, style: [], number: 0, text: "Detail", target: "")],
            in: content
        )
        let split = content.subviews.flatMap(\.subviews).first {
            $0.accessibilityIdentifier() == "flash.plugin.splitDetail"
        }
        #expect(split != nil)
        #expect(split?.isHidden == false)

        host.setOverlaySuspended(true)
        #expect(split?.isHidden == true)

        host.setOverlaySuspended(false)
        #expect(split?.isHidden == false)
    }

    @Test func workspacesScopeIsWiredInLauncherController() {
        let fix = MacP0Fixture()
        #expect(fix.controller.enterScope(named: "workspaces"))
        #expect(fix.session.scope == .workspaces)
    }

    @Test func storeScopeKeepsMarketplaceVisibleEvenWithStaleStatusLine() {
        let fix = MacP0Fixture()
        fix.controller.statusLine = "Sleep failed"
        #expect(fix.controller.enterScope(named: "store"))
        #expect(fix.controller.content.content == .list)
        #expect(fix.controller.content.showsStoreMarketplace)
    }

    @Test func storeMarketplaceHostViewSizesHostingChildOnLayout() {
        let host = StoreMarketplaceHostView(frame: .zero)
        host.isHidden = false
        host.frame = NSRect(x: 0, y: 0, width: 700, height: 420)
        host.layout()
        #expect(host.subviews.first?.frame.size == NSSize(width: 700, height: 420))
    }

    @Test func pluginCopyTextKeepsLauncherOpenAndShowsToast() {
        let fix = MacP0Fixture()
        fix.controller.enterPluginScope("flash/google-translate")
        #expect(fix.controller.isShown)

        fix.controller.session(fix.session, perform: .copyText("{\"ok\":true}"), row: nil)
        #expect(fix.controller.isShown)
        #expect(fix.pasteboard.copies == ["{\"ok\":true}"])
        #expect(fix.controller.richUI.lastToast?.title == "Copied to clipboard")
        #expect(fix.controller.richUI.lastToast?.isHud == false)
    }

    @Test func dashboardHeroStripsDuplicateMetricSuffixFromTitle() {
        let item = PluginDashboardItem(
            rowIndex: 0,
            title: "Download: 531 Mbps",
            isHero: true,
            metric: PluginRichUIState.Metric(value: "531 Mbps", tone: 2, progressPermille: 800)
        )
        let banner = PluginHeroBannerView(frame: NSRect(x: 0, y: 0, width: 600, height: 112))
        banner.configure(item: item, selected: false)
        let texts = collectTextFields(in: banner).map(\.stringValue)
        #expect(texts.contains("Download"))
        #expect(texts.contains("531 Mbps"))
        #expect(!texts.contains("Download: 531 Mbps"))
    }

    @Test func narrowDocumentPaneStacksMetadataBelowBody() {
        let pane = DocumentPane(frame: NSRect(x: 0, y: 0, width: 320, height: 300))
        pane.show(runs: [
            DocRun(block: .paragraph, level: 0, blockNo: 1, style: [], number: 0, text: "Body", target: ""),
            DocRun(block: .meta, level: 0, blockNo: 2, style: [.metaLabel], number: 0, text: "Ratio", target: ""),
            DocRun(block: .meta, level: 0, blockNo: 2, style: [], number: 0, text: "18.58:1", target: ""),
        ])
        pane.layout()
        let scrolls = pane.subviews.compactMap { $0 as? NSScrollView }
        #expect(scrolls.count == 2)
        #expect(scrolls[0].frame.width == 320)
        #expect(scrolls[1].frame.width == 320)
    }

    @Test func hiddenToolStatusRoutesToHudAndNeverPollutesLauncher() {
        let fix = MacP0Fixture()
        fix.controller.richUI.headlessHUD = true
        fix.controller.hide(.escape)
        #expect(!fix.controller.isShown)

        fix.controller.showTransientMessage("Saved to Flash Notes")
        #expect(fix.controller.transientMessage == nil)
        #expect(fix.controller.richUI.lastHUD?.title == "Saved to Flash Notes")
        #expect(fix.controller.richUI.lastHUD?.isHud == true)

        fix.controller.show()
        #expect(fix.controller.isShown)
        #expect(fix.controller.transientMessage == nil)

        fix.controller.showTransientMessage("No QR code found")
        #expect(fix.controller.transientMessage == "No QR code found")
        fix.controller.hide(.escape)
        fix.controller.show()
        #expect(fix.controller.transientMessage == nil)
    }

    private func collectTextFields(in view: NSView) -> [NSTextField] {
        var out: [NSTextField] = []
        if let tf = view as? NSTextField {
            out.append(tf)
        }
        for sub in view.subviews {
            out.append(contentsOf: collectTextFields(in: sub))
        }
        return out
    }
}
