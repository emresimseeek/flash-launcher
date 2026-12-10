import AppKit
import FlashCore
import Foundation

/// Core seam for `PluginMenuBarController`; faked in logic tests.
public protocol PluginMenuCore: Sendable {
    func plugins() throws(FlashError) -> [InstalledPlugin]
    func pluginMenu(plugin: String) throws(FlashError) -> [PluginMenuItem]
    func activatePluginMenuItem(plugin: String, snapshot: UInt32, index: UInt32) throws(FlashError)
        -> FlashAction
    func pluginMenuOpened(plugin: String) throws(FlashError)
}

extension Core: PluginMenuCore {}

/// Owns plugin status-bar items on top of `StatusItemHost`, building `NSMenu`s on
/// `.pluginMenuChanged` (never on open) and routing item clicks through `onAction`.
@MainActor
public final class PluginMenuBarController: NSObject, NSMenuDelegate {
    private let core: any PluginMenuCore
    private let statusHost: StatusItemHost
    private let probe: TimingProbe?
    public var onAction: (@MainActor (FlashAction) -> Void)?

    private var activeKeys: Set<String> = []
    private var menuOwners: [ObjectIdentifier: (pluginId: String, snapshot: UInt32)] = [:]
    private var menuIdByPlugin: [String: ObjectIdentifier] = [:]
    private var fallbackIconByPlugin: [String: String] = [:]
    private var openMenus: Set<String> = []
    private var pendingRefreshOnClose: Set<String> = []
    private var iconCache: [String: NSImage] = [:]
    public private(set) var errorCount = 0
    public var trackedMenuOwnerCount: Int { menuOwners.count }

    public init(core: any PluginMenuCore, statusHost: StatusItemHost, probe: TimingProbe? = nil) {
        self.core = core
        self.statusHost = statusHost
        self.probe = probe
        super.init()
    }

    /// Reconciles all plugin status items against the current plugin list. Creates zero items
    /// and makes zero `pluginMenu` calls when no plugin item is turned on.
    public func reconcileAll() {
        guard let list = try? core.plugins() else { return }
        let enabledPlugins = list.filter { $0.hasMenuBar && $0.menuBarOn && $0.state != .off }
        fallbackIconByPlugin = Dictionary(
            uniqueKeysWithValues: enabledPlugins.map { ($0.id, $0.iconPath) })
        let wantedKeys = Set(enabledPlugins.map { Self.hostKey(for: $0.id) })

        for staleKey in activeKeys.subtracting(wantedKeys) {
            statusHost.hide(key: staleKey)
            activeKeys.remove(staleKey)
            if staleKey.hasPrefix("plugin:") {
                evictMenuOwner(for: String(staleKey.dropFirst("plugin:".count)))
            }
        }
        for plugin in enabledPlugins {
            reconcile(pluginId: plugin.id)
        }
    }

    /// Reconciles one plugin's status item after `.pluginMenuChanged(plugin:)`.
    public func reconcile(pluginId: String) {
        if openMenus.contains(pluginId) {
            pendingRefreshOnClose.insert(pluginId)
            return
        }
        let key = Self.hostKey(for: pluginId)
        guard let records = try? core.pluginMenu(plugin: pluginId) else {
            errorCount += 1
            return
        }
        guard let head = records.first, head.kind == .head else {
            statusHost.hide(key: key)
            activeKeys.remove(key)
            evictMenuOwner(for: pluginId)
            return
        }
        let menu = buildMenu(pluginId: pluginId, records: records)
        let image: NSImage?
        if !head.iconPath.isEmpty {
            image = loadIcon(path: head.iconPath, isTemplate: true)
        } else {
            let fallback =
                fallbackIconByPlugin[pluginId]
                ?? ((try? core.plugins())?.first(where: { $0.id == pluginId })?.iconPath ?? "")
            image = fallback.isEmpty ? nil : loadIcon(path: fallback, isTemplate: false)
        }
        let tip = head.subtitle.isEmpty ? nil : head.subtitle
        statusHost.show(key: key, title: head.title, image: image, toolTip: tip, menu: menu)
        activeKeys.insert(key)
        probe?.write("plugin_menu built items=\(records.count) snapshot=\(head.snapshot)")
    }

