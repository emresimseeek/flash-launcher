import AppKit
import FlashCore
import SwiftUI

/// Hosts active plugin views (Detail, Reading, Form, Grid, Agenda) inside the launcher's list area
/// and reacts to `.showPage`, `.pageState`, and `.pluginImage` core events.
@MainActor
public final class PluginPageHost {
    public struct ActivePage: Equatable, Sendable {
        public let plugin: String
        public let pageNo: UInt32
        public let info: PageInfo
    }

    private let core: any CoreClient
    private let readBlockLayout: (UInt64, UInt64) -> (BlockLayoutInfo, [LayoutRecord])?
    public let imageLoader: PluginImageLoader
    public let richUI = PluginRichOverlayController()
    private weak var container: NSView?
    private weak var mountedContent: PanelContentView?
    private var hostedView: NSView?
    private var isOverlaySuspended = false
    private var activeGrid: PluginGridView?
    private var activeDashboard: PluginDashboardView?
    private var activeTranslator: TranslatorSurfaceView?
    private var activePdfStudio: PdfStudioSurfaceView?
    private var activeConnect: PluginConnectSurfaceView?
    private var activeConnectPluginId: String?
    private var activeDocument: DocumentPane?
    private var activeFormModel: PluginFormModel?
    public private(set) var activePage: ActivePage?
    public private(set) var currentWindowPreset: WindowPreset = .default
    private var activeLayoutPlugin: String?

    public var onEnterListPage: (@MainActor (String) -> Void)?
    public var onActivateGridRow: (@MainActor (Int) -> Void)?
    public var onActivateHostedRow: (@MainActor (Int) -> Void)?
    public var onMultilineTextChange: (@MainActor (String) -> Void)?
    public var onMultilineEscape: (@MainActor () -> Void)?
    public var onOverlayDismissed: (@MainActor () -> Void)?
    public var onRequestFocusSearchField: (@MainActor () -> Void)?
    public var onRequestClearSearchField: (@MainActor () -> Void)?
    public var onStudioToast: (@MainActor (String) -> Void)?
    public var onOpenPdfToolsMenu: (@MainActor () -> Void)?
    public var onPdfDocumentStateChange: (@MainActor () -> Void)?
    public var onConnectSignIn: (@MainActor (String) -> Void)?
    public var onConnectSaveToken: (@MainActor (String, String) -> Void)?
    public var onConnectOpenSettings: (@MainActor (String) -> Void)?

    public var hasInteractiveLayout: Bool {
        activeGrid != nil || activeDashboard != nil || activeTranslator != nil
            || activePdfStudio != nil || activeConnect != nil
    }

    public var isPdfStudioActive: Bool { activePdfStudio != nil }
    public var isConnectSurfaceActive: Bool { activeConnect != nil }

    public func pdfStudioFooterState(hasQuery: Bool) -> (enterTitle: String?, alternate: String?) {
        guard let pdf = activePdfStudio else { return (nil, nil) }
        if pdf.document == nil {
            return ("Open PDF", nil)
        }
        if hasQuery, !pdf.searchMatches.isEmpty {
            return ("Next Match", nil)
        }
        return (nil, "Save As… \u{2318}S")
    }

    public convenience init(core: Core) {
        self.init(
            core: core,
            openImage: { [core] plugin, imageRef in
                try? core.pluginImageOpen(plugin: plugin, imageRef: imageRef)
            },
            readBlockLayout: { [core] queryNo, blockNo in
                try? core.blockLayout(queryNo: queryNo, blockNo: blockNo)
            }
        )
    }

    public init(
        core: any CoreClient,
        openImage: @escaping PluginImageLoader.OpenHandler = { _, _ in nil },
        readBlockLayout: @escaping (UInt64, UInt64) -> (BlockLayoutInfo, [LayoutRecord])? = { _, _ in nil }
    ) {
        self.core = core
        self.readBlockLayout = readBlockLayout
        self.imageLoader = PluginImageLoader(openImage: openImage)
    }

