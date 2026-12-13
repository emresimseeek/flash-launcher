import AppKit
import FlashCore

extension LauncherController {
    /// Returns true when it loaded the table for a new layout, so a caller about to load it does
    /// not do it twice.
    @discardableResult
    func refreshContent() -> Bool {
        if heldArrivalNanoseconds != nil {
            flushHeldReload()
            return true
        }
        if isUnlockingBitwarden {
            applyUnlockContent()
            return false
        }
        if webPanel?.hasPresentation == true {
            syncWebPanelUI()
            return false
        }
        content.showsClipboardHint = session.scope == .root
        content.showsKindFilter = session.scope == .clipboard
        if session.scope != .clipboard {
            content.resetKindFilter()
        }
        var reloaded = false
        if !isAwaitingTextBlock {
            let next = nextHomeLayout()
            if next != layout {
                let retitled = next.retitledHeaders(from: layout)
                layout = next
                if let retitled, tableLines?.queryNo == session.block?.queryNo,
                    tableLines?.blockNo == session.block?.blockNo
                {
                    for line in retitled { refreshVisibleCell(line: line) }
                    tableLines = currentTableLines
                } else {
                    reloadTable()
                    reloaded = true
                }
            }
        }
        let shown = resolvedPanelContent()
        content.showsEmojiGrid = shown == .list && session.scope == .emoji
        if session.scope == .emoji {
            syncEmojiGrid(block: session.block)
        }
        content.showsMediaController = shown == .list && session.scope == .nowPlaying
        if session.scope == .nowPlaying {
            wireMediaControllerIfNeeded()
        }
        content.showsClipboardPreview = shown == .list && session.scope == .clipboard
        if session.scope == .clipboard {
            refreshClipboardPreview()
        } else {
            clearClipboardPreviewCache()
        }
        refreshCalcHero(shown: shown)
        syncWidgetStripVisibility(shown: shown)
        content.headerAboveMessage = session.scope != .root
        content.show(shown)
        updateFooter()
        growIfNeeded()
        return reloaded
    }

    /// True while `.text` scope has just been entered and its initial empty-query block is still
    /// in flight; keeping the existing warm row views attached until the block arrives avoids
    /// tearing down every visible row view and immediately re-inserting them on the first frame.
    private var isAwaitingTextBlock: Bool {
        session.scope == .text && session.block == nil && !session.reloadIsDelivery
            && (textScopeState.emptyMessage ?? "").isEmpty
    }

    private func nextHomeLayout() -> HomeLayout {
        if session.holdsHome {
            let updateRow: (title: String, subtitle: String)? = readyUpdate.map { update in
                let detail =
                    update.channel == .stable
                    ? "Flash v\(update.version) — Restart to install"
                    : "Flash Nightly — Restart to install"
                return (title: "Update Available", subtitle: detail)
            }
            return HomeLayout(rowCount: session.rowCount, sections: session.homeSections, updateReady: updateRow)
        }
        updateRowSelected = false
        if session.scope == .clipboard {
            return HomeLayout(rowCount: session.rowCount, pinnedClips: session.searchSections?.pinned ?? 0)
        }
        if session.scope == .text {
            if let parts = session.searchSections, parts.fallbacks > 0, let fbHeader = textScopeState.fallbackHeader {
                return HomeLayout(
                    rowCount: session.rowCount,
                    textSearch: parts,
                    header: textScopeState.headerTitle,
                    fallbackHeader: fbHeader
                )
            }
            return HomeLayout(rowCount: session.rowCount, header: listHeader)
        }
        if session.scope.plugin != nil,
            let sections = pageHost?.richUI.state.sections,
            !sections.isEmpty
        {
            return HomeLayout(
                rowCount: session.rowCount,
                pluginSections: sections.map { ($0.startRow, $0.count, $0.title) },
                fallbackHeader: listHeader)
        }
        if let parts = session.searchSections {
            return HomeLayout(rowCount: session.rowCount, search: parts, query: session.text)
        }
        return HomeLayout(rowCount: session.rowCount, header: listHeader)
    }

