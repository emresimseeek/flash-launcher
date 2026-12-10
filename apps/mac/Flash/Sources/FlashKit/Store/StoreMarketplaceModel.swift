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

    /// Opens the detail/source drawer for `item` and loads its core-built detail lines.
    public func openDrawer(for item: StoreCardItem) {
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

    /// Resolves an SF Symbol name for a store icon key.
    public static func symbolName(for iconKey: String) -> String {
        switch iconKey {
        case "storeicon:native.projects": return "folder.badge.gearshape"
        case "storeicon:native.obsidian": return "doc.richtext"
        case "storeicon:native.homebrew": return "shippingbox"
        case "storeicon:native.onepassword", "storeicon:native.bitwarden": return "key.fill"
        case "storeicon:native.browsers": return "globe"
        case "storeicon:native.contacts": return "person.crop.circle"
        case "storeicon:native.reminders": return "circle"
        case "storeicon:native.apple_notes": return "note.text"
        case "storeicon:warning": return "exclamationmark.triangle.fill"
        case "storeicon:file": return "doc.text"
        case "storeicon:publish": return "arrow.up.doc"
        default: return "puzzlepiece.extension"
        }
    }
}