    /// Presents or dismisses `(plugin, pageNo)` in `content`'s list area.
    public func showPage(plugin: String, pageNo: UInt32, in content: PanelContentView) {
        if pageNo == 0 {
            dismissOverlay()
            return
        }
        guard let (info, payload) = try? core.pageGet(plugin: plugin, pageNo: pageNo) else {
            dismissOverlay()
            return
        }
        activePage = ActivePage(plugin: plugin, pageNo: pageNo, info: info)
        switch info.kind {
        case .list:
            clearHostedView()
            onEnterListPage?(plugin)
        case .detail, .reading:
            let runs: [DocRun] =
                if case .document(let doc) = payload { doc } else { [] }
            let pane = DocumentPane()
            pane.onOpenLink = { url in
                NSWorkspace.shared.open(url)
            }
            pane.show(runs: runs)
            activeDocument = pane
            activeFormModel = nil
            activeGrid = nil
            activeDashboard = nil
            mount(pane, in: content)
        case .form:
            let records: [FormRecord] =
                if case .form(let form) = payload { form } else { [] }
            let model = PluginFormModel(records: records)
            activeFormModel = model
            activeDocument = nil
            activeGrid = nil
            activeDashboard = nil
            let view = PluginFormView(
                model: model,
                onSubmit: { [weak self] in
                    self?.submitActiveForm()
                },
                onSuggest: { [weak self] fieldNo, text in
                    self?.requestSuggest(fieldNo: fieldNo, text: text)
                },
                onPickFiles: { [weak self, weak content] fieldNo in
                    self?.pickAttachments(fieldNo: fieldNo, window: content?.window)
                },
                onCancel: { [weak self, weak content] in
                    guard let self, let content else { return }
                    _ = self.closeActivePage(in: content)
                },
                showSubmitBar: true
            )
            let hosting = NSHostingView(rootView: view)
            mount(hosting, in: content, aboveFooter: true)
        }
    }

