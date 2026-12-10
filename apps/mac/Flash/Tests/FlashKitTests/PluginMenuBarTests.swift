import AppKit
import FlashCore
import FlashKit
import Foundation
import Testing

@MainActor
private final class FakeStatusItem: StatusItemHandle {
    var title: String = ""
    var image: NSImage?
    var menu: NSMenu?
    var toolTip: String?
    var autosaveName: String?
}

@MainActor
private final class FakeStatusBar: StatusBarAccess {
    var created: [FakeStatusItem] = []
    var removedCount = 0

    func makeItem() -> any StatusItemHandle {
        let item = FakeStatusItem()
        created.append(item)
        return item
    }

    func removeItem(_ item: any StatusItemHandle) {
        removedCount += 1
    }
}

private final class FakePluginMenuCore: PluginMenuCore, @unchecked Sendable {
    var installed: [InstalledPlugin] = []
    var menus: [String: [PluginMenuItem]] = [:]
    var menuFetchCount = 0
    var openedPlugins: [String] = []
    var activated: [(plugin: String, snapshot: UInt32, index: UInt32)] = []
    var nextAction: FlashAction = .copyText("copied")

    func plugins() throws(FlashError) -> [InstalledPlugin] {
        installed
    }

    func pluginMenu(plugin: String) throws(FlashError) -> [PluginMenuItem] {
        menuFetchCount += 1
        return menus[plugin] ?? []
    }

    func activatePluginMenuItem(plugin: String, snapshot: UInt32, index: UInt32) throws(FlashError)
        -> FlashAction
    {
        activated.append((plugin, snapshot, index))
        return nextAction
    }

    func pluginMenuOpened(plugin: String) throws(FlashError) {
        openedPlugins.append(plugin)
    }
}

@Suite("PluginMenuBar")
@MainActor
struct PluginMenuBarTests {
    @Test func noPluginItemCreatesNoStatusItem() {
        let bar = FakeStatusBar()
        let host = StatusItemHost(bar: bar)
        let core = FakePluginMenuCore()
        core.installed = [
            InstalledPlugin(state: .ready, hasMenuBar: true, menuBarOn: false, id: "you/off", name: "Off")
        ]
        let controller = PluginMenuBarController(core: core, statusHost: host)
        controller.reconcileAll()

        #expect(bar.created.isEmpty)
        #expect(core.menuFetchCount == 0)
    }

    @Test func autosaveNameIsSetForEveryKey() {
        let bar = FakeStatusBar()
        let host = StatusItemHost(bar: bar)
        let menu = NSMenu()
        host.show(key: "timers", title: "1:00", image: nil, menu: menu)
        host.show(key: "plugin:you/gh", title: "3", image: nil, toolTip: "3 reviews", menu: menu)

        #expect(bar.created.count == 2)
        #expect(bar.created[0].autosaveName == "flash.timers")
        #expect(bar.created[1].autosaveName == "flash.plugin:you/gh")
        #expect(bar.created[1].toolTip == "3 reviews")
    }

    @Test func menuIsBuiltFromRecordsWithSectionsSubmenusSubtitlesAndStates() {
        let bar = FakeStatusBar()
        let host = StatusItemHost(bar: bar)
        let core = FakePluginMenuCore()
        let controller = PluginMenuBarController(core: core, statusHost: host)

        let records: [PluginMenuItem] = [
            PluginMenuItem(kind: .head, snapshot: 2, title: "3", subtitle: "Three reviews"),
            PluginMenuItem(kind: .section, snapshot: 2, title: "Review requested"),
            PluginMenuItem(
                kind: .item, isChecked: true, snapshot: 2, title: "PR #1", subtitle: "Fix bug"),
            PluginMenuItem(kind: .item, isDisabled: true, snapshot: 2, title: "Read only"),
            PluginMenuItem(kind: .separator, snapshot: 2),
            PluginMenuItem(kind: .submenu, snapshot: 2, title: "More"),
            PluginMenuItem(kind: .item, depth: 1, snapshot: 2, title: "Child"),
        ]

        let menu = controller.buildMenu(pluginId: "you/gh", records: records)
        #expect(menu.autoenablesItems == false)
        #expect(menu.items.count == 5)
        #expect(menu.items[0].isSectionHeader)
        #expect(menu.items[1].title == "PR #1")
        #expect(menu.items[1].subtitle == "Fix bug")
        #expect(menu.items[1].state == .on)
        #expect(menu.items[1].isEnabled == true)
        #expect(menu.items[2].isEnabled == false)
        #expect(menu.items[3].isSeparatorItem)
        #expect(menu.items[4].submenu?.items.count == 1)
        #expect(menu.items[4].submenu?.items[0].title == "Child")
    }

    @Test func menuWillOpenCallsCoreOnceAndChangesNothing() {
        let bar = FakeStatusBar()
        let host = StatusItemHost(bar: bar)
        let core = FakePluginMenuCore()
        core.installed = [
            InstalledPlugin(state: .ready, hasMenuBar: true, menuBarOn: true, id: "you/gh", name: "GH")
        ]
        core.menus["you/gh"] = [
            PluginMenuItem(kind: .head, snapshot: 1, title: "2"),
            PluginMenuItem(kind: .item, snapshot: 1, title: "Open"),
        ]
        let controller = PluginMenuBarController(core: core, statusHost: host)
        controller.reconcileAll()

        guard let menu = bar.created.first?.menu else {
            Issue.record("expected status item menu")
            return
        }
        let beforeCount = menu.items.count
        controller.menuWillOpen(menu)
        #expect(core.openedPlugins == ["you/gh"])
        #expect(menu.items.count == beforeCount)
    }

