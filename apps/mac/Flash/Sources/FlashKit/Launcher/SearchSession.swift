import FlashCore
import Foundation

/// One typed query and its results. It holds the current block (at most one; replacing it frees
/// the old one), the selection, and an Enter that waits for the latest block. With an empty query
/// in the root scope the block is the empty window's (pinned and suggested items), unless the
/// window is compact.
@MainActor
public final class SearchSession {
    public weak var delegate: SearchSessionDelegate?
    private let core: CoreClient
    private let performer: ActionPerformer
    private let scheduler: Scheduler
    private let log: LogSink

    public private(set) var text = ""
    public private(set) var latestQueryNo: UInt64 = 0
    /// True while the latest query is a re-run of the same text (stale data, a `NotFound`), whose
    /// blocks keep the selection.
    private var latestKeepsSelection = false
    public private(set) var block: RowBlock? {
        // The parts belong to one block; whoever sets a new block reads its parts after this.
        didSet { searchSections = nil }
    }
    public private(set) var selection = 0
    public private(set) var hasPendingEnter = false
    private var pendingPick: Pick = .primary
    private var pendingTimeout: (any ScheduledWork)?
    /// ⌘K came while the core no longer resolved the held block (it already has a newer block of
    /// the query): the next block of the query it was armed on opens the list, within the same
    /// bound as a waiting Enter.
    public private(set) var pendingActions = false
    private var pendingActionsQueryNo: UInt64 = 0
    private var pendingActionsTimeout: (any ScheduledWork)?
    /// How long an early Enter waits for the latest block.
    public static let pendingEnterTimeout: Duration = .milliseconds(500)

    public private(set) var scope: SessionScope = .root {
        didSet {
            if scope != oldValue {
                heldItemKey = nil
                clipKinds = []
                tagFilter = ""
            }
        }
    }
    /// Kind filter active in `.clipboard` scope; empty means every kind. Reset when leaving the scope.
    public private(set) var clipKinds: ClipKinds = []
    /// Tag filter active in `.snippets` / `.quicklinks` / `.emoji` / `.clipboard` scopes; empty means
    /// every tag. Reset when leaving the scope.
    public private(set) var tagFilter = ""
    /// The line that stands in for a plugin scope's rows while its plugin is not ready; the panel
    /// sets it. The rows it covers take no key.
    public var pluginStatus: String?
    /// In a plugin scope, the item key of the selected row when a re-run of the same text went out:
    /// a plugin's late rows can arrive in another order, so the re-run's block puts the selection
    /// back on that item instead of on its old index. Any other query drops it.
    private var heldItemKey: String?
    /// `[ui] window_mode = "expanded"`: the empty query shows the empty window's rows.
    public var isExpanded = true
    /// The request the empty window is built with (the release-notes flag changes over time).
    public var homeRequest: @MainActor () -> HomeRequest = { HomeRequest() }
    /// The sections of the held block when it is the empty window's; nil for a search block.
    public private(set) var homeSections: HomeSections?
    private var homeLoadedAt: ContinuousClock.Instant?
    /// How the held root search block splits into Results, Files and the fallback section; nil for
    /// the empty window, a scope's block, or a block whose parts the core no longer had.
    public private(set) var searchSections: BlockSections?
    /// True while the held list was opened by a search link and has no selected row yet.
    /// Cleared only by the first arrow, click, or typed key; held across later blocks and refreshes.
    public private(set) var isUnselected = false
    /// True while the held block is a single-row confirmation block from an item link.
    public private(set) var isLinkBlock = false
    /// True once an arrow, a click or a hover-click moved the selection in this query.
    private var selectionTouched = false
    /// Query recall state: populated once when recall starts from an empty root field, cleared on
    /// any user edit, scope change, or hide.
    private var recallHistory: [String] = []
    private var recallIndex: Int?
    private var recalledText: String?
    private var isApplyingRecall = false
    /// The panel shows a line in place of the empty root query's rows (a status line), set by the
    /// panel. The block stays held so the rows come back without a core call, but they are not on
    /// screen.
    public var messageCoversEmptyQuery = false
    /// Called after every empty-window block, with its build time (timing log).
    public var onHome: (@MainActor (_ sections: HomeSections, _ rows: Int, _ nanoseconds: UInt64) -> Void)?
    /// Blocks of the held block's query delivered so far: the second one at the root is the files
    /// block.
    public private(set) var blocksOfQuery = 0
    /// True while the delegate reloads for a block that just arrived.
    public private(set) var reloadIsDelivery = false

