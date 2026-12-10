import AppKit
import Foundation

/// Centered Space Black Matte `NSPanel` for the Visual Window Switcher card grid.
/// Created lazily on show and destroyed on hide so hidden state keeps zero panels and zero timers.
@MainActor
public final class VisualSwitcherOverlayPanel: NSPanel {
    private let contentViewBox: VisualSwitcherContentView
    private let ordersOnScreen: Bool
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedCardCount: Int {
        contentViewBox.renderedCardCount
    }

    public var onQueryChanged: (@MainActor (String) -> Void)? {
        get { contentViewBox.onQueryChanged }
        set { contentViewBox.onQueryChanged = newValue }
    }

    public var onNavigate: (@MainActor (VisualSwitcherNavAction) -> Void)? {
        get { contentViewBox.onNavigate }
        set { contentViewBox.onNavigate = newValue }
    }

    public var onSelectIndex: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onSelectIndex }
        set { contentViewBox.onSelectIndex = newValue }
    }

    public var onActivateSelected: (@MainActor () -> Void)? {
        get { contentViewBox.onActivateSelected }
        set { contentViewBox.onActivateSelected = newValue }
    }

    public var onQuickSelect: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onQuickSelect }
        set { contentViewBox.onQuickSelect = newValue }
    }

    public var onClose: (@MainActor () -> Void)? {
        get { contentViewBox.onClose }
        set { contentViewBox.onClose = newValue }
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider ?? Self.defaultVisibleFrame
        self.ordersOnScreen = ordersOnScreen
        let initialSize = Self.panelSize(cardCount: 0, columns: VisualSwitcherMetrics.minColumns)
        let initialRect = NSRect(origin: .zero, size: initialSize)
        self.contentViewBox = VisualSwitcherContentView(frame: initialRect)
        super.init(
            contentRect: initialRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        becomesKeyOnlyIfNeeded = false
        level = .floating
        hidesOnDeactivate = false
        ignoresMouseEvents = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        isMovable = false
        animationBehavior = .none
        setAccessibilityIdentifier("flash.visualswitcher.panel")
        setAccessibilityLabel("Visual Window Switcher")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: VisualSwitcherSnapshot) {
        let size = Self.panelSize(cardCount: snapshot.cards.count, columns: snapshot.columns)
        let frame = Self.centeredFrame(size: size, in: screenFrameProvider())
        setFrame(frame, display: false)
        contentViewBox.frame = NSRect(origin: .zero, size: frame.size)
        contentViewBox.render(snapshot: snapshot)
        if !isShown {
            isShown = true
            if ordersOnScreen {
                makeKeyAndOrderFront(nil)
                contentViewBox.focusSearchField(in: self)
            }
        }
    }

    public func hidePanel() {
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
        }
    }

    public override func cancelOperation(_ sender: Any?) {
        onClose?()
    }

    public override func keyDown(with event: NSEvent) {
        if handleKeyEvent(event) {
            return
        }
        super.keyDown(with: event)
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if handleKeyEvent(event) {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    private func handleKeyEvent(_ event: NSEvent) -> Bool {
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        switch event.keyCode {
        case VisualSwitcherMetrics.escapeKeyCode:
            onClose?()
            return true
        case VisualSwitcherMetrics.returnKeyCode, VisualSwitcherMetrics.enterKeyCode:
            onActivateSelected?()
            return true
        case VisualSwitcherMetrics.tabKeyCode:
            onNavigate?(flags.contains(.shift) ? .previous : .next)
            return true
        case VisualSwitcherMetrics.downArrowKeyCode:
            onNavigate?(.rowDown)
            return true
        case VisualSwitcherMetrics.upArrowKeyCode:
            onNavigate?(.rowUp)
            return true
        case VisualSwitcherMetrics.leftArrowKeyCode:
            if contentViewBox.isSearchEmpty || flags.contains(.command) {
                onNavigate?(.previous)
                return true
            }
            return false
        case VisualSwitcherMetrics.rightArrowKeyCode:
            if contentViewBox.isSearchEmpty || flags.contains(.command) {
                onNavigate?(.next)
                return true
            }
            return false
        default:
            break
        }

        if let chars = event.charactersIgnoringModifiers, chars.count == 1,
            let scalar = chars.unicodeScalars.first,
            let digit = Int(String(scalar)),
            digit >= VisualSwitcherMetrics.quickSelectMin,
            digit <= VisualSwitcherMetrics.quickSelectMax
        {
            let allowQuickJump = flags.contains(.command) || (flags.isEmpty && contentViewBox.isSearchEmpty)
            if allowQuickJump {
                onQuickSelect?(digit)
                return true
            }
        }
        return false
    }

    public static func panelSize(cardCount: Int, columns: Int) -> NSSize {
        let clampedCols = max(VisualSwitcherMetrics.minColumns, min(columns, VisualSwitcherMetrics.maxColumns))
        let gridWidth =
            CGFloat(clampedCols) * VisualSwitcherMetrics.cardWidth
            + CGFloat(max(0, clampedCols - 1)) * VisualSwitcherMetrics.cardGap
        let rawWidth = gridWidth + VisualSwitcherMetrics.panelPadding * VisualSwitcherMetrics.halfDivisor
        let width = min(max(rawWidth, VisualSwitcherMetrics.panelMinWidth), VisualSwitcherMetrics.panelMaxWidth)

        let bodyHeight: CGFloat
        if cardCount <= 0 {
            bodyHeight = VisualSwitcherMetrics.emptyStateHeight
        } else {
            let totalRows = (cardCount + clampedCols - 1) / clampedCols
            let visibleRows = min(totalRows, VisualSwitcherMetrics.maxVisibleRows)
            bodyHeight =
                CGFloat(visibleRows) * VisualSwitcherMetrics.cardHeight
                + CGFloat(max(0, visibleRows - 1)) * VisualSwitcherMetrics.cardGap
        }

        let height =
            VisualSwitcherMetrics.panelPadding * VisualSwitcherMetrics.halfDivisor
            + VisualSwitcherMetrics.searchRowHeight
            + VisualSwitcherMetrics.sectionGap
            + bodyHeight
            + VisualSwitcherMetrics.sectionGap
            + VisualSwitcherMetrics.footerHeight
        return NSSize(width: width, height: height)
    }

    public static func centeredFrame(size: NSSize, in screenFrame: NSRect) -> NSRect {
        let horizontalMargin = VisualSwitcherMetrics.screenMargin * VisualSwitcherMetrics.halfDivisor
        let maxW = max(VisualSwitcherMetrics.panelMinWidth, screenFrame.width - horizontalMargin)
        let width = min(size.width, maxW)
        let x = screenFrame.minX + ((screenFrame.width - width) / VisualSwitcherMetrics.halfDivisor).rounded()
        let y = screenFrame.minY + ((screenFrame.height - size.height) / VisualSwitcherMetrics.halfDivisor).rounded()
        return NSRect(x: x, y: y, width: width, height: size.height)
    }

    private static func defaultVisibleFrame() -> NSRect {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            return screen.visibleFrame
        }
        return NSRect(
            x: 0,
            y: 0,
            width: VisualSwitcherMetrics.fallbackScreenWidth,
            height: VisualSwitcherMetrics.fallbackScreenHeight
        )
    }
}

