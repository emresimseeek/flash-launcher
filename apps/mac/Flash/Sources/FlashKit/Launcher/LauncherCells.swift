import AppKit
import FlashCore

/// The result table's cells: what each line shows, and updates that put a new block's rows into
/// the cells already on screen instead of reloading the table.
extension LauncherController {
    /// Fills `cell`, the view of table line `line`, from the layout and the held block.
    func configureCell(_ cell: NSView, line: Int) {
        guard layout.lines.indices.contains(line) else { return }
        switch layout.lines[line] {
        case .header(let title):
            (cell as? SectionHeaderCellView)?.show(title)
        case .hint(let text):
            (cell as? HintCellView)?.show(text)
        case .updateReady(let title, let subtitle):
            guard let cell = cell as? ResultCellView else { return }
            let row = ResultRow(
                title: title, subtitle: subtitle, iconKey: CommandSymbols.updateReadyIconKey,
                accessory: "Update", kind: ResultRow.commandKind)
            cell.show(
                row, image: image(for: row), folderText: subtitle, digit: nil, showsKind: true,
                stacked: false, badged: true)
        case .row(let row):
            guard let cell = cell as? ResultCellView else { return }
            let copied = row - heldFastRows.start
            let held = heldArrivalNanoseconds != nil && heldFastRows.rows.indices.contains(copied)
            // Rows are read lazily: only visible rows copy their strings out of the block.
            guard let result = held ? heldFastRows.rows[copied] : session.block?.row(at: row) else { return }
            // List-absolute digits on the first nine rows, headers skipped. A clip row in its own
            // split-pane scope uses a compact two-line stacked layout without kind badges or digits.
            let isCompactClip = session.scope == .clipboard && result.kind == ResultRow.clipKind
            var displayResult = result
            if session.scope.plugin != nil,
                let hierarchy = pageHost?.richUI.state.visuals.hierarchyByRow[row],
                hierarchy.indent > 0 || hierarchy.disclosure > 0
            {
                let pad = String(repeating: "  ", count: Int(hierarchy.indent))
                let glyph = hierarchy.disclosure == 2 ? "▾ " : (hierarchy.disclosure == 1 ? "▸ " : "• ")
                displayResult.title = "\(pad)\(glyph)\(result.title)"
            }
            cell.show(
                displayResult, image: image(for: result), folderText: secondaryText(for: result),
                digit: (session.scope.isOutput || isCompactClip) ? nil : (row < Self.digitRows ? row + 1 : nil),
                showsKind: !isCompactClip && !session.scope.isOutput,
                stacked: isCompactClip,
                badged: result.iconKey == CommandSymbols.whatsNewIconKey && (isReleaseNotesPending?() ?? false))
        }
    }

    /// Fills the view the table already has for `line`, if it has one.
    func refreshVisibleCell(line: Int) {
        guard let cell = content.table.view(atColumn: 0, row: line, makeIfNecessary: false) else { return }
        configureCell(cell, line: line)
    }

    /// Brings the table from `loaded`, the lines it holds, to the layout's lines without
    /// `reloadData`, which drops every row view and cell view and makes them again (its
    /// documentation); measured against main, that churn took most of a root block's frame. Lines
    /// past the shorter list are inserted or removed, lines whose kind changed get new views and
    /// heights, and every other view on hand is filled again. False while a files block is held:
    /// that path relies on a full reload.
    func updateCellsInPlace(from loaded: [DisplayRow]) -> Bool {
        let table = content.table
        guard heldArrivalNanoseconds == nil, table.numberOfRows == loaded.count else { return false }
        let lines = layout.lines
        let kept = min(loaded.count, lines.count)
        let retyped = IndexSet((0..<kept).filter { !Self.sameKind((loaded[$0], lines[$0])) })
        if lines.count != loaded.count {
            table.beginUpdates()
            if lines.count > loaded.count {
                table.insertRows(at: IndexSet(loaded.count..<lines.count), withAnimation: [])
            } else {
                table.removeRows(at: IndexSet(lines.count..<loaded.count), withAnimation: [])
            }
            table.endUpdates()
        }
        if !retyped.isEmpty {
            // A view-based table animates new row heights unless the grouping lasts zero
            // (`noteHeightOfRows(withIndexesChanged:)`); the lines must stand in this frame.
            NSAnimationContext.runAnimationGroup { context in
                context.duration = 0
                table.noteHeightOfRows(withIndexesChanged: retyped)
            }
            table.reloadData(forRowIndexes: retyped, columnIndexes: IndexSet(integer: 0))
        }
        table.enumerateAvailableRowViews { rowView, line in
            if !retyped.contains(line), let cell = rowView.view(atColumn: 0) as? NSView {
                configureCell(cell, line: line)
            }
        }
        return true
    }

    private static func sameKind(_ pair: (DisplayRow, DisplayRow)) -> Bool {
        switch pair {
        case (.header, .header), (.row, .row), (.hint, .hint), (.updateReady, .updateReady): true
        default: false
        }
    }

    private func image(for result: ResultRow) -> NSImage? {
        if result.kind == ResultRow.colorKind {
            if let rgba = parseColorSwatchKey(result.iconKey) {
                return FlashColor.swatchImage(rgba: rgba, appearance: content.table.effectiveAppearance)
            }
            return CommandSymbols.image(symbol: CommandSymbols.fallbackSymbol, description: result.title)
        }
        // A row's own picture (app, file, plugin, thumbnail) always wins; only rows that would get
        // a bare symbol are given a layered command icon.
        return decorations?.icon(for: result, appearance: content.table.effectiveAppearance)
            ?? CommandSymbols.systemAppIcon(for: result.kind)
            ?? FlashCommandIcon.forResultRow(result).map {
                FlashCommandIconCache.image($0, points: PanelChromeMetrics.rowAppIconSize)
            }
            ?? CommandSymbols.symbol(for: result).flatMap {
                CommandSymbols.image(symbol: $0, description: result.title)
            }
    }

    /// The grey slot after the title: an app's folder, only when two apps share its name; a file's
    /// shortened path; every other kind's own subtitle.
    private func secondaryText(for result: ResultRow) -> String {
        if result.kind == ResultRow.appKind {
            return sharedAppTitles().contains(result.title) ? decorations?.folder(for: result) ?? "" : ""
        }
        if result.isFileOrFolder {
            return shortenedHome(result.subtitle, home: homeFolder)
        }
        if result.kind == ResultRow.commandKind, result.subtitle.isEmpty {
            return CommandGroupLabel.label(forStableID: result.iconKey, title: result.title) ?? ""
        }
        return result.subtitle
    }
}
