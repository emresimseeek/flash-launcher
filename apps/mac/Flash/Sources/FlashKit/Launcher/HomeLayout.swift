import FlashCore

/// One line of the result table.
public enum DisplayRow: Equatable, Sendable {
    /// A section header ("Pinned", "Suggested"); never selected.
    case header(String)
    /// Row `index` of the held block.
    case row(Int)
    /// The cold-start hint under the settings row; never selected.
    case hint(String)
    /// A staged app update row pinned at the top of the empty home list.
    case updateReady(title: String, subtitle: String)
}

/// Which part of the empty window a row is in.
public enum HomeSection: Equatable, Sendable {
    case flash
    case upcoming
    case pinned
    case recent
    case suggested
    /// Flash's own commands that fill the window after the suggestions.
    case commands
}

/// Maps the held block to table lines: for the empty window, Flash's own rows without a header,
/// then the pinned and suggested rows under their headers (a part with no rows draws none), on a
/// cold start the hint, then Flash's commands; for a root search with its parts, the Results, Files
/// and `Use "x" with…` sections; for anything else, the rows as they are. The session's selection is
/// a block row; the table's is a line, and arrows skip what is not a row.
public struct HomeLayout: Equatable, Sendable {
    public static let coldStartHint = "Pin anything with ⌘K"
    /// Characters of the typed text the fallback header quotes before it cuts with "…".
    public static let headerQueryLimit = 40

    public let lines: [DisplayRow]
    public let sections: HomeSections?

    /// The fallback section's header for `query` as typed: `Use “query” with…`, the query cut
    /// after 40 characters with "…" inside the quotes.
    public static func fallbackHeader(_ query: String) -> String {
        // Walk only the leading characters needed for the cut header so 64 KiB–1 MiB selections
        // never scan the whole string on the main thread.
        let leadingTrimmed = query.drop(while: { $0 == " " || $0 == "\t" })
        var kept: [Character] = []
        kept.reserveCapacity(headerQueryLimit)
        var overflow = false
        for ch in leadingTrimmed {
            if kept.count == headerQueryLimit {
                overflow = true
                break
            }
            kept.append(ch)
        }
        let cut: String
        if overflow {
            cut = String(kept) + "\u{2026}"
        } else {
            while let last = kept.last, last == " " || last == "\t" {
                kept.removeLast()
            }
            cut = String(kept)
        }
        return "Use \u{201C}\(cut)\u{201D} with\u{2026}"
    }

    /// A root search block in its parts; a part with no rows draws no header.
    public init(rowCount: Int, search: BlockSections, query: String) {
        sections = nil
        var lines: [DisplayRow] = []
        var next = 0
        for (count, title) in [
            (search.results, "Results"), (search.files, "Files"), (search.fallbacks, Self.fallbackHeader(query)),
        ] where count > 0 && next < rowCount {
            lines.append(.header(title))
            let end = min(next + count, rowCount)
            lines.append(contentsOf: (next..<end).map(DisplayRow.row))
            next = end
        }
        self.lines = lines
    }

    /// A text-scope block in its parts: the text actions under `header`, followed by the optional
    /// fallback section under `fallbackHeader`.
    public init(rowCount: Int, textSearch: BlockSections, header: String, fallbackHeader: String) {
        sections = nil
        var lines: [DisplayRow] = []
        var next = 0
        for (count, title) in [(textSearch.results, header), (textSearch.fallbacks, fallbackHeader)]
        where count > 0 && next < rowCount {
            lines.append(.header(title))
            let end = min(next + count, rowCount)
            lines.append(contentsOf: (next..<end).map(DisplayRow.row))
            next = end
        }
        self.lines = lines
    }

    /// A list under one header line (a scope's name, or Results for a root block without parts),
    /// which scrolls with the rows; no rows draw no header.
    public init(rowCount: Int, header: String) {
        sections = nil
        lines = rowCount > 0 ? [.header(header)] + (0..<rowCount).map(DisplayRow.row) : []
    }

    /// A plugin list block grouped by explicit section records (`LayoutRecordKind.section`).
    public init(
        rowCount: Int,
        pluginSections: [(startRow: Int, count: Int, title: String)],
        fallbackHeader: String
    ) {
        sections = nil
        guard rowCount > 0 else {
            lines = []
            return
        }
        guard !pluginSections.isEmpty else {
            lines = [.header(fallbackHeader)] + (0..<rowCount).map(DisplayRow.row)
            return
        }
        var built: [DisplayRow] = []
        var covered = 0
        for part in pluginSections where part.count > 0 && part.startRow < rowCount {
            if part.startRow > covered {
                if covered == 0 {
                    built.append(.header(fallbackHeader))
                }
                built.append(contentsOf: (covered..<part.startRow).map(DisplayRow.row))
            }
            let title = part.title.isEmpty ? fallbackHeader : part.title
            built.append(.header(title))
            let end = min(part.startRow + part.count, rowCount)
            built.append(contentsOf: (part.startRow..<end).map(DisplayRow.row))
            covered = max(covered, end)
        }
        if covered < rowCount {
            built.append(contentsOf: (covered..<rowCount).map(DisplayRow.row))
        }
        lines = built
    }