    private func resolvedPanelContent() -> PanelContent {
        if isCoreUnavailable {
            content.message.stringValue = statusLine ?? ""
            return .message
        }
        if let transientMessage {
            content.message.stringValue = transientMessage
            return .message
        }
        switch session.scope {
        case .files:
            content.setHeader(listHeader)
            if session.rowCount > 0 { return .list }
            if session.queryIsEmpty {
                content.message.stringValue = filesEmptyText
                return .message
            }
            if session.showsNoResults {
                content.message.stringValue = StatusText.noResults
                return .message
            }
            return content.content
        case .clipboard:
            content.setHeader(listHeader)
            if session.rowCount > 0 { return .list }
            if session.showsEmptyClipboard {
                content.message.stringValue = "No clipboard history yet"
                return .message
            }
            if session.showsNoResults {
                content.message.stringValue = StatusText.noResults
                return .message
            }
            return content.content
        case .calculator:
            content.setHeader(listHeader)
            if session.rowCount > 0 { return .list }
            if session.showsEmptyCalculator {
                content.message.stringValue = "No calculations yet. Copy a result to keep it here."
                return .message
            }
            if session.showsNoResults {
                content.message.stringValue = StatusText.noResults
                return .message
            }
            return content.content
        case .emoji, .flashNotes, .flashTasks, .store, .nowPlaying:
            content.setHeader(listHeader)
            return .list
        case .storeSource:
            content.setHeader(listHeader)
            if session.rowCount > 0 { return .list }
            if session.showsNoResults {
                content.message.stringValue = StatusText.noResults
                return .message
            }
            content.message.stringValue = "Loading source\u{2026}"
            return .message
        case .storePublish:
            content.setHeader(listHeader)
            if session.rowCount > 0 { return .list }
            if session.showsNoResults {
                content.message.stringValue = StatusText.noResults
                return .message
            }
            return content.content
        default:
            return resolvedRemainingContent()
        }
    }

    private func resolvedRemainingContent() -> PanelContent {
        if session.scope == .text {
            content.setHeader(listHeader)
            if let msg = textScopeState.emptyMessage, !msg.isEmpty {
                content.message.stringValue = msg
                return .message
            }
            if isAwaitingTextBlock {
                return .searchOnly
            }
            if session.rowCount > 0 { return .list }
            if session.showsNoResults {
                content.message.stringValue = StatusText.noResults
                return .message
            }
            return content.content
        }
        if session.scope.plugin != nil {
            content.setHeader(listHeader)
            if let status = session.pluginStatus {
                content.message.stringValue = status
                return .message
            }
            if session.rowCount > 0 { return .list }
            if session.showsNoResults {
                content.message.stringValue = StatusText.noResults
                return .message
            }
            return content.content
        }
        if session.scope == .openWindows {
            return scopedEmptyOrList(emptyMessage: openWindowsEmptyText)
        }
        if session.scope == .downloads {
            return scopedEmptyOrList(emptyMessage: "No downloaded files yet")
        }
        if session.scope == .recentFiles {
            return scopedEmptyOrList(emptyMessage: "No recent files yet")
        }
        if let pack16Empty = pack16AEmptyMessage {
            return scopedEmptyOrList(emptyMessage: pack16Empty)
        }
        if session.scope == .menuItems || session.scope == .shortcutCheatsheet {
            return scopedEmptyOrList(emptyMessage: menuItemsEmptyText)
        }
        if let scopedShown = refreshScopedListContent() {
            return scopedShown
        }
        if session.scope == .onePassword || session.scope == .bitwarden {
            content.setHeader(listHeader)
            if session.rowCount > 0 { return .list }
            if session.showsNoResults {
                content.message.stringValue = StatusText.noResults
                return .message
            }
            return content.content
        }
        if session.isLinkBlock {
            return .list
        }
        if session.queryIsEmpty {
            if session.scope == .root, let statusLine {
                content.message.stringValue = statusLine
                return .message
            }
            return session.showsHome ? .list : .searchOnly
        }
        if session.showsNoResults {
            content.message.stringValue = StatusText.noResults
            return .message
        }
        if session.rowCount > 0, !session.holdsHome {
            return .list
        }
        return content.content
    }

