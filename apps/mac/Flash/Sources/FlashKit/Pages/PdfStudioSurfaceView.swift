import AppKit
import FlashCore
import PDFKit
import UniformTypeIdentifiers

/// Interactive, keyboard-first native Apple `PDFKit` Studio hosted inside Flash for API 1.14
/// `documentPage` plugins: instant Recent PDFs browser with live preview, drag-and-drop, full
/// `PDFView` canvas, live in-PDF text search, thumbnail rail, rotate, reorder, duplicate, delete,
/// merge, split range, watermark/stamp, metadata editor, text copy, 2x PNG export, print, and save.
@MainActor
public final class PdfStudioSurfaceView: NSView {
    public struct RecentPdfItem: Equatable {
        public let url: URL
        public let name: String
        public let folderLabel: String
        public let sizeLabel: String
        public let modifiedDate: Date
    }

    public struct StudioActionSpec {
        public let id: String
        public let title: String
        public let shortcut: Shortcut?
        public let destructive: Bool
    }

    public static let studioSentinelPath = "studio://open"

    public var onFooterMetaChange: (@MainActor (String?) -> Void)?
    public var onToast: (@MainActor (String) -> Void)?
    public var onPlaceholderChange: (@MainActor (String) -> Void)?
    public var onRequestFocusSearchField: (@MainActor () -> Void)?
    public var onRequestClearSearchField: (@MainActor () -> Void)?
    public var onOpenToolsMenu: (@MainActor () -> Void)?
    public var onDocumentStateChange: (@MainActor () -> Void)?

    public internal(set) var document: PDFDocument?
    public internal(set) var sourceURL: URL?
    public internal(set) var isModified = false
    public internal(set) var currentPageIndex: Int = 0
    public internal(set) var isThumbnailRailVisible = false
    var thumbRailWidthConstraint: NSLayoutConstraint?
    public internal(set) var recentPdfs: [RecentPdfItem] = []
    public internal(set) var filteredRecents: [RecentPdfItem] = []
    public internal(set) var selectedRecentIndex: Int = 0
    var recentThumbCache: [URL: (image: NSImage, pages: Int, sizeText: String)] = [:]
    var hasLoadedRecents = false
    var lastQueryText: String = ""

    var searchMatches: [PDFSelection] = []
    var currentMatchIndex: Int = 0

    enum ActiveDrawer {
        case none
        case stamp
        case metadata
        case splitRange
        case goToPage
    }
    var activeDrawer: ActiveDrawer = .none

    // Toolbar + collapsible drawers
    let toolbar = NSView()
    let toolbarDivider = NSView()
    let backToRecentsBtn = NSButton()
    let sidebarToggleBtn = NSButton()
    let fileNameLabel = NSTextField(labelWithString: "")
    let searchMatchBadge = NSTextField(labelWithString: "")
    let prevPageBtn = NSButton()
    let pageCounterLabel = NSTextField(labelWithString: "")
    let nextPageBtn = NSButton()
    let zoomOutBtn = NSButton()
    let zoomFitBtn = NSButton()
    let zoomInBtn = NSButton()
    let rotateBtn = NSButton()
    let splitBtn = NSButton()
    let stampBtn = NSButton()
    let moreToolsBtn = NSButton()
    let saveBtn = NSButton()

    let drawerBar = NSView()
    let drawerDivider = NSView()
    var drawerHeightConstraint: NSLayoutConstraint?
    let stampField = NSTextField()
    let stampScopePopup = NSPopUpButton(frame: .zero, pullsDown: false)
    let stampApplyBtn = NSButton()
    let metaTitleField = NSTextField()
    let metaAuthorField = NSTextField()
    let metaSubjectField = NSTextField()
    let metaApplyBtn = NSButton()
    let splitRangeField = NSTextField()
    let splitApplyBtn = NSButton()
    let goToPageField = NSTextField()
    let goToPageApplyBtn = NSButton()