@MainActor
private final class VisualSwitcherContentView: NSView, NSTextFieldDelegate {
    private let searchContainer = NSView()
    private let searchIcon = NSImageView()
    private let searchField = NSTextField()
    private let countLabel = NSTextField(labelWithString: "")
    private let scrollView = NSScrollView()
    private let gridContainer = FlippedGridView()
    private let emptyLabel = NSTextField(labelWithString: "No matching windows")
    private let footerLabel = NSTextField(
        labelWithString: "Tab / Arrows Navigate \u{00B7} Enter Switch \u{00B7} 1-9 Quick Jump \u{00B7} Esc Close"
    )
    private var cardViews: [VisualSwitcherCardView] = []
    private var latestSnapshot: VisualSwitcherSnapshot?
    private var isUpdatingSearchField = false

    var onQueryChanged: (@MainActor (String) -> Void)?
    var onNavigate: (@MainActor (VisualSwitcherNavAction) -> Void)?
    var onSelectIndex: (@MainActor (Int) -> Void)?
    var onActivateSelected: (@MainActor () -> Void)?
    var onQuickSelect: (@MainActor (Int) -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedCardCount: Int {
        cardViews.count
    }

    var isSearchEmpty: Bool {
        searchField.stringValue.isEmpty
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = VisualSwitcherMetrics.panelCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = VisualSwitcherMetrics.cardBorderWidth

        configureSearchBar()
        configureScrollGrid()
        configureFooter()
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    func focusSearchField(in window: NSWindow) {
        window.makeFirstResponder(searchField)
    }

    func render(snapshot: VisualSwitcherSnapshot) {
        latestSnapshot = snapshot
        if searchField.stringValue != snapshot.query {
            isUpdatingSearchField = true
            searchField.stringValue = snapshot.query
            isUpdatingSearchField = false
        }
        countLabel.stringValue = "\(snapshot.cards.count) / \(snapshot.totalCount)"
        rebuildCards(snapshot: snapshot)
        needsLayout = true
        layoutSubtreeIfNeeded()
        scrollSelectedIntoView(snapshot: snapshot)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    override func layout() {
        super.layout()
        let pad = VisualSwitcherMetrics.panelPadding
        let contentWidth = max(0, bounds.width - pad * VisualSwitcherMetrics.halfDivisor)

        let searchY = bounds.height - pad - VisualSwitcherMetrics.searchRowHeight
        searchContainer.frame = NSRect(
            x: pad,
            y: searchY,
            width: contentWidth,
            height: VisualSwitcherMetrics.searchRowHeight
        )
        layoutSearchContainer()

        footerLabel.frame = NSRect(
            x: pad,
            y: pad,
            width: contentWidth,
            height: VisualSwitcherMetrics.footerHeight
        )

        let gridBottom = pad + VisualSwitcherMetrics.footerHeight + VisualSwitcherMetrics.sectionGap
        let gridTop = searchY - VisualSwitcherMetrics.sectionGap
        let gridHeight = max(0, gridTop - gridBottom)
        let gridRect = NSRect(x: pad, y: gridBottom, width: contentWidth, height: gridHeight)
        scrollView.frame = gridRect
        let emptyY =
            gridBottom
            + ((gridHeight - VisualSwitcherMetrics.titleHeight) / VisualSwitcherMetrics.halfDivisor).rounded()
        emptyLabel.frame = NSRect(
            x: pad,
            y: emptyY,
            width: contentWidth,
            height: VisualSwitcherMetrics.titleHeight
        )

        layoutCards(in: contentWidth)
    }

    func controlTextDidChange(_ obj: Notification) {
        guard !isUpdatingSearchField else { return }
        onQueryChanged?(searchField.stringValue)
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        if commandSelector == #selector(NSResponder.insertNewline(_:)) {
            onActivateSelected?()
            return true
        }
        if commandSelector == #selector(NSResponder.cancelOperation(_:)) {
            onClose?()
            return true
        }
        if commandSelector == #selector(NSResponder.insertTab(_:)) {
            onNavigate?(.next)
            return true
        }
        if commandSelector == #selector(NSResponder.insertBacktab(_:)) {
            onNavigate?(.previous)
            return true
        }
        if commandSelector == #selector(NSResponder.moveDown(_:)) {
            onNavigate?(.rowDown)
            return true
        }
        if commandSelector == #selector(NSResponder.moveUp(_:)) {
            onNavigate?(.rowUp)
            return true
        }
        if commandSelector == #selector(NSResponder.moveRight(_:)), searchField.stringValue.isEmpty {
            onNavigate?(.next)
            return true
        }
        if commandSelector == #selector(NSResponder.moveLeft(_:)), searchField.stringValue.isEmpty {
            onNavigate?(.previous)
            return true
        }
        return false
    }

    private func configureSearchBar() {
        searchContainer.wantsLayer = true
        searchContainer.layer?.cornerRadius = VisualSwitcherMetrics.searchCornerRadius
        addSubview(searchContainer)

        searchIcon.image = NSImage(systemSymbolName: "magnifyingglass", accessibilityDescription: "Search")?
            .withSymbolConfiguration(VisualSwitcherMetrics.searchSymbolConfig)
        searchIcon.contentTintColor = VisualSwitcherMetrics.secondaryTextColor
        searchContainer.addSubview(searchIcon)

        searchField.isBordered = false
        searchField.drawsBackground = false
        searchField.focusRingType = .none
        searchField.font = VisualSwitcherMetrics.searchFont
        searchField.textColor = VisualSwitcherMetrics.primaryTextColor
        searchField.placeholderString = "Filter windows by app or title..."
        searchField.delegate = self
        searchField.lineBreakMode = .byTruncatingTail
        searchField.setAccessibilityIdentifier("flash.visualswitcher.search")
        searchContainer.addSubview(searchField)

        countLabel.font = VisualSwitcherMetrics.badgeFont
        countLabel.textColor = VisualSwitcherMetrics.tertiaryTextColor
        countLabel.alignment = .right
        searchContainer.addSubview(countLabel)
    }

    private func configureScrollGrid() {
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.documentView = gridContainer
        addSubview(scrollView)

        emptyLabel.font = VisualSwitcherMetrics.emptyStateFont
        emptyLabel.textColor = VisualSwitcherMetrics.secondaryTextColor
        emptyLabel.alignment = .center
        emptyLabel.isHidden = true
        addSubview(emptyLabel)
    }

    private func configureFooter() {
        footerLabel.font = VisualSwitcherMetrics.footerFont
        footerLabel.textColor = VisualSwitcherMetrics.tertiaryTextColor
        footerLabel.alignment = .center
        footerLabel.lineBreakMode = .byTruncatingTail
        addSubview(footerLabel)
    }

    private func applyColors() {
        layer?.backgroundColor = VisualSwitcherMetrics.panelBackground(for: self)
        layer?.borderColor = VisualSwitcherMetrics.panelBorder(for: self)
        searchContainer.layer?.backgroundColor = VisualSwitcherMetrics.searchBackground(for: self)
    }

    private func layoutSearchContainer() {
        let padX = VisualSwitcherMetrics.searchPadX
        let iconSide = VisualSwitcherMetrics.searchIconSize
        let iconY = ((searchContainer.bounds.height - iconSide) / VisualSwitcherMetrics.halfDivisor).rounded()
        searchIcon.frame = NSRect(x: padX, y: iconY, width: iconSide, height: iconSide)

        let countW = VisualSwitcherMetrics.searchCountWidth
        let countH = VisualSwitcherMetrics.subtitleHeight
        let countY = ((searchContainer.bounds.height - countH) / VisualSwitcherMetrics.halfDivisor).rounded()
        countLabel.frame = NSRect(
            x: searchContainer.bounds.width - padX - countW,
            y: countY,
            width: countW,
            height: countH
        )

        let fieldX = padX + iconSide + VisualSwitcherMetrics.itemGap
        let fieldW = max(0, countLabel.frame.minX - fieldX - VisualSwitcherMetrics.itemGap)
        let fieldH = VisualSwitcherMetrics.titleHeight
        let fieldY = ((searchContainer.bounds.height - fieldH) / VisualSwitcherMetrics.halfDivisor).rounded()
        searchField.frame = NSRect(x: fieldX, y: fieldY, width: fieldW, height: fieldH)
    }

    private func rebuildCards(snapshot: VisualSwitcherSnapshot) {
        for view in cardViews {
            view.removeFromSuperview()
        }
        cardViews.removeAll(keepingCapacity: true)

        let hasCards = !snapshot.cards.isEmpty
        scrollView.isHidden = !hasCards
        emptyLabel.isHidden = hasCards

        for (index, card) in snapshot.cards.enumerated() {
            let quickNumber = index < VisualSwitcherMetrics.quickSelectMax ? (index + 1) : nil
            let view = VisualSwitcherCardView(
                card: card,
                quickNumber: quickNumber,
                isSelected: index == snapshot.selectedIndex
            )
            view.onClick = { [weak self] in
                self?.onSelectIndex?(index)
                self?.onActivateSelected?()
            }
            gridContainer.addSubview(view)
            cardViews.append(view)
        }
    }

    private func layoutCards(in availableWidth: CGFloat) {
        guard let snapshot = latestSnapshot, !cardViews.isEmpty else {
            gridContainer.frame = .zero
            return
        }
        let cols = max(VisualSwitcherMetrics.minColumns, min(snapshot.columns, VisualSwitcherMetrics.maxColumns))
        let totalGapWidth = CGFloat(max(0, cols - 1)) * VisualSwitcherMetrics.cardGap
        let cardWidth = min(
            VisualSwitcherMetrics.cardWidth,
            max(0, ((availableWidth - totalGapWidth) / CGFloat(cols)).rounded(.down))
        )
        let rowWidth = CGFloat(cols) * cardWidth + totalGapWidth
        let startX = max(0, ((availableWidth - rowWidth) / VisualSwitcherMetrics.halfDivisor).rounded())
        let rows = (cardViews.count + cols - 1) / cols
        let contentHeight =
            CGFloat(rows) * VisualSwitcherMetrics.cardHeight
            + CGFloat(max(0, rows - 1)) * VisualSwitcherMetrics.cardGap

        gridContainer.frame = NSRect(x: 0, y: 0, width: availableWidth, height: contentHeight)

        for (index, view) in cardViews.enumerated() {
            let row = index / cols
            let col = index % cols
            let x = startX + CGFloat(col) * (cardWidth + VisualSwitcherMetrics.cardGap)
            let y = CGFloat(row) * (VisualSwitcherMetrics.cardHeight + VisualSwitcherMetrics.cardGap)
            view.frame = NSRect(x: x, y: y, width: cardWidth, height: VisualSwitcherMetrics.cardHeight)
        }
    }

    private func scrollSelectedIntoView(snapshot: VisualSwitcherSnapshot) {
        guard cardViews.indices.contains(snapshot.selectedIndex) else { return }
        let selectedView = cardViews[snapshot.selectedIndex]
        gridContainer.scrollToVisible(selectedView.frame)
    }
}

