import AppKit
import FlashCore

/// One item displayed inside `PluginDashboardView` (hero card, KPI card, or secondary action row).
public struct PluginDashboardItem: Sendable, Equatable {
    public let rowIndex: Int
    public let title: String
    public let subtitle: String
    public let accessory: String
    public let isHero: Bool
    public let metric: PluginRichUIState.Metric?
    public let sparkline: PluginRichUIState.Sparkline?
    public let badges: [PluginRichUIState.Badge]
    public let icon: String

    public init(
        rowIndex: Int,
        title: String,
        subtitle: String = "",
        accessory: String = "",
        isHero: Bool = false,
        metric: PluginRichUIState.Metric? = nil,
        sparkline: PluginRichUIState.Sparkline? = nil,
        badges: [PluginRichUIState.Badge] = [],
        icon: String = ""
    ) {
        self.rowIndex = rowIndex
        self.title = title
        self.subtitle = subtitle
        self.accessory = accessory
        self.isHero = isHero
        self.metric = metric
        self.sparkline = sparkline
        self.badges = badges
        self.icon = icon
    }
}

/// Native hero banner card shared by `PluginDashboardView` (top slot) and `PluginRichOverlayController`
/// (Archetype B List+Hero and Archetype D Agenda+Hero).
@MainActor
public final class PluginHeroBannerView: NSView {
    private let titleLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let valueLabel = NSTextField(labelWithString: "")
    private let iconView = NSImageView()
    private let progressTrack = NSView()
    private let progressFill = NSView()
    private var progressFillWidth: NSLayoutConstraint?
    private let sparklineView = PluginSparklineView()
    private var currentRowIndex: Int = 0
    private var isSelectedCard = false
    private var progressRatio: CGFloat?

    public var onClick: (@MainActor (Int) -> Void)?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        wantsLayer = true
        layer?.cornerRadius = DashboardMetrics.heroRadius
        layer?.borderWidth = DashboardMetrics.normalBorderWidth
        setAccessibilityIdentifier("flash.plugin.heroBanner")

        iconView.imageScaling = .scaleProportionallyDown
        iconView.translatesAutoresizingMaskIntoConstraints = false

        titleLabel.font = DashboardMetrics.heroTitleFont
        titleLabel.textColor = FlashColor.textPrimary
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.translatesAutoresizingMaskIntoConstraints = false

        subtitleLabel.font = DashboardMetrics.cardSubtitleFont
        subtitleLabel.textColor = FlashColor.textSecondary
        subtitleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.translatesAutoresizingMaskIntoConstraints = false

        valueLabel.font = DashboardMetrics.heroValueFont
        valueLabel.textColor = FlashColor.textPrimary
        valueLabel.alignment = .right
        valueLabel.lineBreakMode = .byTruncatingTail
        valueLabel.translatesAutoresizingMaskIntoConstraints = false

        progressTrack.wantsLayer = true
        progressTrack.layer?.cornerRadius = DashboardMetrics.progressRadius
        progressTrack.layer?.masksToBounds = true
        progressTrack.translatesAutoresizingMaskIntoConstraints = false

        progressFill.wantsLayer = true
        progressFill.layer?.cornerRadius = DashboardMetrics.progressRadius
        progressFill.translatesAutoresizingMaskIntoConstraints = false
        progressTrack.addSubview(progressFill)

        sparklineView.translatesAutoresizingMaskIntoConstraints = false

        let headerLeft = NSStackView(views: [iconView, titleLabel])
        headerLeft.orientation = .horizontal
        headerLeft.alignment = .centerY
        headerLeft.spacing = DashboardMetrics.elementGap
        headerLeft.translatesAutoresizingMaskIntoConstraints = false

        let leftCol = NSStackView(views: [headerLeft, subtitleLabel])
        leftCol.orientation = .vertical
        leftCol.alignment = .leading
        leftCol.spacing = DashboardMetrics.smallGap
        leftCol.translatesAutoresizingMaskIntoConstraints = false

        let topRow = NSStackView(views: [leftCol, valueLabel])
        topRow.orientation = .horizontal
        topRow.alignment = .centerY
        topRow.distribution = .fill
        topRow.spacing = DashboardMetrics.cardPad
        topRow.translatesAutoresizingMaskIntoConstraints = false