    public init(core: CoreClient, performer: ActionPerformer, scheduler: Scheduler, log: LogSink) {
        self.core = core
        self.performer = performer
        self.scheduler = scheduler
        self.log = log
    }

    /// The empty query: whitespace only counts as empty.
    public var queryIsEmpty: Bool {
        text.allSatisfy(\.isWhitespace)
    }

    /// True when the empty-window block should be rebuilt on panel show.
    public func needsHomeRefresh(prefetch: Bool) -> Bool {
        !prefetch || block == nil || isHomeUpcomingExpired
    }

    /// True when the held block is the empty window's.
    public var showsHome: Bool {
        canShowHome && holdsHome
    }

    /// True when an empty-window build may populate the root list (never over a link confirmation block).
    public var canShowHome: Bool {
        queryIsEmpty && scope == .root && !isLinkBlock
    }

    /// The empty window's block is held, for the empty query or for a typed one whose first block
    /// is still on its way (it stays held until that block replaces it).
    public var holdsHome: Bool {
        scope == .root && !isLinkBlock && homeSections != nil && block != nil
    }

    /// No key may act on rows the user cannot see: a hidden row can be Restart or Empty Trash,
    /// which run without asking.
    var rowsCovered: Bool {
        if scope.plugin != nil { return pluginStatus != nil }
        return messageCoversEmptyQuery && queryIsEmpty && scope == .root && !isLinkBlock
    }

    /// Disk stat seam used before activating screenshot rows so cloud files never download.
    public var diskStat: DiskStat = SystemDiskStat()
    /// Called when activation fails before or during `core.activate` with a user-visible message.
    public var onActivationError: (@MainActor (String) -> Void)?

    /// The rows to list: the empty window's or the clipboard's for an empty query, else the
    /// current block's.
    public var rowCount: Int {
        if isLinkBlock {
            return block?.count ?? 0
        }
        if queryIsEmpty {
            switch scope {
            case .root: return showsHome ? (block?.count ?? 0) : 0
            case .clipboard, .calculator, .snippets, .quicklinks, .emoji, .downloads, .recentFiles,
                .folderBrowse, .largeFiles, .gitRepos, .sshHosts, .devTester, .fileBuffer, .batchRename, .docker,
                .pasteStack, .hyperKey, .otp, .imageTools, .diskCacheHunter, .fileHash,
                .folderRules, .lanDrop, .hostsProfiles, .envManager, .duplicateFinder, .desktopTidy,
                .startupServices, .archiveInspector, .appLeftovers, .certInspector,
                .folderTemplates, .passwordAudit, .dirCompare, .gitignoreGen,
                .markdownTools, .subnetCalc, .envDiff, .httpInspector, .workspaces:
                return block.map { $0.queryNo == latestQueryNo ? $0.count : 0 } ?? 0
            case .files: return 0
            // Every block held for the empty text is that text's, so its rows stay listed while a
            // re-run for the plugin's late rows is on its way.
            case .plugin, .pluginPage, .processes, .audioOutput, .audioInput, .timers, .openWindows, .menuItems,
                .shortcutCheatsheet, .fileSelection, .frontTab, .nowPlaying, .projects,
                .obsidian, .output, .packages, .onePassword, .bitwarden, .monitor, .ipAddresses,
                .bluetooth, .wifi, .store, .storeSource, .storePublish, .pluginTemplates,
                .browserHistory, .bookmarks, .browserTabs, .webHistory, .screenshots, .contacts, .calendar,
                .reminders, .appNotes, .flashNotes, .flashTasks:
                return block?.count ?? 0
            case .reminderAdd, .appNoteCreate:
                return queryIsEmpty ? 0 : (block?.count ?? 0)
            case .text: return block.map { $0.queryNo == latestQueryNo ? $0.count : 0 } ?? 0
            }
        }
        return block?.count ?? 0
    }

    /// True for a non-empty query whose latest block came back empty: the "No results" line.
    public var showsNoResults: Bool {
        guard !queryIsEmpty, let block, block.queryNo == latestQueryNo else { return false }
        return block.count == 0
    }

    /// Active header filter dropdown value for `.plugin` / `.pluginPage` scopes (`api >= 1.12`).
    public var pluginFilter: String = ""
    /// Active pagination cursor for `.plugin` / `.pluginPage` scopes (`api >= 1.12`).
    public var pluginCursor: String = ""

