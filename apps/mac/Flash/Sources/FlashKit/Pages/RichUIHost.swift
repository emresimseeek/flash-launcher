import AppKit
import FlashCore

/// Parsed M6a rich-UI layout metadata for the active plugin block.
public struct PluginRichUIState: Equatable, Sendable {
    public struct Section: Equatable, Sendable {
        public let startRow: Int
        public let count: Int
        public let title: String
    }

    public struct FilterOption: Equatable, Sendable {
        public let value: String
        public let title: String
        public let selected: Bool
    }

    public struct Badge: Equatable, Sendable {
        public let text: String
        public let tone: UInt32
        public let icon: String
    }

    public struct EmptyState: Equatable, Sendable {
        public let title: String
        public let description: String
        public let icon: String
    }

    public struct Metric: Equatable, Sendable {
        public let value: String
        public let tone: UInt32
        public let progressPermille: UInt32?

        public init(value: String, tone: UInt32, progressPermille: UInt32?) {
            self.value = value
            self.tone = tone
            self.progressPermille = progressPermille
        }
    }

    public struct Sparkline: Equatable, Sendable {
        public let tone: UInt32
        public let values: [UInt16]

        public init(tone: UInt32, values: [UInt16]) {
            self.tone = tone
            self.values = values
        }
    }

    public let info: BlockLayoutInfo
    public let sections: [Section]
    public let filterPlaceholder: String
    public let filterOptions: [FilterOption]
    public let emptyState: EmptyState?
    public let badgesByRow: [Int: [Badge]]
    public let iconsByRow: [Int: String]
    public let paginationCursor: String
    public let heroRow: Int?
    public let metricsByRow: [Int: Metric]
    public let sparklinesByRow: [Int: Sparkline]
    public let visuals: PluginVisualsState

    public init(info: BlockLayoutInfo = BlockLayoutInfo(), records: [LayoutRecord] = []) {
        self.info = info
        var sections: [Section] = []
        var filterPlaceholder = ""
        var filterOptions: [FilterOption] = []
        var emptyState: EmptyState?
        var badgesByRow: [Int: [Badge]] = [:]
        var iconsByRow: [Int: String] = [:]
        var paginationCursor = ""
        var heroRow: Int?
        var metricsByRow: [Int: Metric] = [:]
        var sparklinesByRow: [Int: Sparkline] = [:]

        for rec in records {
            switch rec.kind {
            case .section:
                sections.append(Section(startRow: Int(rec.row), count: Int(rec.count), title: rec.text))
            case .item:
                break
            case .filterOption:
                filterOptions.append(
                    FilterOption(value: rec.imageRef, title: rec.text, selected: rec.flags != 0 || rec.row != 0)
                )
            case .filterPlaceholder:
                filterPlaceholder = rec.text
            case .emptyState:
                let parts = rec.text.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: false)
                let title = parts.first.map(String.init) ?? ""
                let desc = parts.count > 1 ? String(parts[1]) : ""
                emptyState = EmptyState(title: title, description: desc, icon: rec.imageRef)
            case .badge:
                badgesByRow[Int(rec.row), default: []].append(
                    Badge(text: rec.text, tone: rec.flags, icon: rec.imageRef)
                )
            case .rowIcon:
                iconsByRow[Int(rec.row)] = rec.imageRef.isEmpty ? rec.text : rec.imageRef
            case .paginationCursor:
                paginationCursor = rec.text
            case .hero:
                heroRow = Int(rec.row)
            case .metric:
                metricsByRow[Int(rec.row)] = Metric(
                    value: rec.text,
                    tone: rec.flags,
                    progressPermille: rec.progressPermille
                )
            case .sparkline:
                let vals = rec.sparklineValues
                if !vals.isEmpty {
                    sparklinesByRow[Int(rec.row)] = Sparkline(tone: rec.flags, values: vals)
                }
            default:
                break
            }
        }

        self.sections = sections
        self.filterPlaceholder = filterPlaceholder
        self.filterOptions = filterOptions
        self.emptyState = emptyState
        self.badgesByRow = badgesByRow
        self.iconsByRow = iconsByRow
        self.paginationCursor = paginationCursor
        self.heroRow = heroRow
        self.metricsByRow = metricsByRow
        self.sparklinesByRow = sparklinesByRow
        self.visuals = PluginVisualsState(records: records)
    }

    public var hasRichChrome: Bool {
        info.splitView || info.hasFilter || info.hasMore || info.hasEmptyView || !sections.isEmpty || heroRow != nil
            || !visuals.isEmpty
    }
}

