import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@Suite("Store Marketplace UI & Notifier")
@MainActor
struct StoreMarketplaceTests {
    @Test("StoreMarketplaceModel filters by category pills and selects spotlight")
    func categoryFilteringAndSpotlight() {
        let model = StoreMarketplaceModel()
        let projects = StoreCardItem(
            id: "store:native.projects",
            rowIndex: 0,
            title: "Editor Projects",
            subtitle: "Search recent projects",
            iconKey: "storeicon:native.projects",
            accessory: ""
        )
        let github = StoreCardItem(
            id: "store:flash/github",
            rowIndex: 1,
            title: "GitHub",
            subtitle: "Search PRs and issues",
            iconKey: "storeicon:default",
            accessory: "Installed"
        )
        model.update(items: [projects, github], query: "")

        #expect(model.spotlightItem?.id == projects.id)
        #expect(model.filteredItems.count == 2)

        model.selectedCategory = .native
        #expect(model.filteredItems.map(\.id) == [projects.id])
        #expect(model.spotlightItem == nil)

        model.selectedCategory = .installed
        #expect(model.filteredItems.map(\.id) == [github.id])

        model.selectedCategory = .developer
        #expect(model.filteredItems.map(\.id) == [github.id])
    }

    @Test("StoreMarketplaceModel opens and closes detail drawer with core lines")
    func drawerOpenAndClose() {
        let model = StoreMarketplaceModel()
        let item = StoreCardItem(
            id: "store:native.projects",
            rowIndex: 0,
            title: "Editor Projects",
            subtitle: "Recent workspaces",
            iconKey: "storeicon:native.projects",
            accessory: ""
        )
        model.onRequestDetail = { _ in
            [
                StoreDetailLine(kind: .title, text: "Editor Projects"),
                StoreDetailLine(kind: .byline, text: "Built into Flash"),
            ]
        }
        model.update(items: [item], query: "")
        model.openDrawer(for: item)
        #expect(model.drawerItem?.id == item.id)
        #expect(model.drawerLines.count == 2)
        #expect(model.drawerLines[0].text == "Editor Projects")

        model.closeDrawer()
        #expect(model.drawerItem == nil)
        #expect(model.drawerLines.isEmpty)
    }

    @Test("StoreMarketplaceModel arrow and jump navigation moves selection and tracks open drawer")
    func keyboardNavigationAndDrawerSync() {
        let model = StoreMarketplaceModel()
        let first = StoreCardItem(
            id: "store:flash/github", rowIndex: 0, title: "GitHub", subtitle: "PRs",
            iconKey: "storeicon:plugin", accessory: "")
        let second = StoreCardItem(
            id: "store:flash/linear", rowIndex: 1, title: "Linear", subtitle: "Issues",
            iconKey: "storeicon:plugin", accessory: "")
        let third = StoreCardItem(
            id: "store:flash/figma", rowIndex: 2, title: "Figma", subtitle: "Design",
            iconKey: "storeicon:plugin", accessory: "")
        model.onRequestDetail = { item in
            [StoreDetailLine(kind: .title, text: item.title)]
        }
        model.update(items: [first, second, third], query: "")
        #expect(model.selectedIndex == 0)
        #expect(model.moveSelection(by: 1)?.id == second.id)
        #expect(model.selectedIndex == 1)
        #expect(model.moveSelection(by: 1)?.id == third.id)
        #expect(model.moveSelection(by: 1)?.id == third.id)
        #expect(model.selectedIndex == 2)
        #expect(model.moveSelection(by: -1)?.id == second.id)
        #expect(model.jumpSelection(to: 0)?.id == first.id)

        model.openDrawer(for: first)
        #expect(model.drawerItem?.id == first.id)
        _ = model.moveSelection(by: 1)
        #expect(model.drawerItem?.id == second.id)
        #expect(model.drawerLines.first?.text == "Linear")
    }