    /// True for the clipboard scope with nothing in it yet.
    public var showsEmptyClipboard: Bool {
        guard scope == .clipboard, queryIsEmpty, let block, block.queryNo == latestQueryNo else { return false }
        return block.count == 0
    }

    /// True for the calculator history scope with nothing in it yet.
    public var showsEmptyCalculator: Bool {
        guard scope == .calculator, queryIsEmpty, let block, block.queryNo == latestQueryNo else { return false }
        return block.count == 0
    }

    // MARK: typing

    /// The field's text changed: one search per change, no debounce (the core cancels stale
    /// queries itself).
    public func textChanged(_ newText: String) {
        if !isApplyingRecall {
            clearRecall()
        }
        isUnselected = false
        isLinkBlock = false
        text = newText
        pluginCursor = ""
        heldItemKey = nil
        // The user kept typing: an Enter waiting for the older query no longer applies.
        clearPendingEnter()
        clearPendingActions()
        if queryIsEmpty {
            selection = 0
            if scope == .root, isExpanded {
                loadHome(keepSelection: false)
                delegate?.sessionDidReload(self)
                return
            }
            block = nil
            homeSections = nil
        }
        runSearch(keepSelection: false)
        // In the files scope the rows on screen stay until the new block arrives, so a reload now
        // would redraw the same rows and keep the main thread from taking that block.
        if scope == .files, !queryIsEmpty, block != nil { return }
        delegate?.sessionDidReload(self)
    }

    /// Re-runs the current plugin or plugin-page search preserving `pluginFilter` and `pluginCursor`.
    public func rerunPluginSearch() {
        guard scope.plugin != nil else { return }
        runSearch(keepSelection: false)
        delegate?.sessionDidReload(self)
    }

    /// Re-runs the active Store scope query when the background store worker updates its catalog.
    public func refreshActiveStoreScope() {
        switch scope {
        case .store, .storeSource, .storePublish:
            runSearch(keepSelection: true)
        default:
            break
        }
    }

    private func runSearch(keepSelection: Bool) {
        do {
            switch scope {
            case .root: latestQueryNo = try core.rootSearch(text)
            case .clipboard:
                latestQueryNo = try core.search(text, scope: .clipboard, clipKinds: clipKinds, tag: tagFilter)
            case .files:
                // An empty query in the files scope lists nothing: the panel shows the index's state.
                guard !queryIsEmpty else { return }
                latestQueryNo = try core.search(text, scope: .files)
            case .plugin(let id):
                latestQueryNo = try core.search(
                    text, scope: .plugin, plugin: id, filter: pluginFilter, cursor: pluginCursor)
            case .pluginPage(let id):
                latestQueryNo = try core.search(
                    text, scope: .pluginPage, plugin: id, filter: pluginFilter, cursor: pluginCursor)
            case .snippets: latestQueryNo = try core.search(text, scope: .snippets, tag: tagFilter)
            case .quicklinks: latestQueryNo = try core.search(text, scope: .quicklinks, tag: tagFilter)
            case .storeSource(let id): latestQueryNo = try core.search(text, scope: .storeSource, plugin: id)
            case .emoji: latestQueryNo = try core.search(text, scope: .emoji, tag: tagFilter)
            default:
                if let directScope = scope.directSearchScope {
                    latestQueryNo = try core.search(text, scope: directScope)
                }
            }
            latestKeepsSelection = keepSelection
        } catch {
            log.write(.error, "search failed: \(error.kind)")
        }
    }

    /// Sets the tag filter for `.snippets` / `.quicklinks` / `.emoji` / `.clipboard` and re-runs the query.
    public func setTagFilter(_ tag: String) {
        let tagged = scope == .snippets || scope == .quicklinks || scope == .emoji || scope == .clipboard
        guard tagged, tag != tagFilter else { return }
        tagFilter = tag
        heldItemKey = nil
        selection = 0
        selectionTouched = false
        runSearch(keepSelection: false)
    }

    /// Sets the clipboard kind filter and re-runs the current clipboard query selecting row 0.
    public func setClipKinds(_ kinds: ClipKinds) {
        guard scope == .clipboard, kinds != clipKinds else { return }
        clipKinds = kinds
        heldItemKey = nil
        selection = 0
        selectionTouched = false
        runSearch(keepSelection: false)
    }

