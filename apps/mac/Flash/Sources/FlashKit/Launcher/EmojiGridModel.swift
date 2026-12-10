import FlashCore
import Foundation
import Observation

/// Direction of arrow movement inside the emoji grid.
public enum EmojiNavDirection: Sendable, Equatable {
    case left
    case right
    case up
    case down
}

/// Plain value snapshot of one emoji result row shown inside `EmojiGridView`.
public struct EmojiTileItem: Equatable, Identifiable, Sendable {
    public let index: Int
    public let glyph: String
    public let name: String
    public let category: String

    public var id: Int { index }

    public init(index: Int, glyph: String, name: String, category: String) {
        self.index = index
        self.glyph = glyph
        self.name = name
        self.category = category
    }
}

/// Category filter pill displayed along the top of the emoji picker.
public struct EmojiCategoryPill: Equatable, Identifiable, Sendable {
    public let tag: String
    public let title: String

    public var id: String { tag }

    public init(tag: String, title: String) {
        self.tag = tag
        self.title = title
    }

    public static let allPills: [EmojiCategoryPill] = [
        EmojiCategoryPill(tag: "", title: "All"),
        EmojiCategoryPill(tag: "smileys", title: "Smileys"),
        EmojiCategoryPill(tag: "people", title: "People"),
        EmojiCategoryPill(tag: "nature", title: "Nature"),
        EmojiCategoryPill(tag: "food", title: "Food"),
        EmojiCategoryPill(tag: "travel", title: "Travel"),
        EmojiCategoryPill(tag: "activities", title: "Activities"),
        EmojiCategoryPill(tag: "objects", title: "Objects"),
        EmojiCategoryPill(tag: "symbols", title: "Symbols"),
        EmojiCategoryPill(tag: "flags", title: "Flags"),
    ]
}

/// Pure UI state copied from `SearchSession`'s active emoji `RowBlock` (never retains the block).
@MainActor
@Observable
public final class EmojiGridModel {
    public var items: [EmojiTileItem] = []
    public var selectedIndex: Int = 0
    public var hoveredIndex: Int?
    public var selectedCategory: String = ""
    public var columns: Int = EmojiGridMetrics.defaultColumns

    @ObservationIgnored public var onSelectCategory: ((String) -> Void)?
    @ObservationIgnored public var onSelectTile: ((Int) -> Void)?
    @ObservationIgnored public var onActivateTile: ((Int, Pick) -> Void)?

    public init() {}

    /// Emoji shown in the bottom preview bar: hovered item while pointer rests on a tile,
    /// otherwise the keyboard-selected item.
    public var previewItem: EmojiTileItem? {
        if let hoveredIndex, items.indices.contains(hoveredIndex) {
            return items[hoveredIndex]
        }
        if items.indices.contains(selectedIndex) {
            return items[selectedIndex]
        }
        return items.first
    }

    /// Replaces tile items from `block`, clamping `selectedIndex` cleanly.
    public func update(from block: RowBlock?, selected: Int, category: String, columns: Int) {
        self.columns = max(1, columns)
        self.selectedCategory = category
        guard let block, block.count > 0 else {
            items = []
            selectedIndex = 0
            hoveredIndex = nil
            return
        }
        var copied: [EmojiTileItem] = []
        copied.reserveCapacity(block.count)
        for idx in 0..<block.count {
            guard let row = block.row(at: idx) else { continue }
            copied.append(
                EmojiTileItem(
                    index: idx,
                    glyph: row.title,
                    name: row.subtitle,
                    category: row.accessory))
        }
        items = copied
        selectedIndex = min(max(0, selected), max(0, copied.count - 1))
        if let hovered = hoveredIndex, !copied.indices.contains(hovered) {
            hoveredIndex = nil
        }
    }

    public func clear() {
        items = []
        selectedIndex = 0
        hoveredIndex = nil
        selectedCategory = ""
    }

    /// Computes the next grid index for an arrow move without overflowing `count`.
    public static func nextSelection(
        current: Int, direction: EmojiNavDirection, count: Int, columns: Int
    ) -> Int {
        guard count > 0 else { return 0 }
        let cols = max(1, columns)
        let clamped = min(max(0, current), count - 1)
        switch direction {
        case .left:
            return max(0, clamped - 1)
        case .right:
            return min(count - 1, clamped + 1)
        case .up:
            return clamped >= cols ? clamped - cols : clamped
        case .down:
            if clamped + cols < count {
                return clamped + cols
            }
            let currentRow = clamped / cols
            let lastRow = (count - 1) / cols
            return currentRow < lastRow ? count - 1 : clamped
        }
    }
}