/// Manages M6a rich-UI overlays inside `PanelContentView` without growing `LauncherPanel.swift`:
/// split-view detail `DocumentPane`, header filter dropdown + pagination trigger bar, and empty view.
@MainActor
public final class PluginRichOverlayController {
    private var splitContainer: NSView?
    private var splitDivider: NSView?
    private var splitDocument: DocumentPane?
    private var filterBar: NSView?
    private var filterPopUp: NSPopUpButton?
    private var loadMoreButton: NSButton?
    private var emptyView: NSView?
    private var heroBanner: PluginHeroBannerView?
    private weak var heroScrollHost: NSScrollView?
    private var isSuspended = false

    private var currentFilterValues: [String] = []
    private weak var lastContentView: PanelContentView?
    public private(set) var state = PluginRichUIState()
    public private(set) var lastDetailRuns: [DocRun] = []

    public var onFilterSelected: (@MainActor (String) -> Void)?
    public var onLoadMore: (@MainActor (String) -> Void)?
    public var onHeroActivated: (@MainActor (Int) -> Void)?

    public init() {}

    public func apply(
        state: PluginRichUIState,
        rowCount: Int,
        heroItem: PluginDashboardItem? = nil,
        in content: PanelContentView
    ) {
        self.state = state
        self.lastContentView = content
        syncFilterBar(state: state, in: content)
        syncEmptyView(state: state, rowCount: rowCount, in: content)
        syncHeroBanner(heroItem: heroItem, rowCount: rowCount, in: content)
        if !state.info.splitView || rowCount == 0 {
            content.showsPluginSplitDetail = false
            clearSplitDetail()
        } else {
            content.showsPluginSplitDetail = true
            ensureSplitDetailMounted(in: content)
        }
    }

    public var hasHeroBanner: Bool { heroBanner != nil }

    public func showSplitDetail(runs: [DocRun], in content: PanelContentView) {
        lastDetailRuns = runs
        guard state.info.splitView else {
            clearSplitDetail()
            return
        }
        ensureSplitDetailMounted(in: content)
        splitDocument?.show(runs: runs)
    }

    public func setSuspended(_ suspended: Bool) {
        guard isSuspended != suspended else { return }
        isSuspended = suspended
        splitContainer?.isHidden = suspended
        filterBar?.isHidden = suspended
        emptyView?.isHidden = suspended
        heroBanner?.isHidden = suspended
    }

    public func clear() {
        state = PluginRichUIState()
        lastDetailRuns = []
        lastContentView?.showsPluginSplitDetail = false
        lastContentView?.pluginTopInset = 0
        lastContentView = nil
        clearSplitDetail()
        clearFilterBar()
        clearEmptyView()
        clearHeroBanner()
    }