    /// Sets the clipboard kind and tag filters together, so switching from one to the other in the
    /// pop-up runs one query instead of two.
    public func setClipFilter(kinds: ClipKinds, tag: String) {
        guard scope == .clipboard, kinds != clipKinds || tag != tagFilter else { return }
        clipKinds = kinds
        tagFilter = tag
        heldItemKey = nil
        selection = 0
        selectionTouched = false
        runSearch(keepSelection: false)
    }

    /// The parts of a root block, or nil when the core no longer has them: a newer block replaces it
    /// at once, and until then it is drawn under one Results header.
    private func sections(of block: RowBlock) -> BlockSections? {
        do {
            let parts = try core.blockSections(queryNo: block.queryNo, blockNo: block.blockNo)
            return parts.results + parts.files + parts.fallbacks == block.count ? parts : nil
        } catch {
            return nil
        }
    }

    /// Where the selection goes when a later block of the same query arrives: to the row of the item
    /// it was on (the worker pins every plugin's view once per query, so plugin and slot name one
    /// item in both blocks). An untouched selection on a fallback row stays on row 0, since the
    /// fallback rows were only what showed while nothing matched. An item that left falls back to
    /// the clamp.
    private func keptSelection(_ held: RowIdentity, in newBlock: RowBlock) -> Int {
        if !selectionTouched, selection == 0, held.isFallback {
            return 0
        }
        if let index = (0..<newBlock.count).first(where: { newBlock.identity(at: $0) == held }) {
            return index
        }
        return min(selection, max(newBlock.count - 1, 0))
    }

    /// Builds the empty window's block now; the session holds it instead of any search block.
    @discardableResult
    func loadHome(keepSelection: Bool) -> Bool {
        let started = uptimeNanoseconds()
        do {
            let (newBlock, sections) = try core.homeBlock(homeRequest())
            block = newBlock
            homeSections = sections
            homeLoadedAt = sections.upcomingValidSeconds > 0 ? ContinuousClock.now : nil
            searchSections = nil
            latestQueryNo = newBlock.queryNo
            latestKeepsSelection = false
            selection = keepSelection ? min(selection, max(newBlock.count - 1, 0)) : 0
            onHome?(sections, newBlock.count, uptimeNanoseconds() - started)
            return true
        } catch {
            log.write(.error, "the empty window could not be built: \(error.kind)")
            block = nil
            homeSections = nil
            return false
        }
    }

    /// Compact mode while hidden: the empty window held for the next show is let go, so that show
    /// lists nothing. Returns true when a block was dropped.
    @discardableResult
    func dropHome() -> Bool {
        guard homeSections != nil else { return false }
        block = nil
        homeSections = nil
        homeLoadedAt = nil
        selection = 0
        return true
    }

    /// True when the prefetched home block's Up Next validity window has elapsed and needs refresh.
    public var isHomeUpcomingExpired: Bool {
        guard let sections = homeSections, sections.upcomingValidSeconds > 0, let loaded = homeLoadedAt else {
            return false
        }
        return ContinuousClock.now - loaded >= .seconds(sections.upcomingValidSeconds)
    }

    /// The empty window while the panel is hidden or shows the empty root query: built again so
    /// the next show needs no core call. Checked again when it runs, since it is coalesced: a
    /// typed query or the clipboard scope must never be replaced.
    public func refreshHome() {
        guard canShowHome, isExpanded else { return }
        loadHome(keepSelection: true)
        delegate?.sessionDidReload(self)
    }

    /// Opens a search link in `newScope` with `newText` and no row selected.
    public func openSearchLink(scope newScope: SessionScope, text newText: String) {
        clearRecall()
        clearPendingEnter()
        clearPendingActions()
        isLinkBlock = false
        isUnselected = true
        heldItemKey = nil
        scope = newScope
        text = newText
        selection = 0
        selectionTouched = false
        if queryIsEmpty {
            if scope == .root, isExpanded {
                loadHome(keepSelection: false)
                delegate?.sessionDidReload(self)
                return
            }
            block = nil
            homeSections = nil
        } else {
            block = nil
            homeSections = nil
            runSearch(keepSelection: false)
        }
        delegate?.sessionDidReload(self)
    }

    /// Displays a single-row item-link confirmation block, selected and ready for Enter.
    public func showLinkItem(_ linkBlock: RowBlock) {
        clearRecall()
        clearPendingEnter()
        clearPendingActions()
        heldItemKey = nil
        scope = .root
        text = ""
        isLinkBlock = true
        isUnselected = false
        homeSections = nil
        block = linkBlock
        latestQueryNo = linkBlock.queryNo
        latestKeepsSelection = false
        blocksOfQuery = 1
        selection = 0
        selectionTouched = false
        delegate?.sessionDidReload(self)
    }

