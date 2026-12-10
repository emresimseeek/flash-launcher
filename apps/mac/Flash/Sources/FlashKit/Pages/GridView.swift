import AppKit
import FlashCore

/// One grid cell model shown by `PluginGridView`.
public struct PluginGridCell: Sendable, Equatable {
    public let rowIndex: Int
    public let title: String
    public let subtitle: String
    public let accessory: String
    public let imageRef: String?
    public let swatchHex: String?
    public let isLightInk: Bool
    public let glyph: String?
    public let badgeText: String?

    public init(
        rowIndex: Int,
        title: String,
        imageRef: String?,
        swatchHex: String? = nil,
        isLightInk: Bool = false,
        glyph: String? = nil,
        subtitle: String = "",
        accessory: String = "",
        badgeText: String? = nil
    ) {
        self.rowIndex = rowIndex
        self.title = title
        self.subtitle = subtitle
        self.accessory = accessory
        self.imageRef = imageRef
        self.swatchHex = swatchHex
        self.isLightInk = isLightInk
        self.glyph = glyph
        self.badgeText = badgeText
    }
}

/// Multi-column native studio grid (`NSCollectionView`) for plugin scopes and list pages with
/// `layout.kind == .grid` (Unicode Symbols glyph grid, Color Palette Studio swatch grid, and media grids).
@MainActor
public final class PluginGridView: NSView, NSCollectionViewDataSource, NSCollectionViewDelegate,
    NSCollectionViewDelegateFlowLayout, NSCollectionViewPrefetching
{
    private static let itemID = NSUserInterfaceItemIdentifier("flash.grid.item")

    private let tabBarContainer = NSView()
    private let tabScrollView = NSScrollView()
    private let tabStack = NSStackView()
    private let tabDivider = NSView()
    private var tabBarHeightConstraint: NSLayoutConstraint?
    private var filterValues: [String] = []

    private let scrollView = NSScrollView()
    private let collectionView = NSCollectionView()
    private let flowLayout = NSCollectionViewFlowLayout()

    private var pluginID = ""
    private var cells: [PluginGridCell] = []
    private var layoutInfo = BlockLayoutInfo()
    private var loader: PluginImageLoader?
    private var lastLayoutWidth: CGFloat = 0

    /// Currently selected cell index (0-based), or `nil` when empty.
    public private(set) var selectedIndex: Int?

    /// Called when the user clicks or moves selection (passes underlying plugin row index).
    public var onSelect: (@MainActor (Int) -> Void)?
    /// Called when the user double-clicks a cell (passes underlying plugin row index).
    public var onActivate: (@MainActor (Int) -> Void)?
    /// Called when the user clicks a top filter tab pill.
    public var onFilterSelect: (@MainActor (String) -> Void)?
    /// Called when the selected cell's unified footer leading metadata changes `(text, swatchHex)`.
    public var onFooterMetaChange: (@MainActor (String?, String?) -> Void)?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        setupTabBar()
        setupGrid()

        addSubview(tabBarContainer)
        addSubview(scrollView)

        let tabH = tabBarContainer.heightAnchor.constraint(equalToConstant: 0)
        tabBarHeightConstraint = tabH

        NSLayoutConstraint.activate([
            tabBarContainer.leadingAnchor.constraint(equalTo: leadingAnchor),
            tabBarContainer.trailingAnchor.constraint(equalTo: trailingAnchor),
            tabBarContainer.topAnchor.constraint(equalTo: topAnchor),
            tabH,

            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.topAnchor.constraint(equalTo: tabBarContainer.bottomAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }

    private func setupTabBar() {
        tabBarContainer.wantsLayer = true
        tabBarContainer.isHidden = true
        tabBarContainer.translatesAutoresizingMaskIntoConstraints = false

        tabStack.orientation = .horizontal
        tabStack.alignment = .centerY
        tabStack.spacing = SurfaceCraftMetrics.gridTabGap
        tabStack.edgeInsets = NSEdgeInsets(
            top: SurfaceCraftMetrics.gridTabPadV,
            left: SurfaceCraftMetrics.gridTileInset,
            bottom: SurfaceCraftMetrics.gridTabPadV,
            right: SurfaceCraftMetrics.gridTileInset
        )
        tabStack.translatesAutoresizingMaskIntoConstraints = false

        tabScrollView.documentView = tabStack
        tabScrollView.hasHorizontalScroller = false
        tabScrollView.hasVerticalScroller = false
        tabScrollView.drawsBackground = false
        tabScrollView.borderType = .noBorder
        tabScrollView.translatesAutoresizingMaskIntoConstraints = false

        tabDivider.wantsLayer = true
        tabDivider.translatesAutoresizingMaskIntoConstraints = false

        tabBarContainer.addSubview(tabScrollView)
        tabBarContainer.addSubview(tabDivider)
        NSLayoutConstraint.activate([
            tabScrollView.leadingAnchor.constraint(equalTo: tabBarContainer.leadingAnchor),
            tabScrollView.trailingAnchor.constraint(equalTo: tabBarContainer.trailingAnchor),
            tabScrollView.topAnchor.constraint(equalTo: tabBarContainer.topAnchor),
            tabScrollView.bottomAnchor.constraint(equalTo: tabDivider.topAnchor),

            tabStack.topAnchor.constraint(equalTo: tabScrollView.contentView.topAnchor),
            tabStack.bottomAnchor.constraint(equalTo: tabScrollView.contentView.bottomAnchor),
            tabStack.leadingAnchor.constraint(equalTo: tabScrollView.contentView.leadingAnchor),

            tabDivider.leadingAnchor.constraint(equalTo: tabBarContainer.leadingAnchor),
            tabDivider.trailingAnchor.constraint(equalTo: tabBarContainer.trailingAnchor),
            tabDivider.bottomAnchor.constraint(equalTo: tabBarContainer.bottomAnchor),
            tabDivider.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.gridInspectorDividerHeight),
        ])
    }

    private func setupGrid() {
        flowLayout.scrollDirection = .vertical
        flowLayout.minimumInteritemSpacing = SurfaceCraftMetrics.gridTileGap
        flowLayout.minimumLineSpacing = SurfaceCraftMetrics.gridTileGap
        flowLayout.sectionInset = NSEdgeInsets(
            top: SurfaceCraftMetrics.gridTileInset,
            left: SurfaceCraftMetrics.gridTileInset,
            bottom: SurfaceCraftMetrics.gridTileInset,
            right: SurfaceCraftMetrics.gridTileInset
        )

        collectionView.collectionViewLayout = flowLayout
        collectionView.dataSource = self
        collectionView.delegate = self
        collectionView.prefetchDataSource = self
        collectionView.isSelectable = true
        collectionView.allowsMultipleSelection = false
        collectionView.backgroundColors = [.clear]
        collectionView.register(PluginGridItem.self, forItemWithIdentifier: Self.itemID)
        collectionView.setAccessibilityIdentifier("flash.page.grid")

        scrollView.documentView = collectionView
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.scrollerStyle = .overlay
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.translatesAutoresizingMaskIntoConstraints = false
    }

    public override func layout() {
        super.layout()
        let w = bounds.width.rounded(.down)
        if w > 0, abs(w - lastLayoutWidth) >= 1 {
            lastLayoutWidth = w
            flowLayout.invalidateLayout()
        }
    }

    /// Replaces the displayed cells, filter tabs, and grid layout, reloading once per delivered block.
    public func show(
        plugin: String,
        layout: BlockLayoutInfo,
        cells: [PluginGridCell],
        selectedIndex: Int?,
        loader: PluginImageLoader,
        filterOptions: [PluginRichUIState.FilterOption] = []
    ) {
        self.pluginID = plugin
        self.layoutInfo = layout
        self.cells = cells
        self.loader = loader
        if let idx = selectedIndex, cells.indices.contains(idx) {
            self.selectedIndex = idx
        } else {
            self.selectedIndex = cells.isEmpty ? nil : 0
        }
        rebuildFilterTabs(filterOptions)
        collectionView.reloadData()
        syncSelection()
        refreshInspector()
    }

    private func rebuildFilterTabs(_ options: [PluginRichUIState.FilterOption]) {
        for view in tabStack.arrangedSubviews {
            tabStack.removeArrangedSubview(view)
            view.removeFromSuperview()
        }
        filterValues = options.map(\.value)
        let showTabs = !options.isEmpty
        tabBarContainer.isHidden = !showTabs
        tabBarHeightConstraint?.constant = showTabs ? SurfaceCraftMetrics.gridTabBarHeight : 0
        guard showTabs else { return }

        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        tabDivider.layer?.backgroundColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor

        for (idx, opt) in options.enumerated() {
            let button = GridTabPillButton(title: opt.title, isSelected: opt.selected, dark: dark)
            button.tag = idx
            button.target = self
            button.action = #selector(tabPillClicked(_:))
            tabStack.addArrangedSubview(button)
        }
    }

    @objc private func tabPillClicked(_ sender: NSButton) {
        let idx = sender.tag
        guard filterValues.indices.contains(idx) else { return }
        onFilterSelect?(filterValues[idx])
    }

    private func refreshInspector() {
        guard layoutInfo.cellGlyph || layoutInfo.cellSwatch,
            let idx = selectedIndex, cells.indices.contains(idx)
        else {
            onFooterMetaChange?(nil, nil)
            return
        }
        let cell = cells[idx]
        if layoutInfo.cellSwatch {
            let title = cell.swatchHex.map { "\(cell.title) · \($0)" } ?? cell.title
            let meta = cell.subtitle.isEmpty ? title : "\(title)  ·  \(cell.subtitle)"
            onFooterMetaChange?(meta, cell.swatchHex)
        } else {
            let name = Self.cleanGlyphTitle(cell.title, glyph: cell.glyph)
            let prefix = cell.glyph.map { "\($0)  \(name)" } ?? name
            let code = cell.accessory.isEmpty ? cell.subtitle : cell.accessory
            let text = code.isEmpty ? prefix : "\(prefix)  ·  \(code)"
            onFooterMetaChange?(text, nil)
        }
    }

    /// Strips a leading duplicate glyph prefix like `"→  Rightwards Arrow"` -> `"Rightwards Arrow"`.
    static func cleanGlyphTitle(_ title: String, glyph: String?) -> String {
        guard let glyph, !glyph.isEmpty, title.hasPrefix(glyph) else { return title }
        let rest = title.dropFirst(glyph.count).trimmingCharacters(in: .whitespaces)
        return rest.isEmpty ? title : rest
    }

    /// Reloads visible grid cells after an async plugin image completes.
    public func reloadImages() {
        collectionView.reloadData()
    }

    /// Moves selection in two dimensions, handling partial last rows cleanly.
    @discardableResult
    public func moveSelection(rowDelta: Int, colDelta: Int) -> Int? {
        guard !cells.isEmpty else { return nil }
        let cols = max(1, Int(layoutInfo.columns))
        let current = selectedIndex ?? 0
        let next = Self.nextIndex(
            current: current, count: cells.count, columns: cols,
            rowDelta: rowDelta, colDelta: colDelta
        )
        selectCell(at: next)
        return next
    }

    private func selectCell(at index: Int) {
        guard cells.indices.contains(index) else { return }
        let previous = selectedIndex
        selectedIndex = index
        syncSelection()
        refreshSelectionVisuals(previous: previous, current: index)
        refreshInspector()
        onSelect?(cells[index].rowIndex)
    }

    private func refreshSelectionVisuals(previous: Int?, current: Int) {
        let targets = Set([previous, current].compactMap { $0 })
        for idx in targets where cells.indices.contains(idx) {
            if let item = collectionView.item(at: IndexPath(item: idx, section: 0)) as? PluginGridItem {
                item.configure(cell: cells[idx], selected: idx == current, layout: layoutInfo)
            }
        }
    }

    /// Pure 2D grid index math (tested directly by logic tests).
    public static func nextIndex(
        current: Int, count: Int, columns: Int, rowDelta: Int, colDelta: Int
    ) -> Int {
        guard count > 0 else { return 0 }
        let cols = max(1, columns)
        let clamped = min(max(current, 0), count - 1)
        if colDelta != 0 {
            return min(max(clamped + colDelta, 0), count - 1)
        }
        if rowDelta != 0 {
            let candidate = clamped + rowDelta * cols
            if candidate >= 0 && candidate < count {
                return candidate
            }
            if rowDelta > 0 {
                return count - 1
            }
            return clamped % cols
        }
        return clamped
    }

    private func syncSelection() {
        collectionView.deselectAll(nil)
        guard let idx = selectedIndex, cells.indices.contains(idx) else { return }
        let path = IndexPath(item: idx, section: 0)
        collectionView.selectItems(at: [path], scrollPosition: .nearestHorizontalEdge)
    }

    public func collectionView(
        _ collectionView: NSCollectionView, numberOfItemsInSection section: Int
    ) -> Int {
        cells.count
    }

    public func collectionView(
        _ collectionView: NSCollectionView,
        itemForRepresentedObjectAt indexPath: IndexPath
    ) -> NSCollectionViewItem {
        let item = collectionView.makeItem(withIdentifier: Self.itemID, for: indexPath)
        if let gridItem = item as? PluginGridItem, cells.indices.contains(indexPath.item) {
            let cell = cells[indexPath.item]
            let isSelected = indexPath.item == selectedIndex
            gridItem.configure(cell: cell, selected: isSelected, layout: layoutInfo)
            gridItem.onDoubleClick = { [weak self] rowIdx in
                self?.onActivate?(rowIdx)
            }
        }
        return item
    }

    public func collectionView(
        _ collectionView: NSCollectionView, didSelectItemsAt indexPaths: Set<IndexPath>
    ) {
        guard let first = indexPaths.first, cells.indices.contains(first.item) else { return }
        let previous = selectedIndex
        selectedIndex = first.item
        refreshSelectionVisuals(previous: previous, current: first.item)
        refreshInspector()
        onSelect?(cells[first.item].rowIndex)
    }

    public func collectionView(
        _ collectionView: NSCollectionView,
        willDisplay item: NSCollectionViewItem,
        forRepresentedObjectAt indexPath: IndexPath
    ) {
        guard !layoutInfo.cellSwatch, !layoutInfo.cellGlyph,
            let gridItem = item as? PluginGridItem,
            cells.indices.contains(indexPath.item),
            let ref = cells[indexPath.item].imageRef,
            let loader
        else { return }
        let rowID = cells[indexPath.item].rowIndex
        let isSelected = indexPath.item == selectedIndex
        let px = Int(max(itemSize().width, itemSize().height) * (window?.backingScaleFactor ?? 2))
        gridItem.representedRowIndex = rowID
        loader.load(plugin: pluginID, imageRef: ref, maxPixelSize: px, animated: isSelected) {
            [weak gridItem] image in
            guard let gridItem, gridItem.representedRowIndex == rowID else { return }
            gridItem.setImage(image, animate: isSelected)
        }
    }

    public func collectionView(
        _ collectionView: NSCollectionView, prefetchItemsAt indexPaths: [IndexPath]
    ) {
        guard !layoutInfo.cellSwatch, !layoutInfo.cellGlyph, let loader else { return }
        let px = Int(max(itemSize().width, itemSize().height) * (window?.backingScaleFactor ?? 2))
        for path in indexPaths where cells.indices.contains(path.item) {
            if let ref = cells[path.item].imageRef {
                loader.load(plugin: pluginID, imageRef: ref, maxPixelSize: px, animated: false) {
                    _ in
                }
            }
        }
    }

    public func collectionView(
        _ collectionView: NSCollectionView, cancelPrefetchingForItemsAt indexPaths: [IndexPath]
    ) {
        // Bounded queue drops stale work automatically.
    }

    public func collectionView(
        _ collectionView: NSCollectionView,
        layout collectionViewLayout: NSCollectionViewLayout,
        sizeForItemAt indexPath: IndexPath
    ) -> NSSize {
        itemSize()
    }

    private func itemSize() -> NSSize {
        let cols = CGFloat(max(1, Int(layoutInfo.columns)))
        let inset = SurfaceCraftMetrics.gridTileInset
        let gap = SurfaceCraftMetrics.gridTileGap
        let containerWidth = bounds.width > 0 ? bounds.width : PanelMetrics.width
        let usable = max(containerWidth - inset * 2 - gap * (cols - 1), PageMetrics.gridTitleHeight)
        let width = (usable / cols).rounded(.down)
        let aw = CGFloat(max(1, Int(layoutInfo.aspectW)))
        let ah = CGFloat(max(1, Int(layoutInfo.aspectH)))
        if layoutInfo.cellSwatch || layoutInfo.cellGlyph {
            let height = (width * ah / aw).rounded(.down)
            return NSSize(width: width, height: height)
        }
        let imageHeight = (width * ah / aw).rounded(.down)
        return NSSize(width: width, height: imageHeight + PageMetrics.gridTitleHeight)
    }
}

@MainActor
private final class GridTabPillButton: NSButton {
    init(title: String, isSelected: Bool, dark: Bool) {
        super.init(frame: .zero)
        self.title = title
        isBordered = false
        bezelStyle = .regularSquare
        font = SurfaceCraftMetrics.gridTabFont
        wantsLayer = true
        layer?.cornerRadius = SurfaceCraftMetrics.gridTabRadius
        layer?.backgroundColor = isSelected ? SurfaceCraftMetrics.gridTabActive(dark: dark).cgColor : nil
        contentTintColor = isSelected ? FlashColor.textPrimary : FlashColor.textSecondary
        attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: SurfaceCraftMetrics.gridTabFont,
                .foregroundColor: isSelected ? FlashColor.textPrimary : FlashColor.textSecondary,
            ]
        )
        setButtonType(.momentaryChange)
        translatesAutoresizingMaskIntoConstraints = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    override var intrinsicContentSize: NSSize {
        let base = super.intrinsicContentSize
        return NSSize(
            width: base.width + SurfaceCraftMetrics.gridTabPadH * 2,
            height: base.height + SurfaceCraftMetrics.gridTabPadV * 2
        )
    }
}