    private func ensureSplitDetailMounted(in content: PanelContentView) {
        if let existing = splitContainer {
            existing.isHidden = isSuspended
            return
        }
        let hostParent = content.scroll.superview ?? content
        let container = NSView()
        container.wantsLayer = true
        container.layer?.backgroundColor = FlashColor.bgWindow.cgColor
        container.translatesAutoresizingMaskIntoConstraints = false
        container.isHidden = isSuspended
        container.setAccessibilityIdentifier("flash.plugin.splitDetail")

        let divider = NSView()
        divider.wantsLayer = true
        divider.layer?.backgroundColor = FlashColor.strokeDivider.cgColor
        divider.translatesAutoresizingMaskIntoConstraints = false

        let pane = DocumentPane()
        pane.onOpenLink = { url in NSWorkspace.shared.open(url) }
        pane.translatesAutoresizingMaskIntoConstraints = false

        container.addSubview(divider)
        container.addSubview(pane)
        if content.bottomScrim.superview === hostParent {
            hostParent.addSubview(container, positioned: .below, relativeTo: content.bottomScrim)
        } else {
            hostParent.addSubview(container)
        }

        let topInset = PanelMetrics.listTop + content.pluginTopInset
        let leadingRatio = NSLayoutConstraint(
            item: container,
            attribute: .leading,
            relatedBy: .equal,
            toItem: hostParent,
            attribute: .trailing,
            multiplier: SurfaceCraftMetrics.pluginSplitLeftRatio,
            constant: .zero
        )
        NSLayoutConstraint.activate([
            leadingRatio,
            container.trailingAnchor.constraint(equalTo: hostParent.trailingAnchor),
            container.topAnchor.constraint(equalTo: hostParent.topAnchor, constant: topInset),
            container.bottomAnchor.constraint(equalTo: hostParent.bottomAnchor, constant: -PanelMetrics.footerHeight),

            divider.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            divider.topAnchor.constraint(equalTo: container.topAnchor),
            divider.bottomAnchor.constraint(equalTo: container.bottomAnchor),
            divider.widthAnchor.constraint(equalToConstant: RichUIMetrics.dividerWidth),

            pane.leadingAnchor.constraint(equalTo: divider.trailingAnchor),
            pane.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            pane.topAnchor.constraint(equalTo: container.topAnchor),
            pane.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        splitContainer = container
        splitDivider = divider
        splitDocument = pane
    }

    private func clearSplitDetail() {
        splitContainer?.removeFromSuperview()
        splitContainer = nil
        splitDivider = nil
        splitDocument = nil
        lastDetailRuns = []
    }

    private func syncFilterBar(state: PluginRichUIState, in content: PanelContentView) {
        let showFilter = state.info.hasFilter && !state.filterOptions.isEmpty
        let showMore = state.info.hasMore && !state.paginationCursor.isEmpty
        guard showFilter || showMore else {
            content.pluginTopInset = 0
            clearFilterBar()
            return
        }
        if showFilter, state.info.filterTabs {
            clearFilterBar()
            content.pluginTopInset = SurfaceCraftMetrics.gridTabBarHeight
            let hostParent = content.scroll.superview ?? content
            let bar = NSView()
            bar.wantsLayer = true
            bar.translatesAutoresizingMaskIntoConstraints = false
            bar.setAccessibilityIdentifier("flash.plugin.filterBar")

            let stack = NSStackView()
            stack.orientation = .horizontal
            stack.alignment = .centerY
            stack.spacing = SurfaceCraftMetrics.gridTabGap
            stack.translatesAutoresizingMaskIntoConstraints = false

            let dark = content.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            currentFilterValues = state.filterOptions.map(\.value)
            for (idx, opt) in state.filterOptions.enumerated() {
                let btn = NSButton(title: opt.title, target: self, action: #selector(filterTabClicked(_:)))
                btn.tag = idx
                btn.isBordered = false
                btn.bezelStyle = .regularSquare
                btn.wantsLayer = true
                btn.layer?.cornerRadius = SurfaceCraftMetrics.gridTabRadius
                btn.layer?.backgroundColor =
                    opt.selected ? SurfaceCraftMetrics.gridTabActive(dark: dark).cgColor : nil
                btn.attributedTitle = NSAttributedString(
                    string: opt.title,
                    attributes: [
                        .font: SurfaceCraftMetrics.gridTabFont,
                        .foregroundColor: opt.selected ? FlashColor.textPrimary : FlashColor.textSecondary,
                    ]
                )
                btn.translatesAutoresizingMaskIntoConstraints = false
                btn.widthAnchor.constraint(
                    equalToConstant: btn.fittingSize.width + SurfaceCraftMetrics.gridTabPadH * 2
                ).isActive = true
                btn.heightAnchor.constraint(
                    equalToConstant: btn.fittingSize.height + SurfaceCraftMetrics.gridTabPadV * 2
                ).isActive = true
                stack.addArrangedSubview(btn)
            }

            let divider = NSView()
            divider.wantsLayer = true
            divider.layer?.backgroundColor = SurfaceCraftMetrics.gridBorderRest(dark: dark).cgColor
            divider.translatesAutoresizingMaskIntoConstraints = false

            bar.addSubview(stack)
            bar.addSubview(divider)
            hostParent.addSubview(bar)

            NSLayoutConstraint.activate([
                bar.leadingAnchor.constraint(equalTo: hostParent.leadingAnchor),
                bar.trailingAnchor.constraint(equalTo: hostParent.trailingAnchor),
                bar.topAnchor.constraint(
                    equalTo: hostParent.topAnchor,
                    constant: PanelMetrics.searchRowHeight + PanelMetrics.dividerWidth),
                bar.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.gridTabBarHeight),

                stack.leadingAnchor.constraint(equalTo: bar.leadingAnchor, constant: SurfaceCraftMetrics.gridTileInset),
                stack.centerYAnchor.constraint(equalTo: bar.centerYAnchor),

                divider.leadingAnchor.constraint(equalTo: bar.leadingAnchor),
                divider.trailingAnchor.constraint(equalTo: bar.trailingAnchor),
                divider.bottomAnchor.constraint(equalTo: bar.bottomAnchor),
                divider.heightAnchor.constraint(equalToConstant: SurfaceCraftMetrics.gridInspectorDividerHeight),
            ])
            filterBar = bar
            return
        }

        content.pluginTopInset = 0
        if filterPopUp == nil {
            clearFilterBar()
        }
        let bar = filterBar ?? makeFilterBar(in: content)
        filterBar = bar

        if showFilter, let popUp = filterPopUp {
            popUp.removeAllItems()
            currentFilterValues = state.filterOptions.map(\.value)
            for opt in state.filterOptions {
                popUp.addItem(withTitle: opt.title)
            }
            if let idx = state.filterOptions.firstIndex(where: \.selected) {
                popUp.selectItem(at: idx)
            }
            popUp.isHidden = false
        } else {
            filterPopUp?.isHidden = true
        }

        loadMoreButton?.isHidden = !showMore
    }

    @objc private func filterTabClicked(_ sender: NSButton) {
        let idx = sender.tag
        guard currentFilterValues.indices.contains(idx) else { return }
        onFilterSelected?(currentFilterValues[idx])
    }

    private func makeFilterBar(in content: PanelContentView) -> NSView {
        let hostParent = content.scroll.superview ?? content
        let bar = NSView()
        bar.wantsLayer = true
        bar.translatesAutoresizingMaskIntoConstraints = false
        bar.setAccessibilityIdentifier("flash.plugin.filterBar")

        let popUp = NSPopUpButton(frame: .zero, pullsDown: false)
        popUp.font = RichUIMetrics.filterFont
        popUp.target = self
        popUp.action = #selector(filterChanged(_:))
        popUp.translatesAutoresizingMaskIntoConstraints = false
        popUp.setAccessibilityIdentifier("flash.plugin.filter")

        let more = NSButton(title: "Load More", target: self, action: #selector(loadMorePressed(_:)))
        more.bezelStyle = .rounded
        more.font = RichUIMetrics.filterFont
        more.translatesAutoresizingMaskIntoConstraints = false
        more.setAccessibilityIdentifier("flash.plugin.loadMore")

        let stack = NSStackView(views: [popUp, more])
        stack.orientation = .horizontal
        stack.alignment = .centerY
        stack.spacing = RichUIMetrics.hudGap
        stack.translatesAutoresizingMaskIntoConstraints = false
        bar.addSubview(stack)
        hostParent.addSubview(bar)

        NSLayoutConstraint.activate([
            bar.trailingAnchor.constraint(
                equalTo: hostParent.trailingAnchor,
                constant: -(PanelMetrics.listSidePadding + RichUIMetrics.filterBarPaddingH)),
            bar.topAnchor.constraint(equalTo: hostParent.topAnchor, constant: PanelMetrics.listTop),
            bar.heightAnchor.constraint(equalToConstant: RichUIMetrics.filterBarHeight),
            stack.leadingAnchor.constraint(equalTo: bar.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: bar.trailingAnchor),
            stack.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
            popUp.widthAnchor.constraint(greaterThanOrEqualToConstant: RichUIMetrics.filterMinWidth),
        ])
        filterPopUp = popUp
        loadMoreButton = more
        return bar
    }

    private func clearFilterBar() {
        filterBar?.removeFromSuperview()
        filterBar = nil
        filterPopUp = nil
        loadMoreButton = nil
        currentFilterValues = []
    }

    private func syncEmptyView(state: PluginRichUIState, rowCount: Int, in content: PanelContentView) {
        guard rowCount == 0, let empty = state.emptyState else {
            clearEmptyView()
            return
        }
        clearEmptyView()
        let hostParent = content.scroll.superview ?? content
        let overlay = NSView()
        overlay.wantsLayer = true
        overlay.layer?.backgroundColor = FlashColor.bgWindow.cgColor
        overlay.translatesAutoresizingMaskIntoConstraints = false
        overlay.setAccessibilityIdentifier("flash.plugin.emptyView")

        var views: [NSView] = []
        if let symbol = RichUISymbols.symbolName(for: empty.icon) {
            let img = NSImageView()
            img.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
            img.contentTintColor = FlashColor.textSecondary
            img.imageScaling = .scaleProportionallyDown
            img.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([
                img.widthAnchor.constraint(equalToConstant: RichUIMetrics.emptyIconSize),
                img.heightAnchor.constraint(equalToConstant: RichUIMetrics.emptyIconSize),
            ])
            views.append(img)
        }
        let titleLabel = NSTextField(labelWithString: empty.title)
        titleLabel.font = RichUIMetrics.emptyTitleFont
        titleLabel.textColor = FlashColor.textPrimary
        titleLabel.alignment = .center
        views.append(titleLabel)

        if !empty.description.isEmpty {
            let descLabel = NSTextField(wrappingLabelWithString: empty.description)
            descLabel.font = RichUIMetrics.emptyDescriptionFont
            descLabel.textColor = FlashColor.textSecondary
            descLabel.alignment = .center
            descLabel.preferredMaxLayoutWidth = RichUIMetrics.emptyMaxWidth
            views.append(descLabel)
        }

        let stack = NSStackView(views: views)
        stack.orientation = .vertical
        stack.alignment = .centerX
        stack.spacing = RichUIMetrics.emptyStackGap
        stack.translatesAutoresizingMaskIntoConstraints = false
        overlay.addSubview(stack)
        hostParent.addSubview(overlay)

        NSLayoutConstraint.activate([
            overlay.leadingAnchor.constraint(equalTo: hostParent.leadingAnchor),
            overlay.trailingAnchor.constraint(equalTo: hostParent.trailingAnchor),
            overlay.topAnchor.constraint(equalTo: hostParent.topAnchor, constant: PanelMetrics.listTop),
            overlay.bottomAnchor.constraint(equalTo: hostParent.bottomAnchor, constant: -PanelMetrics.footerHeight),
            stack.centerXAnchor.constraint(equalTo: overlay.centerXAnchor),
            stack.centerYAnchor.constraint(equalTo: overlay.centerYAnchor),
        ])
        emptyView = overlay
    }

    private func clearEmptyView() {
        emptyView?.removeFromSuperview()
        emptyView = nil
    }

    private func syncHeroBanner(
        heroItem: PluginDashboardItem?,
        rowCount: Int,
        in content: PanelContentView
    ) {
        guard rowCount > 0, let heroItem else {
            clearHeroBanner()
            return
        }
        let banner = heroBanner ?? PluginHeroBannerView()
        banner.translatesAutoresizingMaskIntoConstraints = false
        banner.configure(item: heroItem, selected: false)
        banner.onClick = { [weak self] row in
            self?.onHeroActivated?(row)
        }
        let bannerHeight =
            heroItem.sparkline != nil ? DashboardMetrics.heroHeight : DashboardMetrics.heroCompactHeight
        if heroBanner == nil {
            let hostParent = content.scroll.superview ?? content
            if content.bottomScrim.superview === hostParent {
                hostParent.addSubview(banner, positioned: .below, relativeTo: content.bottomScrim)
            } else {
                hostParent.addSubview(banner)
            }
            let pad = DashboardMetrics.inset
            NSLayoutConstraint.activate([
                banner.leadingAnchor.constraint(
                    equalTo: hostParent.leadingAnchor, constant: PanelMetrics.listSidePadding + pad),
                banner.trailingAnchor.constraint(
                    equalTo: hostParent.trailingAnchor, constant: -(PanelMetrics.listSidePadding + pad)),
                banner.topAnchor.constraint(
                    equalTo: hostParent.topAnchor, constant: PanelMetrics.listTop + DashboardMetrics.elementGap),
                banner.heightAnchor.constraint(equalToConstant: bannerHeight),
            ])
            heroBanner = banner
            heroScrollHost = content.scroll
        }
        banner.isHidden = isSuspended
        var insets = content.scroll.contentInsets
        insets.top = bannerHeight + DashboardMetrics.sectionGap
        content.scroll.contentInsets = insets
    }

    private func clearHeroBanner() {
        heroBanner?.removeFromSuperview()
        heroBanner = nil
        if let scroll = heroScrollHost {
            var insets = scroll.contentInsets
            insets.top = .zero
            scroll.contentInsets = insets
            heroScrollHost = nil
        }
    }

    @objc private func filterChanged(_ sender: NSPopUpButton) {
        let idx = sender.indexOfSelectedItem
        guard idx >= 0, idx < currentFilterValues.count else { return }
        onFilterSelected?(currentFilterValues[idx])
    }

    @objc private func loadMorePressed(_ sender: NSButton) {
        guard !state.paginationCursor.isEmpty else { return }
        onLoadMore?(state.paginationCursor)
    }
}