    /// A block arrived. Only the latest query's blocks are shown; the rest are dropped at once.
    public func deliver(_ newBlock: RowBlock) {
        guard newBlock.queryNo == latestQueryNo else { return }
        guard !queryIsEmpty || scope.allowsEmptyQuery else {
            // The empty root query shows the empty window (or nothing, compact); a search block
            // for it is dropped.
            if !isExpanded { block = nil }
            return
        }
        let previousCount = block?.count ?? 0
        let sameQuery = block?.queryNo == newBlock.queryNo
        blocksOfQuery = sameQuery ? blocksOfQuery + 1 : 1
        let held = sameQuery ? block?.identity(at: selection) : nil
        let heldKey = heldItemKey
        heldItemKey = nil
        block = newBlock
        homeSections = nil
        searchSections = (scope == .root || scope == .clipboard || scope == .text) ? sections(of: newBlock) : nil
        if isUnselected {
            selection = 0
            selectionTouched = false
        } else if scope.isOutput, queryIsEmpty {
            // Follow the tail when the user hasn't scrolled back into earlier lines.
            if newBlock.count > 0, previousCount <= 1 || selection == 0 || selection == previousCount - 1 {
                selection = newBlock.count - 1
                selectionTouched = false
            } else {
                selection = min(selection, max(newBlock.count - 1, 0))
            }
        } else if sameQuery, let held {
            selection = keptSelection(held, in: newBlock)
        } else if latestKeepsSelection, keepsSelectedItemKeyOnStale || scope == .clipboard, let heldKey {
            selection = keptPluginSelection(heldKey, in: newBlock)
        } else if sameQuery || latestKeepsSelection {
            selection = min(selection, max(newBlock.count - 1, 0))
        } else {
            selection = 0
            selectionTouched = false
        }
        reloadIsDelivery = true
        delegate?.sessionDidReload(self)
        reloadIsDelivery = false
        if hasPendingEnter {
            let pick = pendingPick
            clearPendingEnter()
            clearPendingActions()
            activate(pick: pick)
        }
    }

    /// In a plugin scope, a re-run after late rows puts the selection back on the same item key
    /// instead of on its old index. Checks the old index first, then rows from 0 in order, at most
    /// one core call per row; clamps when the item left.
    private func keptPluginSelection(_ heldKey: String, in newBlock: RowBlock) -> Int {
        guard newBlock.count > 0 else { return 0 }
        let oldIndex = selection
        if oldIndex >= 0, oldIndex < newBlock.count,
            (try? core.rowItemKey(queryNo: newBlock.queryNo, blockNo: newBlock.blockNo, row: UInt32(oldIndex)))
                == heldKey
        {
            return oldIndex
        }
        for index in 0..<newBlock.count where index != oldIndex {
            if (try? core.rowItemKey(queryNo: newBlock.queryNo, blockNo: newBlock.blockNo, row: UInt32(index)))
                == heldKey
            {
                return index
            }
        }
        return min(selection, max(newBlock.count - 1, 0))
    }

    /// Captures the currently selected item key so the next re-run restores selection to that item
    /// even if its rank changed (for example after pinning or unpinning a clip).
    public func holdSelectedItemKey() {
        heldItemKey = selectedItemKey()
    }

    private var keepsSelectedItemKeyOnStale: Bool {
        scope.plugin != nil || scope == .openWindows || scope == .menuItems || scope == .shortcutCheatsheet
            || scope == .fileSelection
            || scope == .frontTab || scope == .nowPlaying || scope == .projects || scope == .obsidian
            || scope == .browserHistory || scope == .bookmarks || scope == .browserTabs || scope == .webHistory
            || scope == .screenshots || scope == .contacts || scope == .calendar || scope == .reminders
            || scope == .appNotes || scope == .downloads || scope == .recentFiles
            || scope == .flashNotes || scope == .flashTasks
    }