    /// Applies grid, dashboard, agenda, or list layout metadata for a delivered plugin block.
    /// Row details are decoded lazily only when needed by the active layout.
    public func applyBlockLayout(
        plugin: String,
        queryNo: UInt64,
        blockNo: UInt64,
        rowCount: Int,
        queryText: String = "",
        titleAt: (Int) -> String?,
        subtitleAt: (Int) -> String? = { _ in nil },
        accessoryAt: (Int) -> String? = { _ in nil },
        in content: PanelContentView
    ) {
        guard let (info, records) = readBlockLayout(queryNo, blockNo) else {
            return
        }
        activeLayoutPlugin = plugin
        currentWindowPreset = info.windowPreset
        let rich = PluginRichUIState(info: info, records: records)
        richUI.onHeroActivated = { [weak self] row in
            self?.onActivateHostedRow?(row)
        }
        switch info.kind {
        case .grid:
            richUI.clear()
            activeDashboard = nil
            activeTranslator = nil
            activePdfStudio = nil
            let itemByRow = Dictionary(
                records.filter { $0.kind == .item }.map { (Int($0.row), $0) },
                uniquingKeysWith: { first, _ in first }
            )
            var cells: [PluginGridCell] = []
            cells.reserveCapacity(rowCount)
            for idx in 0..<rowCount {
                if let title = titleAt(idx) {
                    let rec = itemByRow[idx]
                    let firstBadge = rich.badgesByRow[idx]?.first?.text
                    cells.append(
                        PluginGridCell(
                            rowIndex: idx,
                            title: title,
                            imageRef: (!info.cellSwatch && !info.cellGlyph) ? rec?.imageRef : nil,
                            swatchHex: info.cellSwatch ? rec?.imageRef : nil,
                            isLightInk: rec?.isLightInk ?? false,
                            glyph: info.cellGlyph ? rec?.text : nil,
                            subtitle: subtitleAt(idx) ?? "",
                            accessory: accessoryAt(idx) ?? "",
                            badgeText: firstBadge
                        ))
                }
            }
            let grid = activeGrid ?? PluginGridView()
            grid.onSelect = { [weak self] row in
                self?.onActivateGridRow?(row)
            }
            grid.onActivate = { [weak self] row in
                self?.onActivateHostedRow?(row)
            }
            grid.onFilterSelect = { [weak self] value in
                self?.richUI.onFilterSelected?(value)
            }
            grid.onFooterMetaChange = { [weak content] text, hex in
                content?.setFooterLeading(text, swatchHex: hex)
            }
            grid.show(
                plugin: plugin,
                layout: info,
                cells: cells,
                selectedIndex: 0,
                loader: imageLoader,
                filterOptions: rich.filterOptions
            )
            if let syncedIdx = grid.selectedIndex, cells.indices.contains(syncedIdx) {
                onActivateGridRow?(cells[syncedIdx].rowIndex)
            }
            activeGrid = grid
            activeDocument = nil
            activeFormModel = nil
            mount(grid, in: content, aboveFooter: true)
        case .dashboard:
            richUI.clear()
            activeGrid = nil
            activeTranslator = nil
            activePdfStudio = nil
            var items: [PluginDashboardItem] = []
            items.reserveCapacity(rowCount)
            for idx in 0..<rowCount {
                if let title = titleAt(idx) {
                    items.append(
                        PluginDashboardItem(
                            rowIndex: idx,
                            title: title,
                            subtitle: subtitleAt(idx) ?? "",
                            accessory: accessoryAt(idx) ?? "",
                            isHero: rich.heroRow == idx,
                            metric: rich.metricsByRow[idx],
                            sparkline: rich.sparklinesByRow[idx],
                            badges: rich.badgesByRow[idx] ?? [],
                            icon: rich.iconsByRow[idx] ?? ""
                        ))
                }
            }
            let dash = activeDashboard ?? PluginDashboardView()
            dash.onSelect = { [weak self] row in
                self?.onActivateGridRow?(row)
            }
            dash.onActivate = { [weak self] row in
                self?.onActivateHostedRow?(row)
            }
            dash.onFilterSelect = { [weak self] value in
                self?.richUI.onFilterSelected?(value)
            }
            dash.show(
                layout: info,
                items: items,
                visuals: rich.visuals,
                selectedRowIndex: dash.selectedRowIndex,
                filterOptions: rich.filterOptions
            )
            if let syncedRow = dash.selectedRowIndex {
                onActivateGridRow?(syncedRow)
            }
            activeDashboard = dash
            activeDocument = nil
            activeFormModel = nil
            mount(dash, in: content, aboveFooter: true)
        case .agenda:
            activeGrid = nil
            activeDashboard = nil
            if activePage == nil {
                clearHostedView()
            }
            let sections = records.filter { $0.kind == .section }
            if rowCount == 0, !sections.isEmpty {
                richUI.clear()
                let summary = sections.map { "\($0.text): \($0.imageRef.isEmpty ? "No events" : $0.imageRef)" }
                    .joined(separator: "\n")
                let pane = DocumentPane()
                pane.show(runs: [
                    DocRun(
                        block: .paragraph, level: 0, blockNo: 1, style: [],
                        number: 0, text: summary, target: "")
                ])
                activeDocument = pane
                mount(pane, in: content)
            } else {
                let heroItem = makeHeroItem(
                    rich: rich, titleAt: titleAt, subtitleAt: subtitleAt, accessoryAt: accessoryAt)
                richUI.apply(state: rich, rowCount: rowCount, heroItem: heroItem, in: content)
            }
        case .list:
            activeGrid = nil
            activeDashboard = nil
            if rowCount == 1, activePage == nil, titleAt(0) == "Sign in to Notion" {
                richUI.clear()
                activeTranslator = nil
                activePdfStudio = nil
                let connect = activeConnect ?? PluginConnectSurfaceView()
                activeConnectPluginId = plugin
                connect.onSignIn = { [weak self] in self?.onConnectSignIn?(plugin) }
                connect.onSaveToken = { [weak self] token in self?.onConnectSaveToken?(plugin, token) }
                connect.onOpenPortal = {
                    if let url = URL(string: "https://www.notion.so/profile/integrations") {
                        NSWorkspace.shared.open(url)
                    }
                }
                connect.onOpenSettings = { [weak self] in self?.onConnectOpenSettings?(plugin) }
                connect.onRequestFocusSearchField = { [weak self] in self?.onRequestFocusSearchField?() }
                connect.configure(pluginName: "Notion")
                activeConnect = connect
                activeDocument = nil
                activeFormModel = nil
                mount(connect, in: content, aboveFooter: true)
                return
            }
            activeConnect = nil
            activeConnectPluginId = nil
            if let (_, docPage) = rich.visuals.documentPagesByRow.first, activePage == nil {
                richUI.clear()
                activeTranslator = nil
                let studio = activePdfStudio ?? PdfStudioSurfaceView()
                studio.onFooterMetaChange = { [weak content] text in
                    content?.setFooterLeading(text, swatchHex: nil)
                }
                studio.onToast = { [weak self, weak content] message in
                    content?.setFooterLeading(message, swatchHex: nil)
                    self?.onStudioToast?(message)
                }
                studio.onPlaceholderChange = { [weak content] placeholder in
                    content?.setPlaceholder(placeholder)
                }
                studio.onRequestFocusSearchField = { [weak self] in
                    self?.onRequestFocusSearchField?()
                }
                studio.onRequestClearSearchField = { [weak self] in
                    self?.onRequestClearSearchField?()
                }
                studio.onOpenToolsMenu = { [weak self] in
                    self?.onOpenPdfToolsMenu?()
                }
                studio.onDocumentStateChange = { [weak self] in
                    self?.onPdfDocumentStateChange?()
                }
                studio.configure(initialPath: docPage.path, queryText: queryText)
                activePdfStudio = studio
                activeDocument = nil
                activeFormModel = nil
                mount(studio, in: content, aboveFooter: true)
                return
            }
            activePdfStudio = nil
            if info.multilineInput, activePage == nil {
                richUI.clear()
                let isNew = activeTranslator == nil
                let translator = activeTranslator ?? TranslatorSurfaceView()
                translator.onTextChange = { [weak self] text in
                    self?.onMultilineTextChange?(text)
                }
                translator.onFilterSelect = { [weak self] value in
                    self?.richUI.onFilterSelected?(value)
                }
                translator.onActivatePrimary = { [weak self] in
                    self?.onActivateHostedRow?(0)
                }
                translator.onEscape = { [weak self] in
                    self?.onMultilineEscape?()
                }
                translator.configure(
                    queryText: queryText,
                    primaryTitle: rowCount > 0 ? titleAt(0) : nil,
                    primarySubtitle: rowCount > 0 ? subtitleAt(0) : nil,
                    secondaryTitle: rowCount > 1 ? titleAt(1) : nil,
                    filterOptions: rich.filterOptions
                )
                activeTranslator = translator
                activeDocument = nil
                activeFormModel = nil
                mount(translator, in: content, aboveFooter: true)
                if isNew {
                    translator.focusEditorIfNeeded()
                }
                return
            }
            activeTranslator = nil
            if activePage == nil {
                clearHostedView()
            }
            let heroItem = makeHeroItem(rich: rich, titleAt: titleAt, subtitleAt: subtitleAt, accessoryAt: accessoryAt)
            richUI.apply(state: rich, rowCount: rowCount, heroItem: heroItem, in: content)
        }
    }