    @Test("RecordingNotifier records immediate store revoke notification")
    func recordingNotifierStoreNotice() throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "flash-store-notify-\(UUID().uuidString).log")
        defer { try? FileManager.default.removeItem(at: file) }
        let probe = TimingProbe(file: file)
        let notifier = RecordingNotifier(probe: probe)
        notifier.notifyNow(identifier: "flash.store.1", title: "Flash turned off Foo", body: "Removed for safety.")
        notifier.requestStoreAuthorizationIfNeeded()
        probe.flush()
        let text = try String(contentsOf: file, encoding: .utf8)
        #expect(text.contains("notify now kind=store"))
        #expect(text.contains("notify auth kind=store"))
    }

    @Test("Store Source scope shows loading, renders files and updates pane on move")
    func storeSourceScopeShowsFilesAndUpdatesPaneOnSelectionMove() {
        let core = FakeCore()
        core.itemKeys = ["store:file:0", "store:file:1"]
        core.storeDetailsByKey = [
            "store:file:0": [StoreDetailLine(kind: .code, text: "{\"id\": \"flash/demo\"}")],
            "store:file:1": [StoreDetailLine(kind: .code, text: "export default function main() {}")],
        ]
        let log = RecordingLogSink()
        let scheduler = ManualScheduler()
        let session = SearchSession(core: core, performer: FakePerformer(), scheduler: scheduler, log: log)
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler
            )
        )
        controller.core = core
        controller.show()
        controller.enter(.storeSource("flash/demo"))

        #expect(controller.content.showsStoreSource)
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == "Loading source\u{2026}")

        let q = session.latestQueryNo
        session.deliver(FakeBlock(queryNo: q, blockNo: 1, titles: ["plugin.json", "index.ts"]))

        #expect(controller.content.content == .list)
        #expect(!controller.content.storeSourcePane.isHidden)
        #expect(controller.content.storeSourcePane.displayedText.contains("\"flash/demo\""))

        _ = session.moveSelection(by: 1)
        #expect(controller.content.storeSourcePane.displayedText.contains("export default function main"))
    }

    @Test("StoreMarketplaceModel resolves all 22 bundled official flash/* plugin icons")
    func bundledOfficialPluginIconsAllLoad() {
        let slugs = [
            "cloudflare", "color-palette", "figma", "github", "google-translate",
            "hacker-news", "iconify", "jira", "linear", "mdn-devdocs",
            "music", "notion", "npm-crates", "pdf-tools", "slack",
            "speed-test", "supabase", "symbols", "tailscale", "vercel",
            "web-search", "youtube",
        ]
        let model = StoreMarketplaceModel(nativeAppIconLoader: { _ in nil })
        for (idx, slug) in slugs.enumerated() {
            let item = StoreCardItem(
                id: "store:flash/\(slug)",
                rowIndex: idx,
                title: slug,
                subtitle: "Official plugin",
                iconKey: "storeicon:default",
                accessory: ""
            )
            let image = model.iconImage(for: item)
            #expect(image != nil, "Missing bundled Store icon for flash/\(slug)")
            if let image {
                #expect(image.size.width > 0 && image.size.height > 0)
            }
        }
    }

    @Test("StoreMarketplaceModel resolves storeicon:path:, native app fallback, and NSCache identity")
    func iconResolutionPriorityAndCaching() throws {
        // Create a temporary PNG on disk using one of the bundled icons.
        let sampleImage = try #require(StoreMarketplaceModel.bundledOfficialIconImage(for: "store:flash/github"))
        let tiff = try #require(sampleImage.tiffRepresentation)
        let rep = try #require(NSBitmapImageRep(data: tiff))
        let png = try #require(rep.representation(using: .png, properties: [:]))
        let tempURL = FileManager.default.temporaryDirectory
            .appending(path: "flash-store-icon-test-\(UUID().uuidString).png")
        try png.write(to: tempURL)
        defer { try? FileManager.default.removeItem(at: tempURL) }

        var nativeLookups = 0
        let sentinelNative = NSImage(size: NSSize(width: 32, height: 32))
        let model = StoreMarketplaceModel(nativeAppIconLoader: { iconKey in
            nativeLookups += 1
            return iconKey == "storeicon:native.obsidian" ? sentinelNative : nil
        })

        // 1. storeicon:path: loads from disk and caches in NSCache (still returns same object after file removal).
        let diskItem = StoreCardItem(
            id: "store:community/custom",
            rowIndex: 0,
            title: "Custom",
            subtitle: "Community",
            iconKey: "storeicon:path:\(tempURL.path)",
            accessory: ""
        )
        let firstDisk = try #require(model.iconImage(for: diskItem))
        try FileManager.default.removeItem(at: tempURL)
        let secondDisk = try #require(model.iconImage(for: diskItem))
        #expect(firstDisk === secondDisk)
        #expect(nativeLookups == 0)

        // 2. Native integration resolves via nativeAppIconLoader and caches without repeated lookups.
        let obsidianItem = StoreCardItem(
            id: "store:native.obsidian",
            rowIndex: 1,
            title: "Obsidian",
            subtitle: "Vault notes",
            iconKey: "storeicon:native.obsidian",
            accessory: ""
        )
        let firstNative = try #require(model.iconImage(for: obsidianItem))
        let secondNative = try #require(model.iconImage(for: obsidianItem))
        #expect(firstNative === sentinelNative)
        #expect(secondNative === sentinelNative)
        #expect(nativeLookups == 1)

        // 3. Unknown community plugin with storeicon:default falls back to nil (squircle symbol).
        let fallbackItem = StoreCardItem(
            id: "store:community/no-icon",
            rowIndex: 2,
            title: "No Icon",
            subtitle: "Fallback",
            iconKey: "storeicon:default",
            accessory: ""
        )
        #expect(model.iconImage(for: fallbackItem) == nil)
        #expect(model.iconImage(for: fallbackItem) == nil)
        #expect(nativeLookups == 2)

        // 4. Native bundle ID mapping covers all expected macOS integrations.
        #expect(StoreMarketplaceModel.nativeAppBundleIdentifiers(for: "storeicon:native.obsidian") == ["md.obsidian"])
        #expect(
            StoreMarketplaceModel.nativeAppBundleIdentifiers(for: "storeicon:native.onepassword")
                == ["com.1password.1password", "com.agilebits.onepassword7"]
        )
        #expect(
            StoreMarketplaceModel.nativeAppBundleIdentifiers(for: "storeicon:native.bitwarden")
                == ["com.bitwarden.desktop"]
        )
        #expect(
            StoreMarketplaceModel.nativeAppBundleIdentifiers(for: "storeicon:native.apple_notes")
                == ["com.apple.Notes"]
        )
        #expect(
            StoreMarketplaceModel.nativeAppBundleIdentifiers(for: "storeicon:native.calendar")
                == ["com.apple.iCal"]
        )
        #expect(
            StoreMarketplaceModel.nativeAppBundleIdentifiers(for: "storeicon:native.reminders")
                == ["com.apple.reminders"]
        )
        #expect(
            StoreMarketplaceModel.nativeAppBundleIdentifiers(for: "storeicon:native.contacts")
                == ["com.apple.AddressBook"]
        )
    }

    @Test("Store bottom clearance tokens exceed floating footer HUD and fade scrim")
    func storeBottomClearanceExceedsHud() {
        #expect(StitchStoreMetrics.listBottomClearance > PanelChromeMetrics.floatingFooterHeight)
        #expect(StitchStoreMetrics.listBottomClearance > PanelChromeMetrics.bottomScrimHeight)
        #expect(StitchStoreMetrics.drawerBottomClearance > PanelChromeMetrics.floatingFooterHeight)
        #expect(StitchStoreMetrics.drawerBottomClearance > PanelChromeMetrics.bottomScrimHeight)
    }
}