    /// The core's data changed under the last search. A visible panel runs the text again and
    /// keeps the selection; the empty window is built again by the caller's prefetch.
    public func resultsStale(visible: Bool) {
        guard visible else { return }
        if queryIsEmpty {
            if scope == .clipboard || scope == .calculator || scope == .processes || scope == .audioOutput
                || scope == .audioInput || scope == .timers || scope == .text || scope.isOutput || scope == .packages
                || scope == .onePassword || scope == .bitwarden
                || scope == .snippets || scope == .quicklinks || scope == .emoji
                || scope == .downloads || scope == .recentFiles
                || scope == .monitor || scope == .ipAddresses || scope == .bluetooth
                || scope == .wifi || scope == .docker || scope == .pasteStack
                || scope == .hyperKey || scope == .otp || scope == .imageTools
                || scope == .diskCacheHunter || scope == .fileHash || scope == .folderRules || scope == .lanDrop
                || scope == .hostsProfiles || scope == .envManager || scope == .duplicateFinder
                || scope == .desktopTidy || scope == .startupServices || scope == .archiveInspector
                || scope == .appLeftovers || scope == .certInspector
                || scope == .folderTemplates || scope == .passwordAudit
                || scope == .dirCompare || scope == .gitignoreGen
                || scope == .markdownTools || scope == .subnetCalc
                || scope == .envDiff || scope == .httpInspector || scope == .workspaces
            {
                runSearch(keepSelection: true)
            } else if keepsSelectedItemKeyOnStale {
                if heldItemKey == nil, block?.queryNo == latestQueryNo {
                    heldItemKey = selectedItemKey()
                }
                runSearch(keepSelection: block?.queryNo == latestQueryNo || latestKeepsSelection)
            } else {
                refreshHome()
            }
            return
        }
        if keepsSelectedItemKeyOnStale, heldItemKey == nil, block?.queryNo == latestQueryNo {
            heldItemKey = selectedItemKey()
        }
        // Until the typed query's first block arrives, the selection still points into the
        // previous text's rows; that query starts at row 0, stale or not.
        runSearch(keepSelection: block?.queryNo == latestQueryNo || latestKeepsSelection)
    }

    // MARK: scope

    /// Enters `newScope`, clearing the query, block and pending actions; starts a search when the
    /// scope lists items on an empty query (clipboard and plugin scopes).
    public func enter(_ newScope: SessionScope) {
        clearRecall()
        isUnselected = false
        isLinkBlock = false
        scope = newScope
        text = ""
        block = nil
        homeSections = nil
        selection = 0
        heldItemKey = nil
        clearPendingEnter()
        clearPendingActions()
        if newScope != .files {
            runSearch(keepSelection: false)
        }
        delegate?.sessionDidReload(self)
    }

    /// Leaves the active non-root scope back to the root empty state.
    public func leaveScope() {
        guard scope != .root else { return }
        clearRecall()
        if scope.plugin != nil {
            pluginStatus = nil
        }
        scope = .root
        textChanged("")
    }

    // MARK: selection

    /// Moves the selection by `delta` without wrapping. Returns true when it moved.
    @discardableResult
    public func moveSelection(by delta: Int) -> Bool {
        let count = rowCount
        guard count > 0, !rowsCovered else { return false }
        if isUnselected {
            isUnselected = false
            selection = 0
            selectionTouched = true
            delegate?.session(self, didMoveSelectionTo: 0, title: block?.row(at: 0)?.title)
            return true
        }
        let target = min(max(selection + delta, 0), count - 1)
        guard target != selection else { return false }
        selection = target
        selectionTouched = true
        if heldItemKey != nil {
            heldItemKey = selectedItemKey()
        }
        delegate?.session(self, didMoveSelectionTo: target, title: block?.row(at: target)?.title)
        return true
    }

    /// Jumps the selection using `ListJumps` rules. Returns true only when the selection moved.
    @discardableResult
    public func jump(_ key: ListJumpKey, visibleRows: Int) -> Bool {
        let count = rowCount
        guard count > 0, !rowsCovered, !isUnselected else { return false }
        let parts = ListJumps.partCounts(
            rowCount: count, scope: scope, home: homeSections, search: searchSections)
        guard
            let target = ListJumps.destination(
                parts: parts, visibleRows: visibleRows, selection: selection, key: key),
            target != selection
        else { return false }
        selection = target
        selectionTouched = true
        if heldItemKey != nil {
            heldItemKey = selectedItemKey()
        }
        delegate?.session(self, didMoveSelectionTo: target, title: block?.row(at: target)?.title)
        return true
    }

