import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@Suite("Plugin Rich UI (M6a)")
@MainActor
struct PluginRichUIMacTests {
    @Test func richUIStateParsesAllLayoutRecordKinds() {
        let info = BlockLayoutInfo(
            kind: .list, columns: 0, aspectW: 0, aspectH: 0, fitFill: false,
            splitView: true, hasMore: true, hasFilter: true, hasEmptyView: true, dynamicPage: true)
        let records: [LayoutRecord] = [
            LayoutRecord(kind: .section, flags: 0, row: 0, count: 2, text: "Pinned", imageRef: ""),
            LayoutRecord(kind: .section, flags: 0, row: 2, count: 1, text: "Other", imageRef: ""),
            LayoutRecord(kind: .filterPlaceholder, flags: 0, row: 0, count: 0, text: "Status", imageRef: ""),
            LayoutRecord(kind: .filterOption, flags: 1, row: 0, count: 0, text: "Open", imageRef: "open"),
            LayoutRecord(kind: .filterOption, flags: 0, row: 0, count: 0, text: "Closed", imageRef: "closed"),
            LayoutRecord(
                kind: .emptyState, flags: 0, row: 0, count: 0, text: "Nothing\nTry another filter", imageRef: "check"),
            LayoutRecord(kind: .badge, flags: 2, row: 0, count: 0, text: "Live", imageRef: "bolt"),
            LayoutRecord(kind: .rowIcon, flags: 0, row: 0, count: 0, text: "code", imageRef: ""),
            LayoutRecord(kind: .paginationCursor, flags: 0, row: 0, count: 0, text: "cursor-2", imageRef: ""),
        ]
        let state = PluginRichUIState(info: info, records: records)
        #expect(state.info.splitView)
        #expect(state.info.hasMore)
        #expect(state.info.hasFilter)
        #expect(state.info.hasEmptyView)
        #expect(state.info.dynamicPage)
        #expect(state.sections.count == 2)
        #expect(state.sections[0].title == "Pinned")
        #expect(state.filterPlaceholder == "Status")
        #expect(state.filterOptions.count == 2)
        #expect(state.filterOptions[0].selected)
        #expect(state.emptyState?.title == "Nothing")
        #expect(state.emptyState?.description == "Try another filter")
        #expect(state.emptyState?.icon == "check")
        #expect(state.badgesByRow[0]?.first?.text == "Live")
        #expect(state.iconsByRow[0] == "code")
        #expect(state.paginationCursor == "cursor-2")
    }

    @Test func homeLayoutGroupsPluginSections() {
        let layout = HomeLayout(
            rowCount: 3,
            pluginSections: [(0, 2, "Pinned"), (2, 1, "Recent")],
            fallbackHeader: "Demo"
        )
        #expect(layout.lines == [.header("Pinned"), .row(0), .row(1), .header("Recent"), .row(2)])
    }

    @Test func formModelSupportsPasswordAndFilePickerFields() {
        let records: [FormRecord] = [
            FormRecord(
                kind: .field, fieldKind: .password, flags: 1, fieldNo: 0, limit: 128,
                id: "token", title: "API Token", value: "", hint: "Enter token"),
            FormRecord(
                kind: .field, fieldKind: .filePicker, flags: 16 | 64, fieldNo: 1, limit: 4,
                id: "files", title: "Files", value: "", hint: ""),
        ]
        let model = PluginFormModel(records: records)
        #expect(model.fields.count == 2)
        #expect(model.fields[0].kind == .password)
        #expect(model.fields[1].kind == .filePicker)
        #expect(model.fields[1].allowMultiple)
        #expect(model.fields[1].canChooseFiles)
        #expect(!model.fields[1].canChooseDirectories)

        model.textValues[0] = "s3cr3t"
        model.attachmentPaths[1] = ["/tmp/a.txt", "/tmp/b.txt"]
        let encoded = model.encodeValues()
        #expect(encoded["token"] == "s3cr3t")
        #expect(encoded["files"] == "/tmp/a.txt\n/tmp/b.txt")
    }