        let mainStack = NSStackView(views: [topRow, progressTrack, sparklineView])
        mainStack.orientation = .vertical
        mainStack.alignment = .leading
        mainStack.spacing = DashboardMetrics.elementGap
        mainStack.translatesAutoresizingMaskIntoConstraints = false

        addSubview(mainStack)
        let pad = DashboardMetrics.heroPad
        let fillW = progressFill.widthAnchor.constraint(equalToConstant: 0)
        progressFillWidth = fillW
        NSLayoutConstraint.activate([
            iconView.widthAnchor.constraint(equalToConstant: DashboardMetrics.iconSize),
            iconView.heightAnchor.constraint(equalToConstant: DashboardMetrics.iconSize),

            mainStack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: pad),
            mainStack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -pad),
            mainStack.topAnchor.constraint(equalTo: topAnchor, constant: pad),
            mainStack.bottomAnchor.constraint(lessThanOrEqualTo: bottomAnchor, constant: -pad),

            topRow.widthAnchor.constraint(equalTo: mainStack.widthAnchor),
            progressTrack.widthAnchor.constraint(equalTo: mainStack.widthAnchor),
            progressTrack.heightAnchor.constraint(equalToConstant: DashboardMetrics.progressHeight),
            progressFill.leadingAnchor.constraint(equalTo: progressTrack.leadingAnchor),
            progressFill.topAnchor.constraint(equalTo: progressTrack.topAnchor),
            progressFill.bottomAnchor.constraint(equalTo: progressTrack.bottomAnchor),
            fillW,

            sparklineView.widthAnchor.constraint(equalTo: mainStack.widthAnchor),
            sparklineView.heightAnchor.constraint(equalToConstant: DashboardMetrics.sparklineHeroHeight),
        ])
    }

    public func configure(item: PluginDashboardItem, selected: Bool) {
        currentRowIndex = item.rowIndex
        isSelectedCard = selected
        titleLabel.stringValue = Self.displayTitle(for: item)
        subtitleLabel.stringValue = item.subtitle
        subtitleLabel.isHidden = item.subtitle.isEmpty

        if let symbol = RichUISymbols.symbolName(for: item.icon) {
            iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            iconView.isHidden = false
        } else {
            iconView.image = nil
            iconView.isHidden = true
        }

        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        if let metric = item.metric {
            valueLabel.stringValue = metric.value
            valueLabel.textColor = RichUIColors.badgeForeground(tone: metric.tone, dark: dark)
            valueLabel.isHidden = false
            iconView.contentTintColor = RichUIColors.badgeForeground(tone: metric.tone, dark: dark)
            if let permille = metric.progressPermille {
                progressRatio = CGFloat(min(permille, 1000)) / 1000.0
                progressTrack.isHidden = false
                progressTrack.layer?.backgroundColor = DashboardMetrics.progressTrackColor(dark: dark).cgColor
                progressFill.layer?.backgroundColor =
                    RichUIColors.badgeForeground(tone: metric.tone, dark: dark).cgColor
            } else {
                progressRatio = nil
                progressTrack.isHidden = true
            }
        } else {
            valueLabel.stringValue = item.accessory
            valueLabel.textColor = FlashColor.textSecondary
            valueLabel.isHidden = item.accessory.isEmpty
            iconView.contentTintColor = FlashColor.textSecondary
            progressRatio = nil
            progressTrack.isHidden = true
        }

        if let spark = item.sparkline, !spark.values.isEmpty {
            sparklineView.configure(values: spark.values, tone: spark.tone)
            sparklineView.isHidden = false
        } else {
            sparklineView.isHidden = true
        }

        applySelectionStyle(selected: selected)
        needsLayout = true
    }

    public override func layout() {
        super.layout()
        if let ratio = progressRatio {
            let nextW = (progressTrack.bounds.width * ratio).rounded()
            if progressFillWidth?.constant != nextW {
                progressFillWidth?.constant = nextW
            }
        }
    }

    private func applySelectionStyle(selected: Bool) {
        layer?.backgroundColor =
            selected ? FlashColor.stitchPillCGColor(for: self) : FlashColor.stitchCardFill(for: self)
        layer?.borderColor =
            selected ? FlashColor.stitchGridSelectedRim(for: self) : FlashColor.stitchCardBorder(for: self)
        layer?.borderWidth =
            selected ? DashboardMetrics.selectedBorderWidth : DashboardMetrics.normalBorderWidth
        layer?.shadowColor = selected ? FlashColor.stitchGridSapphireHalo(for: self) : nil
        layer?.shadowOpacity = selected ? StitchPagesMetrics.gridHaloOpacity : .zero
        layer?.shadowRadius = selected ? StitchPagesMetrics.gridHaloRadius : .zero
        layer?.shadowOffset = .zero
    }

    public override func mouseUp(with event: NSEvent) {
        super.mouseUp(with: event)
        onClick?(currentRowIndex)
    }

    /// Strips a trailing `": <value>"` or `" - <value>"` suffix when `metric.value` already displays
    /// that exact readout next to the title.
    static func displayTitle(for item: PluginDashboardItem) -> String {
        guard let value = item.metric?.value, !value.isEmpty else { return item.title }
        for sep in [": \(value)", " - \(value)"] where item.title.hasSuffix(sep) {
            let stripped = String(item.title.dropLast(sep.count))
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if !stripped.isEmpty {
                return stripped
            }
        }
        return item.title
    }
}