    /// Steps backward into recent root searches when ↑ cannot move the selection. Starts only from
    /// an empty root field; returns the recalled text when the field should update.
    public func recallOlder() -> String? {
        guard scope == .root, !rowsCovered, !isLinkBlock else { return nil }
        if let index = recallIndex {
            guard text == recalledText else { return nil }
            let next = index + 1
            guard next < recallHistory.count else { return nil }
            recallIndex = next
            return applyRecall(recallHistory[next])
        }
        guard text.isEmpty else { return nil }
        let history = (try? core.queryHistory()) ?? []
        guard !history.isEmpty else { return nil }
        recallHistory = history
        recallIndex = 0
        return applyRecall(history[0])
    }

    /// Steps forward through recalled root searches when ↓ cannot move the selection, returning ""
    /// when stepping past the newest entry.
    public func recallNewer() -> String? {
        guard scope == .root, !rowsCovered, let index = recallIndex, text == recalledText else {
            return nil
        }
        if index > 0 {
            let next = index - 1
            recallIndex = next
            return applyRecall(recallHistory[next])
        }
        clearRecall()
        textChanged("")
        return ""
    }

    private func applyRecall(_ query: String) -> String {
        recalledText = query
        isApplyingRecall = true
        textChanged(query)
        isApplyingRecall = false
        return query
    }

    private func clearRecall() {
        recallHistory = []
        recallIndex = nil
        recalledText = nil
    }

    /// A click selected `row` (the table's own selection, copied in).
    public func select(row: Int) {
        guard row >= 0, row < rowCount, !rowsCovered else { return }
        isUnselected = false
        selection = row
        selectionTouched = true
        if heldItemKey != nil {
            heldItemKey = selectedItemKey()
        }
    }

    /// The selected row, if the list shows one.
    public var selectedRow: ResultRow? {
        rowCount > 0 && !rowsCovered && !isUnselected ? block?.row(at: selection) : nil
    }