    // Main PDF workspace
    let workspaceContainer = NSView()
    let thumbScroll = NSScrollView()
    let thumbStack: NSStackView = FlippedLyricsStackView()
    let railDivider = NSView()
    let pdfView = PDFView()
    var thumbCards: [NSView] = []

    // Keyboard-first Home / Recent PDFs + Live Preview + Drop Zone
    let emptyContainer = NSView()
    let recentHeaderLabel = NSTextField(labelWithString: "RECENT PDFs")
    let recentCountBadge = NSTextField(labelWithString: "")
    let recentScroll = NSScrollView()
    let recentStack: NSStackView = FlippedLyricsStackView()
    var recentRowViews: [NSView] = []
    let emptySplitDivider = NSView()
    let previewPane = NSView()
    let previewThumbBox = NSView()
    let previewThumbImage = NSImageView()
    let previewTitleLabel = NSTextField(labelWithString: "Drop a PDF or pick from recents")
    let previewMetaLabel = NSTextField(labelWithString: "Press ↵ to open · ⌘O Browse · ⌘M Merge")
    let dropOpenBtn = NSButton()
    let dropMergeBtn = NSButton()
    private var pageObserver: NSObjectProtocol?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupViews()
        registerForDraggedTypes([.fileURL])
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        wantsLayer = true
        setAccessibilityIdentifier("flash.pdf.studio")

        setupToolbar()
        setupDrawerBar()
        setupWorkspace()
        setupEmptyHomeView()

        addSubview(toolbar)
        addSubview(toolbarDivider)
        addSubview(drawerBar)
        addSubview(drawerDivider)
        addSubview(workspaceContainer)
        addSubview(emptyContainer)

        let drawerH = drawerBar.heightAnchor.constraint(equalToConstant: 0)
        drawerHeightConstraint = drawerH