    /// Clipboard scope list: optional "Pinned" header over the leading `pinnedClips` rows, then
    /// "Clipboard History" over the rest.
    public init(rowCount: Int, pinnedClips: Int) {
        sections = nil
        guard rowCount > 0 else {
            lines = []
            return
        }
        let pinned = min(max(pinnedClips, 0), rowCount)
        var built: [DisplayRow] = []
        if pinned > 0 {
            built.append(.header("Pinned"))
            built.append(contentsOf: (0..<pinned).map(DisplayRow.row))
        }
        if pinned < rowCount {
            built.append(.header("Clipboard History"))
            built.append(contentsOf: (pinned..<rowCount).map(DisplayRow.row))
        }
        lines = built
    }

    public init(rowCount: Int, sections: HomeSections?, updateReady: (title: String, subtitle: String)? = nil) {
        self.sections = sections
        guard let sections else {
            var built: [DisplayRow] = []
            if let updateReady {
                built.append(.updateReady(title: updateReady.title, subtitle: updateReady.subtitle))
            }
            built.append(contentsOf: (0..<rowCount).map(DisplayRow.row))
            lines = built
            return
        }
        var lines: [DisplayRow] = []
        if let updateReady {
            lines.append(.updateReady(title: updateReady.title, subtitle: updateReady.subtitle))
        }
        var next = 0
        func add(_ count: Int) {
            let end = min(next + count, rowCount)
            if next < end {
                lines.append(contentsOf: (next..<end).map(DisplayRow.row))
            }
            next = max(end, next)
        }
        add(sections.notices)
        add(sections.flashRows)
        if sections.upcoming > 0, next < rowCount {
            lines.append(.header("Up Next"))
            add(sections.upcoming)
        }
        if sections.pinned > 0, next < rowCount {
            lines.append(.header("Pinned"))
            add(sections.pinned)
        }
        if sections.recent > 0, next < rowCount {
            lines.append(.header("Recent"))
            add(sections.recent)
        }
        if sections.suggested > 0, next < rowCount {
            lines.append(.header("Suggested"))
            add(sections.suggested)
        }
        // Under Flash's own rows and above the commands, so it stays on the first screen.
        if sections.pinned == 0, sections.recent == 0, sections.suggested == 0, sections.flashRows > 0 {
            lines.append(.hint(Self.coldStartHint))
        }
        if sections.commands > 0, next < rowCount {
            lines.append(.header("Commands"))
            add(sections.commands)
        }
        self.lines = lines
    }

    /// The header lines whose text alone differs from `old`: empty when nothing changed, nil when
    /// any other line or part changed, which needs a reload.
    public func retitledHeaders(from old: HomeLayout) -> [Int]? {
        guard lines.count == old.lines.count, sections == old.sections else { return nil }
        var retitled: [Int] = []
        for (index, (line, before)) in zip(lines, old.lines).enumerated() where line != before {
            guard case .header = line, case .header = before else { return nil }
            retitled.append(index)
        }
        return retitled
    }

    /// The table line of block row `row`.
    public func line(ofRow row: Int) -> Int? {
        lines.firstIndex(of: .row(row))
    }

    /// The block row of table line `line`, nil for a header or the hint.
    public func row(atLine line: Int) -> Int? {
        guard lines.indices.contains(line), case .row(let row) = lines[line] else { return nil }
        return row
    }

    /// The part of the empty window block row `row` is in; nil for a search block.
    public func section(ofRow row: Int) -> HomeSection? {
        guard let sections else { return nil }
        let top = sections.notices + sections.flashRows
        if row < top { return .flash }
        if row < top + sections.upcoming { return .upcoming }
        let afterUpcoming = top + sections.upcoming
        if row < afterUpcoming + sections.pinned { return .pinned }
        let afterPinned = afterUpcoming + sections.pinned
        if row < afterPinned + sections.recent { return .recent }
        if row < afterPinned + sections.recent + sections.suggested || sections.commands == 0 {
            return .suggested
        }
        return .commands
    }
}
