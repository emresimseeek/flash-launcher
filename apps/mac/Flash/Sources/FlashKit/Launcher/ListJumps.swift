import FlashCore

/// Jump keys supported by the launcher list, matching the shared vector schema.
public enum ListJumpKey: String, Equatable, Sendable, Decodable {
    case pageDown = "page_down"
    case pageUp = "page_up"
    case sectionDown = "section_down"
    case sectionUp = "section_up"
}

/// Pure row-index jump calculations shared across launcher scopes and empty-window lists.
public enum ListJumps {
    /// Returns the destination row index for `key`, or `nil` when the list has no rows.
    /// A move that lands on `selection` is a no-op.
    public static func destination(
        parts: [Int], visibleRows: Int, selection: Int, key: ListJumpKey
    ) -> Int? {
        var starts: [Int] = []
        var total = 0
        for count in parts where count > 0 {
            starts.append(total)
            total += count
        }
        guard total > 0 else { return nil }
        let current = min(max(selection, 0), total - 1)
        let page = max(visibleRows, 1)
        switch key {
        case .pageDown:
            return min(current + page, total - 1)
        case .pageUp:
            return max(current - page, 0)
        case .sectionDown:
            return starts.first(where: { $0 > current }) ?? (total - 1)
        case .sectionUp:
            guard current > 0 else { return 0 }
            let currentStart = starts.last(where: { $0 <= current }) ?? 0
            if current > currentStart {
                return currentStart
            }
            return starts.last(where: { $0 < currentStart }) ?? 0
        }
    }

    /// Row counts per section for the current session state.
    public static func partCounts(
        rowCount: Int, scope: SessionScope, home: HomeSections?, search: BlockSections?
    ) -> [Int] {
        guard rowCount > 0 else { return [] }
        if let home {
            return [
                home.notices, home.flashRows, home.upcoming, home.pinned, home.recent, home.suggested, home.commands,
            ]
        }
        if scope == .root, let search {
            return [search.results, search.files, search.fallbacks]
        }
        return [rowCount]
    }
}
