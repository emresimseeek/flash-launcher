import FlashCore
import FlashKit
import Foundation
import Testing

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
}