    private func scopedEmptyOrList(emptyMessage: String) -> PanelContent {
        content.setHeader(listHeader)
        if session.rowCount > 0 { return .list }
        if session.showsNoResults {
            content.message.stringValue = StatusText.noResults
            return .message
        }
        content.message.stringValue = emptyMessage
        return .message
    }

    /// Compact mode stays at the search row's height only while the panel shows the root with an
    /// empty query, no status line and a started core, and has not grown in this show. A test of the
    /// session, never of the drawn content: a scope hotkey sets the scope before any block arrives.
    var compactHolds: Bool {
        !session.isExpanded && !grown && session.scope == .root && session.queryIsEmpty && !session.isLinkBlock
            && statusLine == nil && !isCoreUnavailable
    }

    /// Compact mode's one grow, the first time its condition stops holding while shown; it never
    /// shrinks back before the hide.
    func growIfNeeded() {
        guard isShown, !session.isExpanded, !grown, !compactHolds else { return }
        grown = true
        setPanelFrame()
    }

    /// Resolves the active responsive window preset from web panel, current plugin layout, or manifest.
    func resolvedWindowPreset() -> WindowPreset {
        if isPresentingWebPanel || pageHost?.isPdfStudioActive == true {
            return .browser
        }
        if session.scope == .nowPlaying || session.scope == .clipboard {
            return .studio
        }
        if let pluginId = session.scope.plugin {
            if let hostPreset = pageHost?.currentWindowPreset, hostPreset != .default {
                return hostPreset
            }
            return plugin(id: pluginId)?.windowPreset ?? .default
        }
        return .default
    }

    /// Updates `activeWindowPreset` and resizes the panel when the preset changed.
    func syncWindowPreset(animate: Bool) {
        let next = resolvedWindowPreset()
        guard next != activeWindowPreset else { return }
        activeWindowPreset = next
        if isShown {
            setPanelFrame(animate: animate)
        }
    }

    /// The only place the panel's frame is set: at a show, in the first-show preparation, at
    /// compact mode's grow, or when a responsive preset / window-size updates.
    func setPanelFrame(animate: Bool = false) {
        guard let screen else { return }
        activeWindowPreset = resolvedWindowPreset()
        let target = responsivePanelFrame(
            on: screen,
            size: windowSizePreset,
            preset: activeWindowPreset,
            compact: !session.isExpanded,
            grown: grown
        )
        let shouldAnimate =
            animate && isShown && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
            && panel.frame != target
        if shouldAnimate {
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = ResponsiveWindowMetrics.resizeAnimationDuration
                panel.animator().setFrame(target, display: false)
            }
        } else {
            // No forced display: the views draw once, with the new size, in this pass's Core Animation
            // commit instead of a second synchronous draw on the main thread.
            panel.setFrame(target, display: false)
        }
        frameSets += 1
        // A child keeps its offset from the parent's origin, which a change of height moves: the
        // open list is framed again against the new footer.
        placeActions()
    }

    /// Shows the Stitch split Calculator hero card above rows when a `.calcKind` result is active.
    func refreshCalcHero(shown: PanelContent) {
        guard shown == .list, let block = session.block, block.count > 0 else {
            content.showsCalcHero = false
            return
        }
        let candidateRow: ResultRow?
        if session.scope == .calculator {
            candidateRow = session.selectedRow
        } else if session.scope == .root, !session.holdsHome, !session.queryIsEmpty {
            candidateRow = block.row(at: 0)
        } else {
            candidateRow = nil
        }
        guard let row = candidateRow, row.kind == ResultRow.calcKind else {
            content.showsCalcHero = false
            return
        }
        let expr = row.subtitle.isEmpty ? session.text : row.subtitle
        content.calcHero.update(expression: expr, answer: row.title, tag: row.accessory)
        content.showsCalcHero = true
    }
}