@MainActor
private final class PluginGridItem: NSCollectionViewItem {
    var representedRowIndex: Int = -1
    var onDoubleClick: (@MainActor (Int) -> Void)?

    // Media mode subviews
    private let thumbWell = NSView()
    private let thumbView = NSImageView()
    private let mediaTitleLabel = NSTextField(labelWithString: "")

    // Glyph studio subviews (single flat matte tile — zero nested box)
    private let glyphLabel = NSTextField(labelWithString: "")
    private let glyphNameLabel = NSTextField(labelWithString: "")

    // Swatch studio subviews (full-bleed edge-to-edge pure color card)
    private let swatchStepLabel = NSTextField(labelWithString: "")
    private let swatchHexLabel = NSTextField(labelWithString: "")
    private let swatchBadgePill = NSView()
    private let swatchBadgeLabel = NSTextField(labelWithString: "")

    override func loadView() {
        let root = GridTileClickView()
        root.onDoubleClick = { [weak self] in
            guard let self, self.representedRowIndex >= 0 else { return }
            self.onDoubleClick?(self.representedRowIndex)
        }
        root.wantsLayer = true
        root.layer?.cornerRadius = SurfaceCraftMetrics.gridGlyphRadius
        root.layer?.borderWidth = PageMetrics.dividerWidth

        // Media layout
        thumbWell.wantsLayer = true
        thumbWell.layer?.cornerRadius = StitchPagesMetrics.gridThumbRadius
        thumbWell.layer?.borderWidth = PageMetrics.dividerWidth
        thumbWell.layer?.masksToBounds = true
        thumbWell.translatesAutoresizingMaskIntoConstraints = false

        thumbView.imageAlignment = .alignCenter
        thumbView.animates = false
        thumbView.translatesAutoresizingMaskIntoConstraints = false
        thumbWell.addSubview(thumbView)

        mediaTitleLabel.font = FlashFont.stitchButtonMedium
        mediaTitleLabel.textColor = FlashColor.textPrimary
        mediaTitleLabel.alignment = .left
        mediaTitleLabel.lineBreakMode = .byTruncatingTail
        mediaTitleLabel.translatesAutoresizingMaskIntoConstraints = false

        // Glyph layout
        glyphLabel.font = SurfaceCraftMetrics.gridGlyphFont
        glyphLabel.textColor = FlashColor.textPrimary
        glyphLabel.alignment = .center
        glyphLabel.isHidden = true
        glyphLabel.translatesAutoresizingMaskIntoConstraints = false

        glyphNameLabel.font = SurfaceCraftMetrics.gridGlyphTitleFont
        glyphNameLabel.textColor = FlashColor.textSecondary
        glyphNameLabel.alignment = .center
        glyphNameLabel.lineBreakMode = .byTruncatingTail
        glyphNameLabel.isHidden = true
        glyphNameLabel.translatesAutoresizingMaskIntoConstraints = false

        // Swatch layout
        swatchStepLabel.font = SurfaceCraftMetrics.gridSwatchStepFont
        swatchStepLabel.alignment = .left
        swatchStepLabel.lineBreakMode = .byTruncatingTail
        swatchStepLabel.isHidden = true
        swatchStepLabel.translatesAutoresizingMaskIntoConstraints = false

        swatchHexLabel.font = SurfaceCraftMetrics.gridSwatchHexFont
        swatchHexLabel.alignment = .left
        swatchHexLabel.lineBreakMode = .byTruncatingTail
        swatchHexLabel.isHidden = true
        swatchHexLabel.translatesAutoresizingMaskIntoConstraints = false

        swatchBadgePill.wantsLayer = true
        swatchBadgePill.layer?.cornerRadius = SurfaceCraftMetrics.gridSwatchBadgeRadius
        swatchBadgePill.isHidden = true
        swatchBadgePill.translatesAutoresizingMaskIntoConstraints = false

        swatchBadgeLabel.font = SurfaceCraftMetrics.gridSwatchBadgeFont
        swatchBadgeLabel.alignment = .center
        swatchBadgeLabel.translatesAutoresizingMaskIntoConstraints = false
        swatchBadgePill.addSubview(swatchBadgeLabel)

        root.addSubview(thumbWell)
        root.addSubview(mediaTitleLabel)
        root.addSubview(glyphLabel)
        root.addSubview(glyphNameLabel)
        root.addSubview(swatchStepLabel)
        root.addSubview(swatchHexLabel)
        root.addSubview(swatchBadgePill)

        let mediaPad = StitchPagesMetrics.gridCardPad
        let glyphPad = SurfaceCraftMetrics.gridGlyphPad
        let swPad = SurfaceCraftMetrics.gridSwatchPad

        NSLayoutConstraint.activate([
            thumbWell.topAnchor.constraint(equalTo: root.topAnchor, constant: mediaPad),
            thumbWell.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: mediaPad),
            thumbWell.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -mediaPad),
            thumbWell.bottomAnchor.constraint(
                equalTo: mediaTitleLabel.topAnchor, constant: -PageMetrics.spaceExtraSmall),

            thumbView.topAnchor.constraint(equalTo: thumbWell.topAnchor),
            thumbView.leadingAnchor.constraint(equalTo: thumbWell.leadingAnchor),
            thumbView.trailingAnchor.constraint(equalTo: thumbWell.trailingAnchor),
            thumbView.bottomAnchor.constraint(equalTo: thumbWell.bottomAnchor),

            mediaTitleLabel.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: mediaPad),
            mediaTitleLabel.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -mediaPad),
            mediaTitleLabel.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -PageMetrics.spaceExtraSmall),
            mediaTitleLabel.heightAnchor.constraint(equalToConstant: PageMetrics.gridTitleHeight),

            glyphLabel.centerXAnchor.constraint(equalTo: root.centerXAnchor),
            glyphLabel.centerYAnchor.constraint(equalTo: root.centerYAnchor, constant: -glyphPad),

            glyphNameLabel.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: glyphPad),
            glyphNameLabel.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -glyphPad),
            glyphNameLabel.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -glyphPad),
            glyphNameLabel.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.gridGlyphTitleHeight),

            swatchStepLabel.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: swPad),
            swatchStepLabel.topAnchor.constraint(equalTo: root.topAnchor, constant: swPad),
            swatchStepLabel.trailingAnchor.constraint(
                lessThanOrEqualTo: swatchBadgePill.leadingAnchor, constant: -SurfaceCraftMetrics.gridTabGap),

            swatchBadgePill.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -swPad),
            swatchBadgePill.topAnchor.constraint(equalTo: root.topAnchor, constant: swPad),
            swatchBadgeLabel.leadingAnchor.constraint(
                equalTo: swatchBadgePill.leadingAnchor, constant: SurfaceCraftMetrics.gridSwatchBadgePadH),
            swatchBadgeLabel.trailingAnchor.constraint(
                equalTo: swatchBadgePill.trailingAnchor, constant: -SurfaceCraftMetrics.gridSwatchBadgePadH),
            swatchBadgeLabel.topAnchor.constraint(
                equalTo: swatchBadgePill.topAnchor, constant: SurfaceCraftMetrics.gridSwatchBadgePadV),
            swatchBadgeLabel.bottomAnchor.constraint(
                equalTo: swatchBadgePill.bottomAnchor, constant: -SurfaceCraftMetrics.gridSwatchBadgePadV),

            swatchHexLabel.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: swPad),
            swatchHexLabel.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -swPad),
            swatchHexLabel.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -swPad),
        ])
        self.view = root
    }

    func configure(cell: PluginGridCell, selected: Bool, layout: BlockLayoutInfo) {
        representedRowIndex = cell.rowIndex
        let dark = view.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua

        if layout.cellSwatch, let hex = cell.swatchHex, let swatchColor = DashboardMetrics.color(fromHex: hex) {
            thumbWell.isHidden = true
            mediaTitleLabel.isHidden = true
            glyphLabel.isHidden = true
            glyphNameLabel.isHidden = true

            swatchStepLabel.isHidden = false
            swatchHexLabel.isHidden = false
            let ink = DashboardMetrics.inkColor(light: cell.isLightInk)
            swatchStepLabel.stringValue = cell.title
            swatchStepLabel.textColor = ink
            swatchHexLabel.stringValue = hex
            swatchHexLabel.textColor = ink

            if let badge = cell.badgeText, !badge.isEmpty {
                swatchBadgePill.isHidden = false
                swatchBadgeLabel.stringValue = badge
                swatchBadgeLabel.textColor = ink
                swatchBadgePill.layer?.backgroundColor =
                    SurfaceCraftMetrics.swatchBadgeBg(lightInk: cell.isLightInk).cgColor
            } else {
                swatchBadgePill.isHidden = true
            }

            view.layer?.cornerRadius = SurfaceCraftMetrics.gridSwatchRadius
            view.layer?.backgroundColor = swatchColor.cgColor
            view.layer?.borderWidth =
                selected
                ? SurfaceCraftMetrics.gridSwatchSelectedBorderWidth : SurfaceCraftMetrics.gridInspectorDividerHeight
            view.layer?.borderColor =
                selected
                ? SurfaceCraftMetrics.swatchSelectedRing(dark: dark).cgColor
                : SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
            view.layer?.shadowColor = selected ? FlashColor.stitchGridSapphireHalo(for: view) : nil
            view.layer?.shadowOpacity = selected ? StitchPagesMetrics.gridHaloOpacity : .zero
            view.layer?.shadowRadius = selected ? StitchPagesMetrics.gridHaloRadius : .zero
            view.layer?.shadowOffset = .zero
            return
        }

        if layout.cellGlyph {
            thumbWell.isHidden = true
            mediaTitleLabel.isHidden = true
            swatchStepLabel.isHidden = true
            swatchHexLabel.isHidden = true
            swatchBadgePill.isHidden = true

            glyphLabel.isHidden = false
            glyphNameLabel.isHidden = false
            glyphLabel.stringValue = cell.glyph ?? cell.title
            glyphNameLabel.stringValue = PluginGridView.cleanGlyphTitle(cell.title, glyph: cell.glyph)
            glyphNameLabel.textColor = selected ? FlashColor.textPrimary : FlashColor.textSecondary

            view.layer?.cornerRadius = SurfaceCraftMetrics.gridGlyphRadius
            view.layer?.backgroundColor = SurfaceCraftMetrics.gridTileBg(dark: dark, selected: selected).cgColor
            view.layer?.borderWidth =
                selected ? SurfaceCraftMetrics.gridSelectedBorderWidth : PageMetrics.dividerWidth
            view.layer?.borderColor =
                selected
                ? FlashColor.stitchGridSelectedRim(for: view)
                : SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
            view.layer?.shadowColor = selected ? FlashColor.stitchGridSapphireHalo(for: view) : nil
            view.layer?.shadowOpacity = selected ? StitchPagesMetrics.gridHaloOpacity : .zero
            view.layer?.shadowRadius = selected ? StitchPagesMetrics.gridHaloRadius : .zero
            view.layer?.shadowOffset = .zero
            return
        }

        // Standard media grid
        thumbWell.isHidden = false
        mediaTitleLabel.isHidden = false
        glyphLabel.isHidden = true
        glyphNameLabel.isHidden = true
        swatchStepLabel.isHidden = true
        swatchHexLabel.isHidden = true
        swatchBadgePill.isHidden = true

        mediaTitleLabel.stringValue = cell.title
        thumbView.imageScaling = layout.fitFill ? .scaleProportionallyUpOrDown : .scaleProportionallyDown
        thumbView.animates = selected
        view.layer?.cornerRadius = StitchPagesMetrics.gridCardRadius
        view.layer?.backgroundColor =
            selected ? FlashColor.stitchPillCGColor(for: view) : FlashColor.stitchCardFill(for: view)
        view.layer?.borderWidth = PageMetrics.dividerWidth
        view.layer?.borderColor =
            selected ? FlashColor.stitchGridSelectedRim(for: view) : FlashColor.stitchCardBorder(for: view)
        view.layer?.shadowColor = selected ? FlashColor.stitchGridSapphireHalo(for: view) : nil
        view.layer?.shadowOpacity = selected ? StitchPagesMetrics.gridHaloOpacity : .zero
        view.layer?.shadowRadius = selected ? StitchPagesMetrics.gridHaloRadius : .zero
        view.layer?.shadowOffset = .zero
        thumbWell.layer?.borderColor = FlashColor.stitchCardBorder(for: view)
        thumbWell.layer?.backgroundColor =
            selected ? FlashColor.stitchCardFill(for: view) : FlashColor.stitchWindowWellCGColor(for: view)
    }

    func setImage(_ image: NSImage?, animate: Bool) {
        thumbView.image = image
        thumbView.animates = animate
    }
}

@MainActor
private final class GridTileClickView: NSView {
    var onDoubleClick: (@MainActor () -> Void)?

    override func mouseDown(with event: NSEvent) {
        super.mouseDown(with: event)
        if event.clickCount == 2 {
            onDoubleClick?()
        }
    }
}