/// Multi-zone native AppKit dashboard view for `LayoutKind.dashboard` (`api >= 1.13`):
/// featured hero card -> equal-width KPI metric cards (2-4 columns) -> secondary action rows.
@MainActor
public final class PluginDashboardView: NSView {
    private let backdropLayer = CAGradientLayer()
    private let tabBar = PluginFilterTabBarView()
    private let scrollView = NSScrollView()
    private let documentStack = NSStackView()
    private var scrollTopConstraint: NSLayoutConstraint?

    private var orderedRowIndices: [Int] = []
    private var heroCount = 0
    private var kpiCount = 0
    private var columns = 3
    private var speedTestSurface: SpeedTestSurfaceView?
    private var cardViewsByRow: [Int: NSView] = [:]
    private var itemsByRow: [Int: PluginDashboardItem] = [:]

    /// Selected display index in `orderedRowIndices` (0-based), or `nil` when empty.
    public private(set) var selectedDisplayIndex: Int?

    /// Selected underlying plugin block row index, or `nil` when empty.
    public var selectedRowIndex: Int? {
        guard let idx = selectedDisplayIndex, orderedRowIndices.indices.contains(idx) else { return nil }
        return orderedRowIndices[idx]
    }

    /// Called when selection changes by keyboard or click (passes underlying plugin row index).
    public var onSelect: (@MainActor (Int) -> Void)?
    /// Called when a card or row is clicked (passes underlying plugin row index).
    public var onActivate: (@MainActor (Int) -> Void)?
    /// Called when a top filter pill tab is clicked.
    public var onFilterSelect: (@MainActor (String) -> Void)?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupViews()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func setupViews() {
        wantsLayer = true
        setAccessibilityIdentifier("flash.page.dashboard")
        backdropLayer.isHidden = true
        backdropLayer.startPoint = VisualPrimitiveMetrics.backdropStartPoint
        backdropLayer.endPoint = VisualPrimitiveMetrics.backdropEndPoint
        layer?.addSublayer(backdropLayer)

        documentStack.orientation = .vertical
        documentStack.alignment = .leading
        documentStack.spacing = DashboardMetrics.sectionGap
        documentStack.edgeInsets = NSEdgeInsets(
            top: DashboardMetrics.inset,
            left: DashboardMetrics.inset,
            bottom: StitchPagesMetrics.formBottomClearance,
            right: DashboardMetrics.inset
        )
        documentStack.translatesAutoresizingMaskIntoConstraints = false

        let clip = FlippedClipView()
        clip.drawsBackground = false
        scrollView.contentView = clip
        scrollView.documentView = documentStack
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.scrollerStyle = .overlay
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.translatesAutoresizingMaskIntoConstraints = false

        tabBar.isHidden = true
        tabBar.translatesAutoresizingMaskIntoConstraints = false
        tabBar.onSelect = { [weak self] value in
            self?.onFilterSelect?(value)
        }
        addSubview(tabBar)
        addSubview(scrollView)
        let topConstraint = scrollView.topAnchor.constraint(equalTo: topAnchor)
        scrollTopConstraint = topConstraint
        NSLayoutConstraint.activate([
            tabBar.leadingAnchor.constraint(equalTo: leadingAnchor),
            tabBar.trailingAnchor.constraint(equalTo: trailingAnchor),
            tabBar.topAnchor.constraint(equalTo: topAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
            topConstraint,
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),
            documentStack.leadingAnchor.constraint(equalTo: clip.leadingAnchor),
            documentStack.trailingAnchor.constraint(equalTo: clip.trailingAnchor),
            documentStack.topAnchor.constraint(equalTo: clip.topAnchor),
        ])
    }