    @Test func menuItemsActivateThroughCallback() async {
        let bar = FakeStatusBar()
        let host = StatusItemHost(bar: bar)
        let core = FakePluginMenuCore()
        core.nextAction = .copyText("hello")
        let controller = PluginMenuBarController(core: core, statusHost: host)
        var performed: [FlashAction] = []
        await withCheckedContinuation { done in
            controller.onAction = {
                performed.append($0)
                done.resume()
            }
            let records: [PluginMenuItem] = [
                PluginMenuItem(kind: .head, snapshot: 4, title: "1"),
                PluginMenuItem(kind: .item, snapshot: 4, title: "Copy"),
            ]
            let menu = controller.buildMenu(pluginId: "you/gh", records: records)
            let item = menu.items[0]
            _ = item.target?.perform(item.action, with: item)
        }

        #expect(core.activated.count == 1)
        #expect(core.activated[0].plugin == "you/gh")
        #expect(core.activated[0].snapshot == 4)
        #expect(core.activated[0].index == 1)
        #expect(performed == [.copyText("hello")])
    }

    @Test func rebuildingAndHidingMenusEvictsOldMenuOwners() {
        let bar = FakeStatusBar()
        let host = StatusItemHost(bar: bar)
        let core = FakePluginMenuCore()
        core.installed = [
            InstalledPlugin(state: .ready, hasMenuBar: true, menuBarOn: true, id: "you/gh", name: "GH")
        ]
        core.menus["you/gh"] = [
            PluginMenuItem(kind: .head, snapshot: 1, title: "1"),
            PluginMenuItem(kind: .item, snapshot: 1, title: "A"),
        ]
        let controller = PluginMenuBarController(core: core, statusHost: host)
        controller.reconcileAll()
        #expect(controller.trackedMenuOwnerCount == 1)

        // Rebuilding the same plugin's menu evicts the prior ObjectIdentifier.
        core.menus["you/gh"] = [
            PluginMenuItem(kind: .head, snapshot: 2, title: "2"),
            PluginMenuItem(kind: .item, snapshot: 2, title: "B"),
        ]
        controller.reconcile(pluginId: "you/gh")
        #expect(controller.trackedMenuOwnerCount == 1)

        // Hiding the menu evicts its owner completely.
        core.menus["you/gh"] = []
        controller.reconcile(pluginId: "you/gh")
        #expect(controller.trackedMenuOwnerCount == 0)
    }

    @Test func fallbackPluginIconIsNotTemplateWhileDeclaredMenuBarIconIsTemplate() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let iconURL = dir.appendingPathComponent("icon.png")
        let pngBase64 =
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
        try Data(base64Encoded: pngBase64)!.write(to: iconURL)

        let bar = FakeStatusBar()
        let host = StatusItemHost(bar: bar)
        let core = FakePluginMenuCore()
        core.installed = [
            InstalledPlugin(
                state: .ready, hasMenuBar: true, menuBarOn: true, id: "you/color", name: "Color",
                iconPath: iconURL.path),
            InstalledPlugin(
                state: .ready, hasMenuBar: true, menuBarOn: true, id: "you/tpl", name: "Tpl",
                iconPath: iconURL.path),
        ]
        // Empty head.iconPath falls back to plugin.iconPath with isTemplate = false.
        core.menus["you/color"] = [PluginMenuItem(kind: .head, snapshot: 1, title: "C", iconPath: "")]
        // Explicit head.iconPath uses isTemplate = true.
        core.menus["you/tpl"] = [PluginMenuItem(kind: .head, snapshot: 1, title: "T", iconPath: iconURL.path)]

        let controller = PluginMenuBarController(core: core, statusHost: host)
        controller.reconcileAll()

        #expect(bar.created.count == 2)
        #expect(bar.created[0].image != nil)
        #expect(bar.created[0].image?.isTemplate == false)
        #expect(bar.created[1].image != nil)
        #expect(bar.created[1].image?.isTemplate == true)
    }

    @Test func settingsModelReloadAllLoadsPluginsSettings() {
        let core = FakeCore()
        core.state.withLock {
            $0.settings["plugins.author"] = "\"octocat\""
            $0.settings["plugins.create_folder"] = "\"/tmp/my-plugins\""
            $0.settings["plugins.editor"] = "\"com.microsoft.VSCode\""
        }

        let model = SettingsModel(
            core: core, loginItem: FakeLoginItem(), store: MemoryStore(),
            recorder: ShortcutRecorder(
                center: nil, monitor: FakeKeyMonitor(), symbolic: { [] }, flashShortcuts: { [] })
        )
        model.reloadAll()

        #expect(model.pluginAuthor == "octocat")
        #expect(model.pluginCreateFolder == "/tmp/my-plugins")
        #expect(model.pluginEditor == "com.microsoft.VSCode")
    }
}
