import CoreGraphics
import Foundation

/// Immutable metadata for one open application window displayed in the Visual Window Switcher.
/// Privacy rule: `appName`, `bundleID`, `windowTitle`, and `bundlePath` are rendered in-memory only
/// and must never be written to logs or probes.
public struct VisualWindowCard: Equatable, Sendable, Identifiable {
    public var id: UInt32 { windowID }
    public let windowID: UInt32
    public let ownerPID: Int32
    public let appName: String
    public let bundleID: String?
    public let windowTitle: String
    public let frame: CGRect
    public let displayIndex: Int
    public let isOnScreen: Bool
    public let isMinimized: Bool
    public let isFrontmost: Bool
    public let bundlePath: String?

    public init(
        windowID: UInt32,
        ownerPID: Int32,
        appName: String,
        bundleID: String? = nil,
        windowTitle: String,
        frame: CGRect,
        displayIndex: Int = 1,
        isOnScreen: Bool = true,
        isMinimized: Bool = false,
        isFrontmost: Bool = false,
        bundlePath: String? = nil
    ) {
        self.windowID = windowID
        self.ownerPID = ownerPID
        self.appName = appName
        self.bundleID = bundleID
        self.windowTitle = windowTitle
        self.frame = frame
        self.displayIndex = max(1, displayIndex)
        self.isOnScreen = isOnScreen
        self.isMinimized = isMinimized
        self.isFrontmost = isFrontmost
        self.bundlePath = bundlePath
    }

    /// Title displayed as the primary line on the card (falls back to app name when Screen Recording
    /// is not granted and `kCGWindowName` is empty).
    public var effectiveTitle: String {
        let trimmed = windowTitle.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? appName : trimmed
    }

    /// Concise display badge text (`Display 1`, `Display 2`, ...).
    public var displayLabel: String {
        "Display \(displayIndex)"
    }

    /// Compact pixel dimensions subtitle (`1440×900`).
    public var dimensionsLabel: String {
        let width = Int(frame.width.rounded())
        let height = Int(frame.height.rounded())
        return "\(width)\u{00D7}\(height)"
    }
}

/// Navigation actions dispatched by keyboard events in the Visual Window Switcher overlay.
public enum VisualSwitcherNavAction: Equatable, Sendable {
    case next
    case previous
    case rowDown
    case rowUp
}

/// Renderable snapshot handed from `VisualSwitcherController` to the overlay panel.
public struct VisualSwitcherSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let query: String
    public let totalCount: Int
    public let cards: [VisualWindowCard]
    public let selectedIndex: Int
    public let columns: Int
    public let summaryText: String

    public init(
        isShown: Bool,
        query: String,
        totalCount: Int,
        cards: [VisualWindowCard],
        selectedIndex: Int,
        columns: Int,
        summaryText: String
    ) {
        self.isShown = isShown
        self.query = query
        self.totalCount = totalCount
        self.cards = cards
        self.selectedIndex = selectedIndex
        self.columns = columns
        self.summaryText = summaryText
    }
}

/// Pure `@MainActor` state machine for the Visual Window Switcher card grid.
/// Supports Turkish/Unicode diacritic-insensitive search, classic Alt-Tab 2nd-slot default selection,
/// 2D arrow/Tab navigation, and `1..9` quick jump.
@MainActor
public final class VisualSwitcherModel {
    public private(set) var allCards: [VisualWindowCard] = []
    public private(set) var filteredCards: [VisualWindowCard] = []
    public private(set) var query: String = ""
    public private(set) var selectedIndex: Int = 0
    public private(set) var isShown: Bool = false

    public init() {}

    /// Currently highlighted window card, or `nil` when no windows match.
    public var selectedCard: VisualWindowCard? {
        guard filteredCards.indices.contains(selectedIndex) else { return nil }
        return filteredCards[selectedIndex]
    }

    /// Number of columns rendered for the current card count (`1...4`).
    public var columns: Int {
        Self.gridColumns(for: filteredCards.count)
    }

    /// Privacy-safe summary shown in menus (never includes app names or window titles).
    public var summaryText: String {
        guard isShown else { return "Window Switcher" }
        let count = filteredCards.count
        let noun = count == 1 ? "window" : "windows"
        return "Window Switcher \u{00B7} \(count) \(noun)"
    }

    /// Computes responsive column count (`1...4`) for `cardCount`.
    public nonisolated static func gridColumns(for cardCount: Int) -> Int {
        let clamped = min(max(cardCount, VisualSwitcherMetrics.minColumns), VisualSwitcherMetrics.maxColumns)
        return clamped
    }