    private func makeHeroItem(
        rich: PluginRichUIState,
        titleAt: (Int) -> String?,
        subtitleAt: (Int) -> String?,
        accessoryAt: (Int) -> String?
    ) -> PluginDashboardItem? {
        guard let idx = rich.heroRow, let title = titleAt(idx) else { return nil }
        return PluginDashboardItem(
            rowIndex: idx,
            title: title,
            subtitle: subtitleAt(idx) ?? "",
            accessory: accessoryAt(idx) ?? "",
            isHero: true,
            metric: rich.metricsByRow[idx],
            sparkline: rich.sparklinesByRow[idx],
            badges: rich.badgesByRow[idx] ?? [],
            icon: rich.iconsByRow[idx] ?? ""
        )
    }

    /// Routes 2D arrow navigation to `PdfStudioSurfaceView`, `PluginGridView`, or `PluginDashboardView`.
    public func handleArrowCommand(_ commandSelector: Selector, textView: NSTextView, fieldIsEmpty: Bool) -> Bool {
        if let pdf = activePdfStudio {
            if pdf.document == nil {
                switch commandSelector {
                case #selector(NSResponder.moveUp(_:)):
                    return pdf.moveRecentSelection(by: -1)
                case #selector(NSResponder.moveDown(_:)):
                    return pdf.moveRecentSelection(by: 1)
                default:
                    return false
                }
            }
            switch commandSelector {
            case #selector(NSResponder.moveUp(_:)):
                if !fieldIsEmpty, pdf.stepSearchMatch(delta: -1) { return true }
                return fieldIsEmpty ? pdf.stepPage(delta: -1) : false
            case #selector(NSResponder.moveDown(_:)):
                if !fieldIsEmpty, pdf.stepSearchMatch(delta: 1) { return true }
                return fieldIsEmpty ? pdf.stepPage(delta: 1) : false
            case #selector(NSResponder.moveLeft(_:)) where fieldIsEmpty:
                return pdf.stepPage(delta: -1)
            case #selector(NSResponder.moveRight(_:)) where fieldIsEmpty:
                return pdf.stepPage(delta: 1)
            default:
                return false
            }
        }
        guard activeGrid != nil || activeDashboard != nil else { return false }
        let move: (Int, Int) -> Void = { [weak self] rowDelta, colDelta in
            if let grid = self?.activeGrid {
                grid.moveSelection(rowDelta: rowDelta, colDelta: colDelta)
            } else if let dash = self?.activeDashboard {
                dash.moveSelection(rowDelta: rowDelta, colDelta: colDelta)
            }
        }
        switch commandSelector {
        case #selector(NSResponder.moveUp(_:)):
            move(-1, 0)
            return true
        case #selector(NSResponder.moveDown(_:)):
            move(1, 0)
            return true
        case #selector(NSResponder.moveLeft(_:)):
            let atStart = textView.selectedRange().location == 0 && textView.selectedRange().length == 0
            if fieldIsEmpty || atStart {
                move(0, -1)
                return true
            }
            return false
        case #selector(NSResponder.moveRight(_:)):
            let end = (textView.string as NSString).length
            let atEnd = textView.selectedRange().location == end && textView.selectedRange().length == 0
            if fieldIsEmpty || atEnd {
                move(0, 1)
                return true
            }
            return false
        default:
            return false
        }
    }