    /// The item key of the selected row, resolved by the core; nil when the block is stale.
    public func selectedItemKey() -> String? {
        guard let block, rowCount > 0, !rowsCovered, !isUnselected else { return nil }
        return try? core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32(selection))
    }

    /// The selected row as the core names it, nil without a shown row. Block numbers are never
    /// reused within a process, so equal references mean the same row of the same block.
    public var selectedRowRef: RowRef? {
        guard let block, rowCount > 0, !rowsCovered, !isUnselected else { return nil }
        return RowRef(queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32(selection))
    }

    /// The core's action list of `ref`; nil when the core no longer resolves it (a newer block, or
    /// the core is closing).
    public func rowActions(_ ref: RowRef) -> [RowAction]? {
        try? core.rowActions(queryNo: ref.queryNo, blockNo: ref.blockNo, row: ref.row)
    }

    // MARK: activation

    /// Enter (`.primary`), ⌘Enter (`.alternate`) or a double click. Without the latest query's
    /// block it waits for it (bounded), so the key is never dropped.
    public func activate(pick: Pick = .primary) {
        if rowsCovered || isUnselected { return }
        if queryIsEmpty, !showsHome, !isLinkBlock, scope == .root { return }
        if queryIsEmpty, scope == .files { return }
        guard let used = block, used.queryNo >= latestQueryNo else {
            setPendingEnter(pick: pick)
            return
        }
        guard used.count > 0 else { return }
        activate(used, pick: pick, retryOnNewer: true)
    }

    private func activate(_ used: RowBlock, pick: Pick, retryOnNewer: Bool) {
        let row = min(selection, used.count - 1)
        let shown = used.row(at: row)
        // Only panel-eligible quicklinks expose an alternate action; older or non-panel rows keep
        // ⌘Enter inert even though the core still resolves a link for them.
        if pick == .alternate, let shown, shown.kind == ResultRow.quicklinkKind {
            let ref = RowRef(queryNo: used.queryNo, blockNo: used.blockNo, row: UInt32(row))
            if let actions = rowActions(ref),
                !actions.contains(where: { $0.kind == .activate && $0.pick == .alternate })
            {
                return
            }
        }
        if let shown, shown.kind == ResultRow.screenshotKind, !shown.iconKey.isEmpty {
            let stat = diskStat
            let isDataless = withMaterializationOff { stat.lstat(shown.iconKey)?.isDataless == true }
            if isDataless {
                reportActivationError(FileActionText.notDownloaded)
                return
            }
        }
        let action: FlashAction
        do {
            action = try core.activate(queryNo: used.queryNo, blockNo: used.blockNo, row: UInt32(row), pick: pick)
        } catch  where error.kind == .notFound {
            if isLinkBlock {
                log.write(.info, "a link row is gone")
                return
            }
            if homeSections != nil, used === block {
                // A newer query took the empty window's place; an empty query never gets a
                // results event, so the block is built again and the pick tried once more. The
                // core says NOT_FOUND for an item that left its data too, and then the same index
                // names another item (perhaps a system command), so the retry needs the same row.
                guard retryOnNewer, loadHome(keepSelection: true), let fresh = block,
                    fresh.count > 0, fresh.row(at: min(selection, fresh.count - 1)) == shown
                else {
                    log.write(.info, "an empty-window row is gone")
                    delegate?.sessionDidReload(self)
                    return
                }
                delegate?.sessionDidReload(self)
                activate(fresh, pick: pick, retryOnNewer: false)
            } else if retryOnNewer, let current = block, current !== used, current.queryNo == latestQueryNo,
                current.count > 0
            {
                // A newer block of the latest query arrived between the read and the call.
                activate(current, pick: pick, retryOnNewer: false)
            } else {
                // A stale block, or the item left the data: answer the key from a fresh block.
                if scope.plugin != nil, heldItemKey == nil {
                    heldItemKey = selectedItemKey()
                }
                setPendingEnter(pick: pick)
                runSearch(keepSelection: true)
            }
            return
        } catch {
            log.write(.error, "activate failed: \(error.kind)")
            if scope == .screenshots, error.kind == .invalidArgument, !error.message.isEmpty {
                reportActivationError(error.message)
            }
            return
        }
        perform(action, row: shown)
    }

    private func reportActivationError(_ message: String) {
        onActivationError?(message)
        delegate?.session(self, didFailActivation: message)
    }

    private func perform(_ action: FlashAction, row: ResultRow?) {
        guard case .openApp(let path) = action else {
            delegate?.session(self, perform: action, row: row)
            return
        }
        delegate?.session(self, willOpenAppAt: path, stableID: row?.iconKey ?? "")
        performer.openApplication(at: path) { [weak self] error in
            guard let self else { return }
            if let error {
                self.log.write(.error, "opening an app failed: \(type(of: error))")
            }
            self.delegate?.session(self, didOpenAppAt: path, error: error)
        }
    }

    /// Arms the ⌘K wait for the latest query.
    public func waitForActions() {
        guard !isUnselected else { return }
        pendingActions = true
        pendingActionsQueryNo = latestQueryNo
        pendingActionsTimeout?.cancel()
        pendingActionsTimeout = scheduler.schedule(after: Self.pendingEnterTimeout) { [weak self] in
            self?.clearPendingActions()
        }
    }

    /// True once, for the held block when it belongs to the query the wait was armed on and has
    /// rows; the wait ends then, and a block of that query with no rows ends it too.
    public func takePendingActions() -> Bool {
        guard pendingActions, let block, block.queryNo == pendingActionsQueryNo else { return false }
        clearPendingActions()
        return block.count > 0
    }

    public func clearPendingActions() {
        pendingActions = false
        pendingActionsTimeout?.cancel()
        pendingActionsTimeout = nil
    }

    private func setPendingEnter(pick: Pick) {
        hasPendingEnter = true
        pendingPick = pick
        pendingTimeout?.cancel()
        pendingTimeout = scheduler.schedule(after: Self.pendingEnterTimeout) { [weak self] in
            guard let self, self.hasPendingEnter else { return }
            self.hasPendingEnter = false
            self.log.write(
                .info, "Enter dropped: no results within \(Int(Self.pendingEnterTimeout.timeInterval * 1000)) ms")
        }
    }

    private func clearPendingEnter() {
        hasPendingEnter = false
        pendingTimeout?.cancel()
        pendingTimeout = nil
    }

    // MARK: hide

    /// Every hide clears the query, drops the block (it is freed), resets the selection and
    /// returns to the root scope. With `keepingHome`, an empty window that is on screen stays held
    /// until the next empty-window build replaces it (still the one block held).
    public func clear(keepingHome: Bool = false) {
        let keep = keepingHome && showsHome && isExpanded
        isUnselected = false
        isLinkBlock = false
        text = ""
        if !keep {
            block = nil
            homeSections = nil
        }
        selection = 0
        pluginStatus = nil
        heldItemKey = nil
        scope = .root
        latestKeepsSelection = false
        clearRecall()
        clearPendingEnter()
        clearPendingActions()
    }
}