    public override func layout() {
        super.layout()
        backdropLayer.frame = NSRect(
            x: 0,
            y: max(0, bounds.height - VisualPrimitiveMetrics.backdropGradientHeight),
            width: bounds.width,
            height: VisualPrimitiveMetrics.backdropGradientHeight
        )
    }

    /// Replaces dashboard items and rebuilds hero, API 1.14 bento/visuals, KPI grid, and secondary rows cleanly.
    public func show(
        layout: BlockLayoutInfo,
        items: [PluginDashboardItem],
        visuals: PluginVisualsState = PluginVisualsState(),
        selectedRowIndex: Int?,
        filterOptions: [PluginRichUIState.FilterOption] = []
    ) {
        columns = DashboardMetrics.clampedColumns(layout.columns)
        for view in documentStack.arrangedSubviews {
            documentStack.removeArrangedSubview(view)
            view.removeFromSuperview()
        }
        cardViewsByRow.removeAll()
        itemsByRow.removeAll()
        orderedRowIndices.removeAll()

        // 1:1 Ookla Speed Test surface when a speedMbps Gauge is present.
        if let (gaugeRow, gauge) = visuals.gaugesByRow.first, gauge.isSpeedMbps {
            tabBar.isHidden = true
            scrollTopConstraint?.constant = 0
            scrollView.isHidden = true
            backdropLayer.isHidden = true
            for item in items {
                orderedRowIndices.append(item.rowIndex)
                itemsByRow[item.rowIndex] = item
            }
            selectedDisplayIndex = orderedRowIndices.firstIndex(of: gaugeRow) ?? 0
            heroCount = 0
            kpiCount = items.count
            let surface = speedTestSurface ?? makeSpeedTestSurface()
            surface.isHidden = false
            surface.configure(items: items, visuals: visuals, gaugeRow: gaugeRow, gauge: gauge)
            return
        }

        scrollView.isHidden = false
        speedTestSurface?.isHidden = true
        let showTabs = !filterOptions.isEmpty
        tabBar.isHidden = !showTabs
        scrollTopConstraint?.constant = showTabs ? SurfaceCraftMetrics.gridTabBarHeight : 0
        if showTabs {
            tabBar.configure(options: filterOptions)
        }

        if let bg = visuals.backdrop, let tint = VisualPrimitiveMetrics.backdropTint(tokenId: bg.tokenId) {
            backdropLayer.colors = [tint.cgColor, VisualPrimitiveMetrics.clearColor.cgColor]
            backdropLayer.isHidden = false
        } else {
            backdropLayer.isHidden = true
        }

        let heroItem = items.first(where: \.isHero)
        let nonHero = items.filter { !$0.isHero }
        let placedItems = nonHero.filter { visuals.placementsByRow[$0.rowIndex] != nil }
        let unplaced = nonHero.filter { visuals.placementsByRow[$0.rowIndex] == nil }
        let rangeItems = unplaced.filter { visuals.rangesByRow[$0.rowIndex] != nil }
        let standaloneVisualItems = unplaced.filter {
            visuals.rangesByRow[$0.rowIndex] == nil && PluginVisualCardFactory.hasVisual(row: $0.rowIndex, in: visuals)
        }
        let kpiItems = unplaced.filter {
            visuals.rangesByRow[$0.rowIndex] == nil
                && !PluginVisualCardFactory.hasVisual(row: $0.rowIndex, in: visuals)
                && $0.metric != nil
        }
        let secondaryItems = unplaced.filter {
            visuals.rangesByRow[$0.rowIndex] == nil
                && !PluginVisualCardFactory.hasVisual(row: $0.rowIndex, in: visuals)
                && $0.metric == nil
        }

        let sortedPlaced = placedItems.sorted { lhs, rhs in
            let lc = visuals.placementsByRow[lhs.rowIndex]!
            let rc = visuals.placementsByRow[rhs.rowIndex]!
            return lc.y == rc.y ? lc.x < rc.x : lc.y < rc.y
        }

        heroCount = heroItem == nil ? 0 : 1
        kpiCount = sortedPlaced.count + standaloneVisualItems.count + kpiItems.count

        if let heroItem {
            orderedRowIndices.append(heroItem.rowIndex)
            itemsByRow[heroItem.rowIndex] = heroItem
        }
        for item in sortedPlaced + standaloneVisualItems + kpiItems + rangeItems + secondaryItems {
            orderedRowIndices.append(item.rowIndex)
            itemsByRow[item.rowIndex] = item
        }

        if let target = selectedRowIndex, let pos = orderedRowIndices.firstIndex(of: target) {
            selectedDisplayIndex = pos
        } else if let gaugeRow = orderedRowIndices.first(where: { visuals.gaugesByRow[$0] != nil }),
            let pos = orderedRowIndices.firstIndex(of: gaugeRow)
        {
            selectedDisplayIndex = pos
        } else {
            selectedDisplayIndex = orderedRowIndices.isEmpty ? nil : 0
        }

        let currentRow = self.selectedRowIndex

        if let progress = visuals.progress {
            let progView = PluginBlockProgressView()
            progView.translatesAutoresizingMaskIntoConstraints = false
            progView.configure(progress)
            documentStack.addArrangedSubview(progView)
            progView.widthAnchor.constraint(
                equalTo: documentStack.widthAnchor, constant: -DashboardMetrics.inset * 2
            ).isActive = true
        }

        if let heroItem {
            if let visualHero = PluginVisualCardFactory.makeCard(
                item: heroItem, visuals: visuals, selected: heroItem.rowIndex == currentRow,
                onClick: { [weak self] row in self?.selectAndActivate(rowIndex: row) }
            ) {
                documentStack.addArrangedSubview(visualHero)
                visualHero.widthAnchor.constraint(
                    equalTo: documentStack.widthAnchor, constant: -DashboardMetrics.inset * 2
                ).isActive = true
                cardViewsByRow[heroItem.rowIndex] = visualHero
            } else if visuals.backdrop != nil, heroItem.sparkline == nil {
                let hero = PluginAtmosphericHeroView()
                hero.translatesAutoresizingMaskIntoConstraints = false
                hero.configure(item: heroItem, selected: heroItem.rowIndex == currentRow)
                hero.onClick = { [weak self] row in
                    self?.selectAndActivate(rowIndex: row)
                }
                documentStack.addArrangedSubview(hero)
                NSLayoutConstraint.activate([
                    hero.widthAnchor.constraint(
                        equalTo: documentStack.widthAnchor, constant: -DashboardMetrics.inset * 2),
                    hero.heightAnchor.constraint(
                        greaterThanOrEqualToConstant: VisualPrimitiveMetrics.atmosphericHeroHeight),
                ])
                cardViewsByRow[heroItem.rowIndex] = hero
            } else {
                let banner = PluginHeroBannerView()
                banner.translatesAutoresizingMaskIntoConstraints = false
                banner.configure(item: heroItem, selected: heroItem.rowIndex == currentRow)
                banner.onClick = { [weak self] row in
                    self?.selectAndActivate(rowIndex: row)
                }
                documentStack.addArrangedSubview(banner)
                NSLayoutConstraint.activate([
                    banner.widthAnchor.constraint(
                        equalTo: documentStack.widthAnchor, constant: -DashboardMetrics.inset * 2),
                    banner.heightAnchor.constraint(
                        greaterThanOrEqualToConstant: heroItem.sparkline != nil
                            ? DashboardMetrics.heroHeight : DashboardMetrics.heroCompactHeight),
                ])
                cardViewsByRow[heroItem.rowIndex] = banner
            }
        }

        if !sortedPlaced.isEmpty {
            let yBands = Array(Set(sortedPlaced.compactMap { visuals.placementsByRow[$0.rowIndex]?.y })).sorted()
            for yBand in yBands {
                let bandItems = sortedPlaced.filter { visuals.placementsByRow[$0.rowIndex]?.y == yBand }
                let allCompactMetrics =
                    bandItems.count >= 2
                    && bandItems.allSatisfy {
                        !PluginVisualCardFactory.hasVisual(row: $0.rowIndex, in: visuals) && $0.metric != nil
                    }
                if allCompactMetrics {
                    let strip = PluginTelemetryStripView()
                    strip.translatesAutoresizingMaskIntoConstraints = false
                    let cells = strip.configure(
                        items: bandItems,
                        selectedRow: currentRow,
                        onClick: { [weak self] row in self?.selectAndActivate(rowIndex: row) }
                    )
                    for (row, cell) in cells {
                        cardViewsByRow[row] = cell
                    }
                    documentStack.addArrangedSubview(strip)
                    strip.widthAnchor.constraint(
                        equalTo: documentStack.widthAnchor, constant: -DashboardMetrics.inset * 2
                    ).isActive = true
                    continue
                }

                let hasVisualInBand = bandItems.contains {
                    PluginVisualCardFactory.hasVisual(row: $0.rowIndex, in: visuals)
                }
                let rowStack = NSStackView()
                rowStack.orientation = .horizontal
                rowStack.alignment = .top
                rowStack.distribution = .fillEqually
                rowStack.spacing = DashboardMetrics.gridGap
                rowStack.translatesAutoresizingMaskIntoConstraints = false

                for item in bandItems {
                    let card = makePlacedView(
                        for: item,
                        visuals: visuals,
                        selected: item.rowIndex == currentRow,
                        matchVisualHeight: hasVisualInBand
                    )
                    rowStack.addArrangedSubview(card)
                    cardViewsByRow[item.rowIndex] = card
                }

                documentStack.addArrangedSubview(rowStack)
                rowStack.widthAnchor.constraint(
                    equalTo: documentStack.widthAnchor, constant: -DashboardMetrics.inset * 2
                ).isActive = true
            }
        }

        for item in standaloneVisualItems {
            let card = makePlacedView(for: item, visuals: visuals, selected: item.rowIndex == currentRow)
            documentStack.addArrangedSubview(card)
            card.widthAnchor.constraint(
                equalTo: documentStack.widthAnchor, constant: -DashboardMetrics.inset * 2
            ).isActive = true
            cardViewsByRow[item.rowIndex] = card
        }

        if !kpiItems.isEmpty {
            var idx = 0
            while idx < kpiItems.count {
                let end = min(idx + columns, kpiItems.count)
                let slice = Array(kpiItems[idx..<end])
                let rowStack = NSStackView()
                rowStack.orientation = .horizontal
                rowStack.alignment = .top
                rowStack.distribution = .fillEqually
                rowStack.spacing = DashboardMetrics.gridGap
                rowStack.translatesAutoresizingMaskIntoConstraints = false

                for item in slice {
                    let card = PluginMetricCardView()
                    card.translatesAutoresizingMaskIntoConstraints = false
                    card.configure(item: item, selected: item.rowIndex == currentRow)
                    card.onClick = { [weak self] row in
                        self?.selectAndActivate(rowIndex: row)
                    }
                    card.heightAnchor.constraint(greaterThanOrEqualToConstant: DashboardMetrics.kpiCardHeight)
                        .isActive = true
                    rowStack.addArrangedSubview(card)
                    cardViewsByRow[item.rowIndex] = card
                }

                // Pad trailing empty slots only on multi-row grids so single short rows fill cleanly.
                if kpiItems.count > columns, slice.count < columns {
                    for _ in 0..<(columns - slice.count) {
                        let spacer = NSView()
                        spacer.translatesAutoresizingMaskIntoConstraints = false
                        rowStack.addArrangedSubview(spacer)
                    }
                }

                documentStack.addArrangedSubview(rowStack)
                rowStack.widthAnchor.constraint(
                    equalTo: documentStack.widthAnchor, constant: -DashboardMetrics.inset * 2
                ).isActive = true
                idx = end
            }
        }

        if !rangeItems.isEmpty {
            let groupCard = PluginRangeGroupCardView()
            groupCard.translatesAutoresizingMaskIntoConstraints = false
            let rows = groupCard.configure(
                items: rangeItems,
                visuals: visuals,
                selectedRow: currentRow,
                onClick: { [weak self] row in self?.selectAndActivate(rowIndex: row) }
            )
            for (row, view) in rows {
                cardViewsByRow[row] = view
            }
            documentStack.addArrangedSubview(groupCard)
            groupCard.widthAnchor.constraint(
                equalTo: documentStack.widthAnchor, constant: -DashboardMetrics.inset * 2
            ).isActive = true
        }

        if !secondaryItems.isEmpty {
            let listStack = NSStackView()
            listStack.orientation = .vertical
            listStack.alignment = .leading
            listStack.spacing = DashboardMetrics.elementGap
            listStack.translatesAutoresizingMaskIntoConstraints = false
            for item in secondaryItems {
                let rowView = PluginSecondaryRowView()
                rowView.translatesAutoresizingMaskIntoConstraints = false
                rowView.configure(item: item, selected: item.rowIndex == currentRow)
                rowView.onClick = { [weak self] row in
                    self?.selectAndActivate(rowIndex: row)
                }
                listStack.addArrangedSubview(rowView)
                NSLayoutConstraint.activate([
                    rowView.widthAnchor.constraint(equalTo: listStack.widthAnchor),
                    rowView.heightAnchor.constraint(equalToConstant: DashboardMetrics.secondaryRowHeight),
                ])
                cardViewsByRow[item.rowIndex] = rowView
            }
            documentStack.addArrangedSubview(listStack)
            listStack.widthAnchor.constraint(
                equalTo: documentStack.widthAnchor, constant: -DashboardMetrics.inset * 2
            ).isActive = true
        }
    }