    /// Applies live query text directly to PDF Studio (Recent PDF filter or in-PDF text search).
    public func applyPdfStudioSearch(_ query: String) {
        activePdfStudio?.applySearchQuery(query)
    }

    public func handlePdfStudioEnter(hasQuery: Bool) -> Bool {
        activePdfStudio?.handleEnterKey(hasQuery: hasQuery) ?? false
    }

    public func handlePdfStudioEscape(hasQuery: Bool) -> Bool {
        activePdfStudio?.handleEscapeKey(hasQuery: hasQuery) ?? false
    }

    public func handlePdfStudioShortcut(_ shortcut: Shortcut) -> Bool {
        activePdfStudio?.handleShortcut(shortcut) ?? false
    }

    public func handlePdfStudioZoomKey(characters: String?) -> Bool {
        activePdfStudio?.handleZoomKey(characters: characters) ?? false
    }

    public func pdfStudioActions() -> [PdfStudioSurfaceView.StudioActionSpec] {
        activePdfStudio?.studioActions() ?? []
    }

    @discardableResult
    public func performPdfStudioAction(id: String) -> Bool {
        activePdfStudio?.performStudioAction(id: id) ?? false
    }

    /// Cycles top filter tabs via keyboard Tab / Shift+Tab inside dashboards.
    @discardableResult
    public func cycleDashboardFilterTab(delta: Int) -> Bool {
        activeDashboard?.cycleFilterTab(delta: delta) ?? false
    }

    @discardableResult
    public func focusConnectTokenField() -> Bool {
        guard let connect = activeConnect else { return false }
        connect.focusTokenField()
        return true
    }

    @discardableResult
    public func triggerConnectSignIn() -> Bool {
        guard let connect = activeConnect, let pluginId = activeConnectPluginId else { return false }
        _ = connect
        onConnectSignIn?(pluginId)
        return true
    }

    public func showConnectStatus(_ note: String?, focusToken: Bool = false) {
        activeConnect?.showStatus(note)
        if focusToken {
            activeConnect?.focusTokenField()
        }
    }

    /// Updates the active form page when `Event::PageState` arrives from the core.
    public func handlePageState(plugin: String, pageNo: UInt32) {
        guard let active = activePage,
            active.plugin == plugin,
            active.pageNo == pageNo,
            let model = activeFormModel
        else {
            return
        }
        if let records = try? core.pageState(plugin: plugin, pageNo: pageNo) {
            model.apply(state: records)
        }
    }

    /// Refreshes cached images when `Event::PluginImage` arrives from the core.
    public func handlePluginImage(plugin: String, imageRef: String) {
        imageLoader.invalidate(plugin: plugin, imageRef: imageRef)
        if activeLayoutPlugin == plugin {
            activeGrid?.reloadImages()
        }
    }

    /// Dismisses any hosted page or grid overlay and restores the standard list view.
    public func dismissOverlay() {
        let hadPage = activePage != nil
        activePage = nil
        activeFormModel = nil
        activeDocument = nil
        activeGrid = nil
        activeDashboard = nil
        activeTranslator = nil
        activePdfStudio = nil
        activeConnect = nil
        activeConnectPluginId = nil
        currentWindowPreset = .default
        richUI.clear()
        clearHostedView()
        if hadPage {
            onOverlayDismissed?()
        }
    }

    /// Closes the active page in the core and restores `newTop` when non-zero, else dismisses.
    @discardableResult
    public func closeActivePage(in content: PanelContentView) -> Bool {
        guard let active = activePage else { return false }
        let newTop = (try? core.pageClose(plugin: active.plugin, pageNo: active.pageNo)) ?? 0
        if newTop != 0 {
            showPage(plugin: active.plugin, pageNo: newTop, in: content)
        } else {
            dismissOverlay()
        }
        return true
    }