        NSLayoutConstraint.activate([
            toolbar.leadingAnchor.constraint(equalTo: leadingAnchor),
            toolbar.trailingAnchor.constraint(equalTo: trailingAnchor),
            toolbar.topAnchor.constraint(equalTo: topAnchor),
            toolbar.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfToolbarHeight),

            toolbarDivider.leadingAnchor.constraint(equalTo: leadingAnchor),
            toolbarDivider.trailingAnchor.constraint(equalTo: trailingAnchor),
            toolbarDivider.topAnchor.constraint(equalTo: toolbar.bottomAnchor),
            toolbarDivider.heightAnchor.constraint(equalToConstant: PanelMetrics.dividerWidth),

            drawerBar.leadingAnchor.constraint(equalTo: leadingAnchor),
            drawerBar.trailingAnchor.constraint(equalTo: trailingAnchor),
            drawerBar.topAnchor.constraint(equalTo: toolbarDivider.bottomAnchor),
            drawerH,

            drawerDivider.leadingAnchor.constraint(equalTo: leadingAnchor),
            drawerDivider.trailingAnchor.constraint(equalTo: trailingAnchor),
            drawerDivider.topAnchor.constraint(equalTo: drawerBar.bottomAnchor),
            drawerDivider.heightAnchor.constraint(equalToConstant: PanelMetrics.dividerWidth),

            workspaceContainer.leadingAnchor.constraint(equalTo: leadingAnchor),
            workspaceContainer.trailingAnchor.constraint(equalTo: trailingAnchor),
            workspaceContainer.topAnchor.constraint(equalTo: drawerDivider.bottomAnchor),
            workspaceContainer.bottomAnchor.constraint(equalTo: bottomAnchor),

            emptyContainer.leadingAnchor.constraint(equalTo: leadingAnchor),
            emptyContainer.trailingAnchor.constraint(equalTo: trailingAnchor),
            emptyContainer.topAnchor.constraint(equalTo: topAnchor),
            emptyContainer.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])

        pageObserver = NotificationCenter.default.addObserver(
            forName: .PDFViewPageChanged, object: pdfView, queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.syncCurrentPageFromPDFView()
            }
        }

        applyPalette()
        refreshDocumentUI()
    }

    private func setupToolbar() {
        toolbar.wantsLayer = true
        toolbar.translatesAutoresizingMaskIntoConstraints = false
        toolbarDivider.wantsLayer = true
        toolbarDivider.translatesAutoresizingMaskIntoConstraints = false

        configureIconButton(
            backToRecentsBtn, symbol: "chevron.backward", tip: "Close PDF & Return to Recents (Esc)",
            action: #selector(closeDocumentClicked))
        configureIconButton(
            sidebarToggleBtn, symbol: "sidebar.left", tip: "Toggle Thumbnails (⌘B)",
            action: #selector(toggleSidebarClicked))

        fileNameLabel.font = SurfaceCraftMetrics.pdfToolbarFont
        fileNameLabel.textColor = FlashColor.textPrimary
        fileNameLabel.lineBreakMode = .byTruncatingMiddle
        fileNameLabel.translatesAutoresizingMaskIntoConstraints = false

        searchMatchBadge.font = SurfaceCraftMetrics.pdfSearchMatchFont
        searchMatchBadge.textColor = FlashColor.accentFill
        searchMatchBadge.isHidden = true
        searchMatchBadge.translatesAutoresizingMaskIntoConstraints = false

        configureIconButton(
            prevPageBtn, symbol: "chevron.left", tip: "Previous Page (←)", action: #selector(prevPageClicked))
        pageCounterLabel.font = SurfaceCraftMetrics.pdfPageBadgeFont
        pageCounterLabel.textColor = FlashColor.textSecondary
        pageCounterLabel.alignment = .center
        pageCounterLabel.translatesAutoresizingMaskIntoConstraints = false
        configureIconButton(
            nextPageBtn, symbol: "chevron.right", tip: "Next Page (→)", action: #selector(nextPageClicked))

        configureIconButton(
            zoomOutBtn, symbol: "minus.magnifyingglass", tip: "Zoom Out (⌘-)", action: #selector(zoomOutClicked))
        configureToolButton(zoomFitBtn, title: "Fit", symbol: nil, action: #selector(zoomFitClicked))
        configureIconButton(
            zoomInBtn, symbol: "plus.magnifyingglass", tip: "Zoom In (⌘+)", action: #selector(zoomInClicked))

        configureToolButton(rotateBtn, title: "Rotate", symbol: "rotate.right", action: #selector(rotateClicked))
        configureToolButton(splitBtn, title: "Split", symbol: "scissors", action: #selector(toggleSplitDrawer))
        configureToolButton(stampBtn, title: "Stamp", symbol: "seal", action: #selector(toggleStampDrawer))
        configureIconButton(
            moreToolsBtn, symbol: "ellipsis.circle", tip: "All PDF Tools (⌘K)",
            action: #selector(moreToolsClicked))
        configurePrimaryButton(
            saveBtn, title: "Save", symbol: "square.and.arrow.down", action: #selector(saveAsClicked))

        let leftStack = NSStackView(views: [backToRecentsBtn, sidebarToggleBtn, fileNameLabel, searchMatchBadge])
        leftStack.orientation = .horizontal
        leftStack.alignment = .centerY
        leftStack.spacing = SurfaceCraftMetrics.pdfToolbarGap
        leftStack.translatesAutoresizingMaskIntoConstraints = false

        let navStack = NSStackView(
            views: [prevPageBtn, pageCounterLabel, nextPageBtn, zoomOutBtn, zoomFitBtn, zoomInBtn])
        navStack.orientation = .horizontal
        navStack.alignment = .centerY
        navStack.spacing = SurfaceCraftMetrics.pdfToolbarGap
        navStack.translatesAutoresizingMaskIntoConstraints = false

        let editStack = NSStackView(views: [rotateBtn, splitBtn, stampBtn, moreToolsBtn, saveBtn])
        editStack.orientation = .horizontal
        editStack.alignment = .centerY
        editStack.spacing = SurfaceCraftMetrics.pdfToolbarGap
        editStack.translatesAutoresizingMaskIntoConstraints = false

        let spacerL = NSView()
        spacerL.translatesAutoresizingMaskIntoConstraints = false
        let spacerR = NSView()
        spacerR.translatesAutoresizingMaskIntoConstraints = false

        let row = NSStackView(views: [leftStack, spacerL, navStack, spacerR, editStack])
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = SurfaceCraftMetrics.pdfToolbarGap
        row.translatesAutoresizingMaskIntoConstraints = false
        toolbar.addSubview(row)

        fileNameLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: toolbar.leadingAnchor, constant: SurfaceCraftMetrics.pdfToolbarPadH),
            row.trailingAnchor.constraint(
                equalTo: toolbar.trailingAnchor, constant: -SurfaceCraftMetrics.pdfToolbarPadH),
            row.centerYAnchor.constraint(equalTo: toolbar.centerYAnchor),
        ])
    }

    private func setupWorkspace() {
        workspaceContainer.translatesAutoresizingMaskIntoConstraints = false

        thumbStack.orientation = .vertical
        thumbStack.alignment = .centerX
        thumbStack.spacing = SurfaceCraftMetrics.pdfThumbGap
        thumbStack.edgeInsets = NSEdgeInsets(
            top: SurfaceCraftMetrics.pdfThumbPad,
            left: SurfaceCraftMetrics.pdfThumbPad,
            bottom: SurfaceCraftMetrics.pdfThumbPad,
            right: SurfaceCraftMetrics.pdfThumbPad
        )
        thumbStack.translatesAutoresizingMaskIntoConstraints = false

        let clip = FlippedClipView()
        clip.drawsBackground = false
        thumbScroll.contentView = clip
        thumbScroll.documentView = thumbStack
        thumbScroll.hasVerticalScroller = true
        thumbScroll.hasHorizontalScroller = false
        thumbScroll.autohidesScrollers = true
        thumbScroll.scrollerStyle = .overlay
        thumbScroll.drawsBackground = false
        thumbScroll.borderType = .noBorder
        thumbScroll.translatesAutoresizingMaskIntoConstraints = false
        thumbScroll.setAccessibilityIdentifier("flash.pdf.thumbnails")

        railDivider.wantsLayer = true
        railDivider.translatesAutoresizingMaskIntoConstraints = false

        pdfView.autoScales = true
        pdfView.displayMode = .singlePageContinuous
        pdfView.displaysPageBreaks = true
        pdfView.translatesAutoresizingMaskIntoConstraints = false
        pdfView.setAccessibilityIdentifier("flash.pdf.canvas")

        workspaceContainer.addSubview(thumbScroll)
        workspaceContainer.addSubview(railDivider)
        workspaceContainer.addSubview(pdfView)

        let railW = thumbScroll.widthAnchor.constraint(equalToConstant: SurfaceCraftMetrics.pdfThumbRailWidth)
        thumbRailWidthConstraint = railW

        NSLayoutConstraint.activate([
            thumbScroll.leadingAnchor.constraint(equalTo: workspaceContainer.leadingAnchor),
            thumbScroll.topAnchor.constraint(equalTo: workspaceContainer.topAnchor),
            thumbScroll.bottomAnchor.constraint(equalTo: workspaceContainer.bottomAnchor),
            railW,

            thumbStack.leadingAnchor.constraint(equalTo: clip.leadingAnchor),
            thumbStack.trailingAnchor.constraint(equalTo: clip.trailingAnchor),
            thumbStack.topAnchor.constraint(equalTo: clip.topAnchor),

            railDivider.leadingAnchor.constraint(equalTo: thumbScroll.trailingAnchor),
            railDivider.topAnchor.constraint(equalTo: workspaceContainer.topAnchor),
            railDivider.bottomAnchor.constraint(equalTo: workspaceContainer.bottomAnchor),
            railDivider.widthAnchor.constraint(equalToConstant: PanelMetrics.dividerWidth),

            pdfView.leadingAnchor.constraint(equalTo: railDivider.trailingAnchor),
            pdfView.trailingAnchor.constraint(equalTo: workspaceContainer.trailingAnchor),
            pdfView.topAnchor.constraint(equalTo: workspaceContainer.topAnchor),
            pdfView.bottomAnchor.constraint(equalTo: workspaceContainer.bottomAnchor),
        ])
    }

    /// Configures PDF Studio from a plugin `DocumentPage` visual plus the live search-field query.
    public func configure(initialPath: String, queryText: String = "") {
        let expanded = (initialPath as NSString).expandingTildeInPath
        if !expanded.isEmpty, expanded != Self.studioSentinelPath, sourceURL?.path != expanded {
            let url = URL(fileURLWithPath: expanded)
            if FileManager.default.fileExists(atPath: url.path) {
                _ = openDocument(at: url)
            }
        }
        if !hasLoadedRecents {
            loadRecentPdfs()
        }
        applySearchQuery(queryText)
        applyPalette()
        refreshDocumentUI()
    }

    /// Updates either the live Recent PDF filter (home screen) or live in-PDF text search (open doc).
    public func applySearchQuery(_ query: String) {
        lastQueryText = query
        if document != nil {
            performInDocumentSearch(query)
        } else {
            filterRecentPdfs(query: query)
        }
    }

    /// Opens a PDF document from disk and resets editing + search state.
    @discardableResult
    public func openDocument(at url: URL) -> Bool {
        guard let doc = PDFDocument(url: url), doc.pageCount > 0 else {
            onToast?("Could not open PDF")
            return false
        }
        document = doc
        sourceURL = url
        isModified = false
        currentPageIndex = 0
        isThumbnailRailVisible = doc.pageCount > 1
        searchMatches = []
        currentMatchIndex = 0
        pdfView.highlightedSelections = nil
        pdfView.document = doc
        pdfView.autoScales = true
        if let first = doc.page(at: 0) {
            pdfView.go(to: first)
        }
        populateMetadataFields()
        rebuildThumbnails()
        refreshDocumentUI()
        onRequestClearSearchField?()
        onDocumentStateChange?()
        return true
    }

    /// Closes the current PDF and returns to the keyboard-first Recent PDFs home screen.
    public func closeDocument() {
        document = nil
        sourceURL = nil
        isModified = false
        currentPageIndex = 0
        isThumbnailRailVisible = false
        activeDrawer = .none
        searchMatches = []
        currentMatchIndex = 0
        pdfView.highlightedSelections = nil
        pdfView.document = nil
        rebuildThumbnails()
        loadRecentPdfs()
        filterRecentPdfs(query: "")
        refreshDocumentUI()
        onRequestClearSearchField?()
        onRequestFocusSearchField?()
        onDocumentStateChange?()
    }

    /// Steps pages with Left/Right (or Up/Down when search is empty).
    public func stepPage(delta: Int) -> Bool {
        guard let doc = document, doc.pageCount > 0 else { return false }
        let next = min(max(currentPageIndex + delta, 0), doc.pageCount - 1)
        guard next != currentPageIndex, let page = doc.page(at: next) else { return true }
        currentPageIndex = next
        pdfView.go(to: page)
        updateThumbnailSelection()
        scrollSelectedThumbnailIntoView()
        updateToolbarState()
        return true
    }

    // MARK: Drag & Drop

    public override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        extractDroppedPdfURLs(from: sender).isEmpty ? [] : .copy
    }

    public override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let urls = extractDroppedPdfURLs(from: sender)
        guard let first = urls.first else { return false }
        if urls.count == 1 {
            return openDocument(at: first)
        }
        return openMergedDocuments(urls: urls)
    }

    private func extractDroppedPdfURLs(from info: NSDraggingInfo) -> [URL] {
        guard let raw = info.draggingPasteboard.readObjects(forClasses: [NSURL.self]) as? [URL] else {
            return []
        }
        return raw.filter { $0.isFileURL && $0.pathExtension.lowercased() == "pdf" }
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyPalette()
    }
}