    @Test func shortcutTextRendersRichShortcutKeys() {
        #expect(ShortcutText.render(Shortcut(.tab, hasPrimary: true)) == "⌘⇥")
        #expect(ShortcutText.render(Shortcut(.space, hasAlt: true)) == "⌥␣")
        #expect(ShortcutText.render(Shortcut(.digit(7), hasPrimary: true, hasShift: true)) == "⌘⇧7")
        #expect(ShortcutText.render(Shortcut(.function(5))) == "F5")
    }

    @Test func sessionScopePluginPageExposesPluginIDAndAllowsEmptyQuery() {
        let scope = SessionScope.pluginPage("acme/rich")
        #expect(scope.plugin == "acme/rich")
        #expect(scope.allowsEmptyQuery)
    }

    @Test func toastUpdatesInPlaceAndHudWorksWhileLauncherHidden() {
        let banner = PluginToastBannerView(frame: .zero)
        let t1 = PluginToastEvent(
            plugin: "acme/rich", id: "job-1", style: .animated, isHud: false,
            title: "Syncing", message: "Step 1")
        banner.show(t1)
        #expect(!banner.isHidden)
        #expect(banner.currentToast?.style == .animated)

        let t2 = PluginToastEvent(
            plugin: "acme/rich", id: "job-1", style: .success, isHud: false,
            title: "Synced", message: "Done")
        banner.show(t2)
        #expect(banner.currentToast?.title == "Synced")
        #expect(banner.currentToast?.style == .success)

        let scheduler = ManualScheduler()
        let hud = PluginHUDPresenter(scheduler: scheduler, headless: true)
        let h = PluginToastEvent(
            plugin: "acme/rich", id: "", style: .success, isHud: true,
            title: "Copied!", icon: "check")
        hud.show(h)
        #expect(hud.activeHUD?.title == "Copied!")
        scheduler.advance(by: RichUIMetrics.hudDismissDelay)
        #expect(hud.activeHUD == nil)
    }

    @Test func api113RichUIStateParsesHeroMetricAndSparklineAndMountsHeroBanner() {
        let info = BlockLayoutInfo(kind: .list)
        let records: [LayoutRecord] = [
            LayoutRecord(kind: .hero, flags: 0, row: 0, count: 0, text: "", imageRef: ""),
            LayoutRecord(kind: .metric, flags: 1, row: 0, count: 751, text: "412.6 Mbps", imageRef: ""),
            LayoutRecord(kind: .sparkline, flags: 1, row: 0, count: 3, text: "0,500,1000", imageRef: ""),
            LayoutRecord(kind: .rowIcon, flags: 0, row: 0, count: 0, text: "", imageRef: "bolt"),
        ]
        let state = PluginRichUIState(info: info, records: records)
        #expect(state.heroRow == 0)
        #expect(state.hasRichChrome)
        #expect(state.metricsByRow[0]?.value == "412.6 Mbps")
        #expect(state.metricsByRow[0]?.tone == 1)
        #expect(state.metricsByRow[0]?.progressPermille == 750)
        #expect(state.sparklinesByRow[0]?.values == [0, 500, 1000])
        #expect(state.iconsByRow[0] == "bolt")

        let content = PanelContentView()
        let overlay = PluginRichOverlayController()
        let heroItem = PluginDashboardItem(
            rowIndex: 0,
            title: "Download",
            subtitle: "Measured just now",
            isHero: true,
            metric: state.metricsByRow[0],
            sparkline: state.sparklinesByRow[0],
            icon: "bolt"
        )
        overlay.apply(state: state, rowCount: 4, heroItem: heroItem, in: content)
        #expect(overlay.hasHeroBanner)
        #expect(content.scroll.contentInsets.top > 0)

        overlay.clear()
        #expect(!overlay.hasHeroBanner)
        #expect(content.scroll.contentInsets.top == 0)
    }
}