    /// Submits the currently hosted form page (used by `⌘↵` and the form's primary submit button).
    public func submitActiveForm() {
        guard let active = activePage, let model = activeFormModel else { return }
        let values = model.encodeValues()
        try? core.formSubmit(plugin: active.plugin, pageNo: active.pageNo, values: values)
    }

    private func requestSuggest(fieldNo: UInt32, text: String) {
        guard let active = activePage else { return }
        try? core.formSuggest(plugin: active.plugin, pageNo: active.pageNo, fieldNo: fieldNo, text: text)
    }

    private func pickAttachments(fieldNo: UInt32, window: NSWindow?) {
        guard let model = activeFormModel else { return }
        let field = model.fields.first { $0.fieldNo == fieldNo }
        let allowsMultiple = field?.kind == .filePicker ? (field?.allowMultiple ?? false) : true
        let canChooseFiles = field?.kind == .filePicker ? (field?.canChooseFiles ?? true) : true
        let canChooseDirectories = field?.kind == .filePicker ? (field?.canChooseDirectories ?? false) : false
        PluginFileSaver.pickFiles(
            window: window,
            allowsMultiple: allowsMultiple,
            canChooseFiles: canChooseFiles,
            canChooseDirectories: canChooseDirectories
        ) { paths in
            guard !paths.isEmpty else { return }
            if allowsMultiple {
                var current = model.attachmentPaths[fieldNo] ?? []
                current.append(contentsOf: paths)
                model.attachmentPaths[fieldNo] = current
            } else {
                model.attachmentPaths[fieldNo] = Array(paths.prefix(1))
            }
            model.isDirty = true
        }
    }

    /// Suspends or restores hosted pages and rich overlays while a higher-priority surface (such as
    /// the in-app web panel) occupies the list area.
    public func setOverlaySuspended(_ suspended: Bool) {
        guard isOverlaySuspended != suspended else { return }
        isOverlaySuspended = suspended
        hostedView?.isHidden = suspended
        richUI.setSuspended(suspended || hostedView != nil)
    }

    private func mount(_ view: NSView, in content: PanelContentView, aboveFooter: Bool = false) {
        if hostedView === view {
            content.showsHostedPage = true
            mountedContent = content
            view.isHidden = isOverlaySuspended
            richUI.setSuspended(true)
            return
        }
        clearHostedView()
        let hostParent = content.scroll.superview ?? content
        view.translatesAutoresizingMaskIntoConstraints = false
        if content.bottomScrim.superview === hostParent {
            hostParent.addSubview(view, positioned: .below, relativeTo: content.bottomScrim)
        } else {
            hostParent.addSubview(view)
        }
        let topOffset = PanelMetrics.listTop
        let bottomOffset = aboveFooter ? -PanelMetrics.footerHeight : CGFloat.zero
        NSLayoutConstraint.activate([
            view.leadingAnchor.constraint(equalTo: hostParent.leadingAnchor),
            view.trailingAnchor.constraint(equalTo: hostParent.trailingAnchor),
            view.topAnchor.constraint(equalTo: hostParent.topAnchor, constant: topOffset),
            view.bottomAnchor.constraint(equalTo: hostParent.bottomAnchor, constant: bottomOffset),
        ])
        container = hostParent
        mountedContent = content
        hostedView = view
        view.isHidden = isOverlaySuspended
        content.showsHostedPage = true
        richUI.setSuspended(true)
    }

    private func clearHostedView() {
        hostedView?.removeFromSuperview()
        hostedView = nil
        mountedContent?.showsHostedPage = false
        mountedContent?.setFooterLeading(nil, swatchHex: nil)
        mountedContent = nil
        richUI.setSuspended(isOverlaySuspended)
    }
}

/// SwiftUI wrapper around `DocumentPane` for rendering a plugin's compiled `help.md` in Settings.
public struct PluginHelpDocumentView: NSViewRepresentable {
    private let runs: [DocRun]

    public init(runs: [DocRun]) {
        self.runs = runs
    }

    public func makeNSView(context: Context) -> DocumentPane {
        let pane = DocumentPane()
        pane.onOpenLink = { url in
            NSWorkspace.shared.open(url)
        }
        pane.show(runs: runs)
        return pane
    }

    public func updateNSView(_ nsView: DocumentPane, context: Context) {
        nsView.show(runs: runs)
    }
}