    /// Hides plugin status items and clears callbacks on app quit.
    public func shutdown() {
        for key in activeKeys {
            statusHost.hide(key: key)
        }
        activeKeys.removeAll()
        menuOwners.removeAll()
        menuIdByPlugin.removeAll()
        openMenus.removeAll()
        pendingRefreshOnClose.removeAll()
        onAction = nil
    }

    /// Builds an `NSMenu` from flat `PluginMenuItem` records (record 0 is the head).
    public func buildMenu(pluginId: String, records: [PluginMenuItem]) -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.delegate = self

        let snapshot = records.first?.snapshot ?? 0
        evictMenuOwner(for: pluginId)
        let menuId = ObjectIdentifier(menu)
        menuOwners[menuId] = (pluginId: pluginId, snapshot: snapshot)
        menuIdByPlugin[pluginId] = menuId

        var currentSubmenu: NSMenu?
        for (index, record) in records.enumerated() where index > 0 {
            let targetMenu: NSMenu = (record.depth == 1 ? currentSubmenu : nil) ?? menu
            if record.depth == 0 {
                currentSubmenu = nil
            }
            switch record.kind {
            case .head:
                break
            case .section:
                targetMenu.addItem(NSMenuItem.sectionHeader(title: record.title))
            case .separator:
                targetMenu.addItem(.separator())
            case .submenu:
                let sub = NSMenu()
                sub.autoenablesItems = false
                let item = NSMenuItem(title: record.title, action: nil, keyEquivalent: "")
                item.submenu = sub
                menu.addItem(item)
                currentSubmenu = sub
            case .item:
                let item = NSMenuItem(
                    title: record.title,
                    action: record.isDisabled ? nil : #selector(menuItemClicked(_:)),
                    keyEquivalent: ""
                )
                item.target = record.isDisabled ? nil : self
                item.tag = index
                item.isEnabled = !record.isDisabled
                item.state = record.isChecked ? .on : .off
                if !record.subtitle.isEmpty {
                    item.subtitle = record.subtitle
                }
                item.representedObject = MenuTag(
                    pluginId: pluginId, snapshot: record.snapshot, index: UInt32(index))
                targetMenu.addItem(item)
            }
        }
        return menu
    }

    @objc private func menuItemClicked(_ sender: NSMenuItem) {
        guard let tag = sender.representedObject as? MenuTag else { return }
        let core = self.core
        let pluginId = tag.pluginId
        let snapshot = tag.snapshot
        let index = tag.index
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            do {
                let action = try core.activatePluginMenuItem(
                    plugin: pluginId, snapshot: snapshot, index: index)
                Task { @MainActor [weak self] in
                    self?.onAction?(action)
                }
            } catch {
                Task { @MainActor [weak self] in
                    self?.errorCount += 1
                }
            }
        }
    }

    private func evictMenuOwner(for pluginId: String) {
        if let oldId = menuIdByPlugin.removeValue(forKey: pluginId) {
            menuOwners.removeValue(forKey: oldId)
        }
    }

    public func menuWillOpen(_ menu: NSMenu) {
        guard let owner = menuOwners[ObjectIdentifier(menu)] else { return }
        openMenus.insert(owner.pluginId)
        try? core.pluginMenuOpened(plugin: owner.pluginId)
    }

    public func menuDidClose(_ menu: NSMenu) {
        guard let owner = menuOwners[ObjectIdentifier(menu)] else { return }
        openMenus.remove(owner.pluginId)
        if pendingRefreshOnClose.remove(owner.pluginId) != nil {
            reconcile(pluginId: owner.pluginId)
        }
    }

    private func loadIcon(path: String, isTemplate: Bool) -> NSImage? {
        guard !path.isEmpty else { return nil }
        let cacheKey = "\(isTemplate ? "t:" : "c:")\(path)"
        if let cached = iconCache[cacheKey] {
            return cached
        }
        guard let img = NSImage(contentsOfFile: path) else { return nil }
        let side = FlashTokens.StatusItem.iconSize
        img.size = NSSize(width: side, height: side)
        img.isTemplate = isTemplate
        iconCache[cacheKey] = img
        return img
    }

    public static func hostKey(for pluginId: String) -> String {
        "plugin:\(pluginId)"
    }
}

private final class MenuTag: NSObject {
    let pluginId: String
    let snapshot: UInt32
    let index: UInt32

    init(pluginId: String, snapshot: UInt32, index: UInt32) {
        self.pluginId = pluginId
        self.snapshot = snapshot
        self.index = index
    }
}