@MainActor
private final class FlippedGridView: NSView {
    override var isFlipped: Bool { true }
}

@MainActor
private final class VisualSwitcherCardView: NSView {
    private let card: VisualWindowCard
    private let isSelected: Bool
    private let badgeLabel = NSTextField(labelWithString: "")
    private let activePill = NSTextField(labelWithString: "Active")
    private let displayPill = NSTextField(labelWithString: "")
    private let iconView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")

    var onClick: (@MainActor () -> Void)?

    init(card: VisualWindowCard, quickNumber: Int?, isSelected: Bool) {
        self.card = card
        self.isSelected = isSelected
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = VisualSwitcherMetrics.cardCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth =
            isSelected
            ? VisualSwitcherMetrics.cardSelectedBorderWidth
            : VisualSwitcherMetrics.cardBorderWidth

        configureBadge(quickNumber: quickNumber)
        configurePills()
        configureIcon()
        configureLabels()
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    override var isFlipped: Bool { true }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    override func mouseDown(with event: NSEvent) {
        onClick?()
    }

    override func layout() {
        super.layout()
        let pad = VisualSwitcherMetrics.cardPadding
        let badgeSide = VisualSwitcherMetrics.badgeSize
        badgeLabel.frame = NSRect(x: pad, y: pad, width: badgeSide, height: badgeSide)

        let displayW = VisualSwitcherMetrics.displayPillWidth
        let pillH = VisualSwitcherMetrics.pillHeight
        let displayX = bounds.width - pad - displayW
        displayPill.frame = NSRect(x: displayX, y: pad, width: displayW, height: pillH)

        let activeW = VisualSwitcherMetrics.activePillWidth
        activePill.frame = NSRect(
            x: displayX - VisualSwitcherMetrics.itemGap - activeW,
            y: pad,
            width: activeW,
            height: pillH
        )

        let middleY = pad + badgeSide + VisualSwitcherMetrics.sectionGap
        let iconSide = VisualSwitcherMetrics.iconSize
        iconView.frame = NSRect(x: pad, y: middleY, width: iconSide, height: iconSide)

        let textX = pad + iconSide + VisualSwitcherMetrics.itemGap
        let textW = max(0, bounds.width - textX - pad)
        titleLabel.frame = NSRect(x: textX, y: middleY, width: textW, height: VisualSwitcherMetrics.titleHeight)
        subtitleLabel.frame = NSRect(
            x: textX,
            y: middleY + VisualSwitcherMetrics.titleHeight + VisualSwitcherMetrics.textGap,
            width: textW,
            height: VisualSwitcherMetrics.subtitleHeight
        )
    }

    private func configureBadge(quickNumber: Int?) {
        badgeLabel.wantsLayer = true
        badgeLabel.layer?.cornerRadius = VisualSwitcherMetrics.badgeCornerRadius
        badgeLabel.layer?.masksToBounds = true
        badgeLabel.font = VisualSwitcherMetrics.badgeFont
        badgeLabel.alignment = .center
        if let quickNumber {
            badgeLabel.stringValue = "\(quickNumber)"
            badgeLabel.isHidden = false
        } else {
            badgeLabel.isHidden = true
        }
        addSubview(badgeLabel)
    }

    private func configurePills() {
        displayPill.wantsLayer = true
        displayPill.layer?.cornerRadius = VisualSwitcherMetrics.pillCornerRadius
        displayPill.layer?.masksToBounds = true
        displayPill.font = VisualSwitcherMetrics.pillFont
        displayPill.alignment = .center
        displayPill.stringValue = card.displayLabel
        addSubview(displayPill)

        activePill.wantsLayer = true
        activePill.layer?.cornerRadius = VisualSwitcherMetrics.pillCornerRadius
        activePill.layer?.masksToBounds = true
        activePill.font = VisualSwitcherMetrics.pillFont
        activePill.alignment = .center
        activePill.isHidden = !card.isFrontmost
        addSubview(activePill)
    }

    private func configureIcon() {
        iconView.imageScaling = .scaleProportionallyUpOrDown
        iconView.wantsLayer = true
        iconView.layer?.cornerRadius = VisualSwitcherMetrics.iconCornerRadius
        iconView.layer?.masksToBounds = true
        if let path = card.bundlePath, !path.isEmpty {
            iconView.image = NSWorkspace.shared.icon(forFile: path)
        } else {
            iconView.image = NSImage(systemSymbolName: "macwindow", accessibilityDescription: "Window")?
                .withSymbolConfiguration(VisualSwitcherMetrics.fallbackIconSymbolConfig)
            iconView.contentTintColor = VisualSwitcherMetrics.secondaryTextColor
        }
        addSubview(iconView)
    }

    private func configureLabels() {
        titleLabel.font = VisualSwitcherMetrics.cardTitleFont
        titleLabel.textColor = VisualSwitcherMetrics.primaryTextColor
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.stringValue = card.effectiveTitle
        addSubview(titleLabel)

        subtitleLabel.font = VisualSwitcherMetrics.cardSubtitleFont
        subtitleLabel.textColor = VisualSwitcherMetrics.secondaryTextColor
        subtitleLabel.lineBreakMode = .byTruncatingTail
        let subtitle =
            card.effectiveTitle == card.appName
            ? card.dimensionsLabel
            : "\(card.appName) \u{00B7} \(card.dimensionsLabel)"
        subtitleLabel.stringValue = subtitle
        addSubview(subtitleLabel)
    }

    private func applyColors() {
        layer?.backgroundColor = VisualSwitcherMetrics.cardBackground(selected: isSelected, for: self)
        layer?.borderColor = VisualSwitcherMetrics.cardBorder(selected: isSelected, for: self)
        badgeLabel.layer?.backgroundColor = VisualSwitcherMetrics.badgeBackground(selected: isSelected)
        badgeLabel.textColor =
            isSelected ? VisualSwitcherMetrics.accentTextColor : VisualSwitcherMetrics.secondaryTextColor
        displayPill.layer?.backgroundColor = VisualSwitcherMetrics.displayPillBackground
        displayPill.textColor = VisualSwitcherMetrics.secondaryTextColor
        activePill.layer?.backgroundColor = VisualSwitcherMetrics.activePillBackground
        activePill.textColor = VisualSwitcherMetrics.activeStatusColor
    }
}
