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

    @ObservationIgnored private let iconCache = NSCache<NSString, NSImage>()
    @ObservationIgnored private var missingIconKeys: Set<String> = []
    @ObservationIgnored private let nativeAppIconLoader: @MainActor (String) -> NSImage?

    public init(
        nativeAppIconLoader: (@MainActor (String) -> NSImage?)? = nil
    ) {
        self.nativeAppIconLoader = nativeAppIconLoader ?? Self.resolveNativeAppIcon(for:)
    }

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
        guard !path.isEmpty, FileManager.default.fileExists(atPath: path) else { return nil }
        return NSImage(contentsOfFile: path)
    }

    /// Extracts `<slug>` from an official `store:flash/<slug>` or `flash/<slug>` store item ID.
    public static func officialPluginSlug(for itemID: String) -> String? {
        let trimmed = itemID.hasPrefix("store:") ? String(itemID.dropFirst("store:".count)) : itemID
        guard trimmed.hasPrefix("flash/") else { return nil }
        let slug = String(trimmed.dropFirst("flash/".count))
        guard !slug.isEmpty, !slug.contains("/"), !slug.contains("..") else { return nil }
        return slug
    }

    /// Loads the bundled 128px official brand PNG for `flash/<slug>` from `Bundle.module` (or `Bundle.main`).
    public static func bundledOfficialIconImage(for itemID: String) -> NSImage? {
        guard let slug = officialPluginSlug(for: itemID) else { return nil }
        let url =
            Bundle.module.url(forResource: slug, withExtension: "png", subdirectory: "StoreIcons")
            ?? Bundle.module.url(forResource: slug, withExtension: "png")
            ?? Bundle.main.url(forResource: slug, withExtension: "png", subdirectory: "StoreIcons")
        guard let url else { return nil }
        return NSImage(contentsOf: url)
    }

    /// macOS application bundle identifiers corresponding to native Store integrations.
    public static func nativeAppBundleIdentifiers(for iconKey: String) -> [String] {
        switch iconKey {
        case "storeicon:native.obsidian":
            return ["md.obsidian"]
        case "storeicon:native.onepassword":
            return ["com.1password.1password", "com.agilebits.onepassword7"]
        case "storeicon:native.bitwarden":
            return ["com.bitwarden.desktop"]
        case "storeicon:native.apple_notes":
            return ["com.apple.Notes"]
        case "storeicon:native.calendar":
            return ["com.apple.iCal"]
        case "storeicon:native.reminders":
            return ["com.apple.reminders"]
        case "storeicon:native.contacts":
            return ["com.apple.AddressBook"]
        default:
            return []
        }
    }

    /// Resolves a native macOS app icon for built-in integrations via `NSWorkspace`.
    public static func resolveNativeAppIcon(for iconKey: String) -> NSImage? {
        let workspace = NSWorkspace.shared
        if iconKey == "storeicon:native.browsers" {
            guard let probe = URL(string: "https://example.com"),
                let appURL = workspace.urlForApplication(toOpen: probe)
            else {
                return nil
            }
            return workspace.icon(forFile: appURL.path)
        }
        for bundleID in nativeAppBundleIdentifiers(for: iconKey) {
            if let appURL = workspace.urlForApplication(withBundleIdentifier: bundleID) {
                return workspace.icon(forFile: appURL.path)
            }
        }
        return nil
    }

    /// Resolves and caches the display icon for `item` without re-reading disk on every SwiftUI layout pass.
    ///
    /// Resolution order:
    /// 1. Verified disk PNG (`storeicon:path:<abs_path>`) from `flash-core`.
    /// 2. Official bundled icon (`StoreIcons/<slug>.png`) for `flash/<slug>` plugins.
    /// 3. Native macOS app icon via `NSWorkspace` for built-in integrations.
    /// 4. Returns `nil` so the view renders the `FlashSquircleIcon` fallback.
    public func iconImage(for item: StoreCardItem) -> NSImage? {
        let cacheKeyString = "\(item.iconKey)|\(item.id)"
        let cacheKey = cacheKeyString as NSString
        if let cached = iconCache.object(forKey: cacheKey) {
            return cached
        }
        if missingIconKeys.contains(cacheKeyString) {
            return nil
        }

        let resolved =
            Self.cachedIconImage(for: item.iconKey)
            ?? Self.bundledOfficialIconImage(for: item.id)
            ?? nativeAppIconLoader(item.iconKey)

        if let resolved {
            iconCache.setObject(resolved, forKey: cacheKey)
        } else {
            missingIconKeys.insert(cacheKeyString)
        }
        return resolved
    }

    /// Clears the in-memory decoded icon cache.
    public func clearIconCache() {
        iconCache.removeAllObjects()
        missingIconKeys.removeAll()
    }
}