    /// Cycles the top filter tab bar via keyboard Tab / Shift+Tab.
    @discardableResult
    public func cycleFilterTab(delta: Int) -> Bool {
        guard !tabBar.isHidden else { return false }
        return tabBar.cycleSelection(delta: delta)
    }

    /// Moves keyboard focus across hero, KPI grid, and secondary rows.
    @discardableResult
    public func moveSelection(rowDelta: Int, colDelta: Int) -> Int? {
        guard !orderedRowIndices.isEmpty else { return nil }
        let current = selectedDisplayIndex ?? 0
        let next = Self.nextIndex(
            current: current,
            heroCount: heroCount,
            kpiCount: kpiCount,
            totalCount: orderedRowIndices.count,
            columns: columns,
            rowDelta: rowDelta,
            colDelta: colDelta
        )
        selectedDisplayIndex = next
        refreshSelectionVisuals()
        let rowIdx = orderedRowIndices[next]
        onSelect?(rowIdx)
        return rowIdx
    }

    /// Pure 2D dashboard navigation math (tested directly by headless unit tests).
    public static func nextIndex(
        current: Int,
        heroCount: Int,
        kpiCount: Int,
        totalCount: Int,
        columns: Int,
        rowDelta: Int,
        colDelta: Int
    ) -> Int {
        guard totalCount > 0 else { return 0 }
        let cols = max(1, columns)
        let clamped = min(max(current, 0), totalCount - 1)
        let kpiStart = heroCount
        let kpiEnd = heroCount + kpiCount

        if colDelta != 0 {
            if clamped >= kpiStart && clamped < kpiEnd {
                return min(max(clamped + colDelta, kpiStart), kpiEnd - 1)
            }
            return min(max(clamped + colDelta, 0), totalCount - 1)
        }

        guard rowDelta != 0 else { return clamped }

        if rowDelta > 0 {
            if clamped < kpiStart {
                return min(kpiStart, totalCount - 1)
            }
            if clamped < kpiEnd {
                let offset = clamped - kpiStart
                let nextOffset = offset + cols
                if nextOffset < kpiCount {
                    return kpiStart + nextOffset
                }
                if kpiEnd < totalCount {
                    return kpiEnd
                }
                return kpiEnd - 1
            }
            return min(clamped + 1, totalCount - 1)
        } else {
            if clamped < kpiStart {
                return 0
            }
            if clamped < kpiEnd {
                let offset = clamped - kpiStart
                if offset >= cols {
                    return kpiStart + offset - cols
                }
                return heroCount > 0 ? 0 : clamped
            }
            if clamped == kpiEnd {
                if kpiCount > 0 {
                    let lastRowStart = ((kpiCount - 1) / cols) * cols
                    return kpiStart + lastRowStart
                }
                return heroCount > 0 ? 0 : 0
            }
            return max(clamped - 1, 0)
        }
    }

