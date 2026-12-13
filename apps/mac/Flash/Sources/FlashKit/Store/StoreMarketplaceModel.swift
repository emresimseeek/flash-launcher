import AppKit
import FlashCore
import Foundation
import Observation

/// Filter pills shown at the top of the Store Marketplace Grid.
public enum StoreCategory: String, CaseIterable, Sendable, Identifiable {
    case all = "All"
    case native = "Native"
    case developer = "Developer"
    case productivity = "Productivity"
    case installed = "Installed"

    public var id: String { rawValue }
}

/// One card item projected from a `FLASH_RECORD_KIND_STORE_ENTRY` (or notice) result row.
public struct StoreCardItem: Identifiable, Equatable, Sendable {
    public let id: String
    public let rowIndex: Int
    public let title: String
    public let subtitle: String
    public let iconKey: String
    public let accessory: String
    public let isNative: Bool
    public let isNotice: Bool
    public let isInstalled: Bool
    public let category: StoreCategory

    public init(
        id: String,
        rowIndex: Int,
        title: String,
        subtitle: String,
        iconKey: String,
        accessory: String,
        isNotice: Bool = false
    ) {
        self.id = id
        self.rowIndex = rowIndex
        self.title = title
        self.subtitle = subtitle
        self.iconKey = iconKey
        self.accessory = accessory
        self.isNotice = isNotice
        self.isNative = iconKey.hasPrefix("storeicon:native.")
        self.isInstalled =
            accessory == "Installed" || accessory == "Update" || accessory == "Turned off"
            || accessory == "Preparing\u{2026}"
        if self.isNative {
            self.category = .native
        } else if title.localizedCaseInsensitiveContains("git")
            || title.localizedCaseInsensitiveContains("linear")
            || title.localizedCaseInsensitiveContains("code")
            || subtitle.localizedCaseInsensitiveContains("developer")
        {
            self.category = .developer
        } else {
            self.category = .productivity
        }
    }
}

/// Observable state backing the 3-column Store Marketplace Grid and its click-to-open detail drawer.
@MainActor
@Observable
public final class StoreMarketplaceModel {
    public var selectedCategory: StoreCategory = .all
    public var searchQuery: String = ""
    public var items: [StoreCardItem] = []
    public var selectedIndex: Int = 0
    public var drawerItem: StoreCardItem?
    public var drawerLines: [StoreDetailLine] = []
    public var statusMessage: String = ""

    public var onActivateRow: ((Int, Pick) -> Void)?
    public var onRequestDetail: ((StoreCardItem) -> [StoreDetailLine])?

    public init() {}

    /// Items visible under the active category pill.
    public var filteredItems: [StoreCardItem] {
        items.filter { item in
            if item.isNotice { return true }
            switch selectedCategory {
            case .all:
                return true
            case .installed:
                return item.isInstalled
            case .native:
                return item.isNative
            case .developer:
                return item.category == .developer
            case .productivity:
                return item.category == .productivity
            }
        }
    }

    /// Spotlight banner entry shown when browsing All with an empty query.
    public var spotlightItem: StoreCardItem? {
        guard selectedCategory == .all, searchQuery.isEmpty else { return nil }
        return items.first(where: { !$0.isNotice && $0.iconKey == "storeicon:native.projects" })
            ?? items.first(where: { !$0.isNotice })
    }

    /// Updates the grid items from the latest search block and refreshes any open drawer.
    public func update(items: [StoreCardItem], query: String) {
        self.items = items
        self.searchQuery = query
        let count = filteredItems.count
        if count == 0 {
            selectedIndex = 0
        } else if selectedIndex >= count {
            selectedIndex = count - 1
        }
        if let open = drawerItem {
            if let updated = items.first(where: { $0.id == open.id }) {
                drawerItem = updated
                drawerLines = onRequestDetail?(updated) ?? []
            } else {
                drawerItem = nil
                drawerLines = []
            }
        }
    }

    /// Currently highlighted item in `filteredItems`, if any.
    public var selectedItem: StoreCardItem? {
        let visible = filteredItems
        guard visible.indices.contains(selectedIndex) else { return nil }
        return visible[selectedIndex]
    }