    /// Turkish & Unicode diacritic/case-insensitive search normalizer.
    /// Explicitly folds Turkish dotless `ı` (`U+0131`) and dotted `İ` (`U+0130`) so `"Çağrı"` matches `"cagri"`
    /// across every system locale.
    public nonisolated static func normalizeForSearch(_ text: String) -> String {
        var mapped = String()
        mapped.reserveCapacity(text.count)
        for scalar in text.unicodeScalars {
            switch scalar.value {
            case 0x0130, 0x0131, 0x0049:  // İ, ı, I -> i
                mapped.append("i")
            default:
                mapped.unicodeScalars.append(scalar)
            }
        }
        return
            mapped
            .folding(options: [.diacriticInsensitive, .caseInsensitive], locale: .current)
            .trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Loads freshly scanned windows, normalizes frontmost order for Alt-Tab ergonomics,
    /// resets the search filter, and defaults selection to slot 2 (previous window) when possible.
    public func load(cards: [VisualWindowCard], shown: Bool = true) {
        self.allCards = Self.orderedForAltTab(cards)
        self.query = ""
        self.filteredCards = self.allCards
        self.isShown = shown
        self.selectedIndex = defaultSelectionIndex(for: self.filteredCards, queryIsEmpty: true)
    }

    /// Clears transient window snapshots when the overlay closes.
    public func clearAndHide() {
        self.isShown = false
        self.query = ""
        self.allCards = []
        self.filteredCards = []
        self.selectedIndex = 0
    }

    /// Filters `allCards` against `newQuery` using Turkish/Unicode diacritic-insensitive matching.
    public func updateQuery(_ newQuery: String) {
        self.query = newQuery
        let normalizedQuery = Self.normalizeForSearch(newQuery)
        if normalizedQuery.isEmpty {
            self.filteredCards = self.allCards
            self.selectedIndex = defaultSelectionIndex(for: self.filteredCards, queryIsEmpty: true)
            return
        }
        let tokens = normalizedQuery.split(whereSeparator: \.isWhitespace).map(String.init)
        self.filteredCards = self.allCards.filter { card in
            let haystack = Self.normalizeForSearch("\(card.appName) \(card.windowTitle)")
            return tokens.allSatisfy { haystack.contains($0) }
        }
        self.selectedIndex = 0
    }

    /// Advances selection to the next card, wrapping from the last card to the first.
    @discardableResult
    public func selectNext() -> Int {
        guard !filteredCards.isEmpty else {
            selectedIndex = 0
            return 0
        }
        selectedIndex = (selectedIndex + 1) % filteredCards.count
        return selectedIndex
    }

    /// Moves selection to the previous card, wrapping from the first card to the last.
    @discardableResult
    public func selectPrevious() -> Int {
        guard !filteredCards.isEmpty else {
            selectedIndex = 0
            return 0
        }
        selectedIndex = (selectedIndex - 1 + filteredCards.count) % filteredCards.count
        return selectedIndex
    }

    /// Moves selection one row down in the card grid.
    @discardableResult
    public func selectRowDown() -> Int {
        let count = filteredCards.count
        guard count > 0 else {
            selectedIndex = 0
            return 0
        }
        let cols = columns
        if selectedIndex + cols < count {
            selectedIndex += cols
        } else {
            let currentRow = selectedIndex / cols
            let lastRow = (count - 1) / cols
            if currentRow < lastRow {
                selectedIndex = count - 1
            }
        }
        return selectedIndex
    }

    /// Moves selection one row up in the card grid.
    @discardableResult
    public func selectRowUp() -> Int {
        guard !filteredCards.isEmpty else {
            selectedIndex = 0
            return 0
        }
        let cols = columns
        if selectedIndex >= cols {
            selectedIndex -= cols
        }
        return selectedIndex
    }

    /// Selects a card by 1-based quick shortcut (`1...9`) and returns the card if available.
    @discardableResult
    public func selectQuickIndex(_ oneBased: Int) -> VisualWindowCard? {
        guard oneBased >= VisualSwitcherMetrics.quickSelectMin,
            oneBased <= VisualSwitcherMetrics.quickSelectMax
        else {
            return nil
        }
        let zeroBased = oneBased - 1
        guard filteredCards.indices.contains(zeroBased) else { return nil }
        selectedIndex = zeroBased
        return filteredCards[zeroBased]
    }

    /// Selects a card by zero-based index (e.g. mouse click).
    @discardableResult
    public func selectCard(at index: Int) -> Bool {
        guard filteredCards.indices.contains(index) else { return false }
        selectedIndex = index
        return true
    }

    /// Produces an immutable snapshot for rendering or logging counts.
    public func snapshot() -> VisualSwitcherSnapshot {
        VisualSwitcherSnapshot(
            isShown: isShown,
            query: query,
            totalCount: allCards.count,
            cards: filteredCards,
            selectedIndex: selectedIndex,
            columns: columns,
            summaryText: summaryText
        )
    }

    /// Ensures the frontmost window is placed first so Alt-Tab default selection (index 1) lands
    /// directly on the previous window for one-Enter switching.
    private nonisolated static func orderedForAltTab(_ cards: [VisualWindowCard]) -> [VisualWindowCard] {
        guard let frontIndex = cards.firstIndex(where: \.isFrontmost), frontIndex > 0 else {
            return cards
        }
        var reordered = cards
        let front = reordered.remove(at: frontIndex)
        reordered.insert(front, at: 0)
        return reordered
    }

    private func defaultSelectionIndex(for cards: [VisualWindowCard], queryIsEmpty: Bool) -> Int {
        guard !cards.isEmpty else { return 0 }
        if queryIsEmpty, cards.count >= 2, cards[0].isFrontmost {
            return 1
        }
        return 0
    }
}