    private func selectAndActivate(rowIndex: Int) {
        if let pos = orderedRowIndices.firstIndex(of: rowIndex) {
            selectedDisplayIndex = pos
            refreshSelectionVisuals()
            onSelect?(rowIndex)
        }
        onActivate?(rowIndex)
    }

    private func makePlacedView(
        for item: PluginDashboardItem,
        visuals: PluginVisualsState,
        selected: Bool,
        matchVisualHeight: Bool = false
    ) -> NSView {
        if let card = PluginVisualCardFactory.makeCard(
            item: item,
            visuals: visuals,
            selected: selected,
            onClick: { [weak self] row in self?.selectAndActivate(rowIndex: row) }
        ) {
            return card
        }
        let kpi = PluginMetricCardView()
        kpi.translatesAutoresizingMaskIntoConstraints = false
        kpi.configure(item: item, selected: selected, useGlassSurface: true)
        kpi.onClick = { [weak self] row in self?.selectAndActivate(rowIndex: row) }
        let minH = matchVisualHeight ? VisualPrimitiveMetrics.compassCardHeight : DashboardMetrics.kpiCardHeight
        kpi.heightAnchor.constraint(greaterThanOrEqualToConstant: minH).isActive = true
        return kpi
    }

    private func refreshSelectionVisuals() {
        let selectedRow = self.selectedRowIndex
        for (row, item) in itemsByRow {
            let isSel = row == selectedRow
            if let banner = cardViewsByRow[row] as? PluginHeroBannerView {
                banner.configure(item: item, selected: isSel)
            } else if let atmoHero = cardViewsByRow[row] as? PluginAtmosphericHeroView {
                atmoHero.applySelection(selected: isSel)
            } else if let cell = cardViewsByRow[row] as? PluginTelemetryCellView {
                cell.applySelection(selected: isSel)
            } else if let card = cardViewsByRow[row] as? PluginMetricCardView {
                card.configure(item: item, selected: isSel)
            } else if let visualCard = cardViewsByRow[row] as? PluginVisualCardView {
                visualCard.applySelection(selected: isSel)
            } else if let rangeCard = cardViewsByRow[row] as? PluginRangeRowCardView {
                rangeCard.applySelection(selected: isSel)
            } else if let secondary = cardViewsByRow[row] as? PluginSecondaryRowView {
                secondary.configure(item: item, selected: isSel)
            }
        }
        if let selectedRow, let view = cardViewsByRow[selectedRow] {
            documentStack.scrollToVisible(view.frame)
        }
    }

    private func makeSpeedTestSurface() -> SpeedTestSurfaceView {
        let surface = SpeedTestSurfaceView()
        surface.translatesAutoresizingMaskIntoConstraints = false
        surface.onActivateRow = { [weak self] row in self?.selectAndActivate(rowIndex: row) }
        addSubview(surface)
        NSLayoutConstraint.activate([
            surface.leadingAnchor.constraint(equalTo: leadingAnchor),
            surface.trailingAnchor.constraint(equalTo: trailingAnchor),
            surface.topAnchor.constraint(equalTo: topAnchor),
            surface.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
        speedTestSurface = surface
        return surface
    }
}

@MainActor
final class FlippedClipView: NSClipView {
    override var isFlipped: Bool { true }
}