    /// Moves `selectedIndex` by `delta` within `filteredItems`, keeping any open detail drawer
    /// synced to the new selection. Returns the newly selected item, or nil when the list is empty.
    @discardableResult
    public func moveSelection(by delta: Int) -> StoreCardItem? {
        let visible = filteredItems
        guard !visible.isEmpty else {
            selectedIndex = 0
            return nil
        }
        let next = max(0, min(visible.count - 1, selectedIndex + delta))
        selectedIndex = next
        let item = visible[next]
        if drawerItem != nil {
            openDrawer(for: item)
        }
        return item
    }

    /// Jumps selection for PageUp / PageDown / Home / End keys within `filteredItems`.
    @discardableResult
    public func jumpSelection(to index: Int) -> StoreCardItem? {
        let visible = filteredItems
        guard !visible.isEmpty else {
            selectedIndex = 0
            return nil
        }
        let clamped = max(0, min(visible.count - 1, index))
        selectedIndex = clamped
        let item = visible[clamped]
        if drawerItem != nil {
            openDrawer(for: item)
        }
        return item
    }

    /// Opens the detail/source drawer for `item` and loads its core-built detail lines.
    public func openDrawer(for item: StoreCardItem) {
        if let idx = filteredItems.firstIndex(where: { $0.id == item.id }) {
            selectedIndex = idx
        }
        drawerItem = item
        drawerLines = onRequestDetail?(item) ?? []
    }

    /// Closes the detail/source drawer back to the 3-column grid.
    public func closeDrawer() {
        drawerItem = nil
        drawerLines = []
    }

    /// Triggers the primary or alternate core action on `item`.
    public func activate(_ item: StoreCardItem, pick: Pick) {
        onActivateRow?(item.rowIndex, pick)
    }

    /// Resolves an SF Symbol name for a store icon key (and optional item id for official plugins).
    public static func symbolName(for iconKey: String, itemID: String = "") -> String {
        switch iconKey {
        case "storeicon:native.projects": return "folder.badge.gearshape"
        case "storeicon:native.obsidian": return "doc.richtext"
        case "storeicon:native.homebrew": return "shippingbox"
        case "storeicon:native.onepassword", "storeicon:native.bitwarden": return "key.fill"
        case "storeicon:native.browsers": return "globe"
        case "storeicon:native.text_in_images": return "text.viewfinder"
        case "storeicon:native.contacts": return "person.crop.circle"
        case "storeicon:native.calendar": return "calendar"
        case "storeicon:native.reminders": return "circle"
        case "storeicon:native.apple_notes": return "note.text"
        case "storeicon:warning": return "exclamationmark.triangle.fill"
        case "storeicon:file": return "doc.text"
        case "storeicon:publish": return "arrow.up.doc"
        default:
            break
        }
        switch itemID {
        case "store:flash/color-palette": return "paintpalette.fill"
        case "store:flash/google-translate": return "character.book.closed.fill"
        case "store:flash/notion": return "doc.text.fill"
        case "store:flash/pdf-tools": return "doc.richtext.fill"
        case "store:flash/speed-test": return "speedometer"
        case "store:flash/symbols": return "command"
        case "store:flash/web-search": return "globe.americas.fill"
        default:
            break
        }
        let lowered = "\(iconKey) \(itemID)".lowercased()
        if lowered.contains("homebrew") || lowered.contains("brew") { return "shippingbox.fill" }
        if lowered.contains("linear") { return "square.stack.3d.up.fill" }
        if lowered.contains("github") { return "chevron.left.forwardslash.chevron.right" }
        if lowered.contains("spotify") { return "music.note" }
        if lowered.contains("docker") { return "cube.box.fill" }
        if lowered.contains("calendar") { return "calendar" }
        if lowered.contains("project") { return "folder.badge.gearshape" }
        if lowered.contains("obsidian") { return "doc.richtext.fill" }
        if lowered.contains("onepassword") || lowered.contains("bitwarden") { return "key.fill" }
        if lowered.contains("browser") { return "globe" }
        return "puzzlepiece.extension.fill"
    }

    /// Loads a cached plugin icon file when `iconKey` references a local PNG/SVG file on disk.
    public static func cachedIconImage(for iconKey: String) -> NSImage? {
        let path: String
        if iconKey.hasPrefix("storeicon:path:") {
            path = String(iconKey.dropFirst("storeicon:path:".count))
        } else if iconKey.hasPrefix("/") {
            path = iconKey
        } else {
            return nil
        }
        guard FileManager.default.fileExists(atPath: path) else { return nil }
        return NSImage(contentsOfFile: path)
    }
}
