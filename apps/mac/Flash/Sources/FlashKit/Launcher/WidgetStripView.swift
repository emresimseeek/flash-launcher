import AppKit
import Foundation

/// Compact horizontal opt-in widget strip rendered under the Root Search input ONLY when
/// `[widgets] enabled = true` and Root Search holds the empty Home view.
@MainActor
public final class WidgetStripView: NSView {
    public override var isFlipped: Bool { true }
    public var onActivate: (@MainActor (WidgetCardDTO) -> Void)?
    public var onSecondaryAction: (@MainActor (WidgetCardDTO) -> Void)?

    public private(set) var cards: [WidgetCardDTO] = []
    public private(set) var showShortcuts = true
    public private(set) var isCompact = true

    private let scrollView = NSScrollView()
    private let stackContainer = FlippedView()
    private var cardViews: [WidgetCardView] = []

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("flash.widgets.strip")

        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasHorizontalScroller = false
        scrollView.hasVerticalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.documentView = stackContainer
        addSubview(scrollView)
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    /// Replaces the displayed cards from the latest `WidgetsSnapshotDTO`.
    public func update(snapshot: WidgetsSnapshotDTO?) {
        guard let snapshot, snapshot.enabled else {
            cards = []
            rebuildCards()
            return
        }
        let unchanged =
            cards == snapshot.cards && showShortcuts == snapshot.showShortcuts && isCompact == snapshot.compact
        guard !unchanged else { return }
        cards = snapshot.cards
        showShortcuts = snapshot.showShortcuts
        isCompact = snapshot.compact
        rebuildCards()
    }

    public func resolveColors() {
        for view in cardViews {
            view.resolveColors()
        }
        needsDisplay = true
    }

    private func rebuildCards() {
        for view in cardViews {
            view.removeFromSuperview()
        }
        cardViews.removeAll(keepingCapacity: true)
        for card in cards {
            let view = WidgetCardView(card: card, showShortcut: showShortcuts)
            view.onActivate = { [weak self] in self?.onActivate?(card) }
            view.onSecondary = { [weak self] in self?.onSecondaryAction?(card) }
            stackContainer.addSubview(view)
            cardViews.append(view)
        }
        needsLayout = true
    }

    public override func layout() {
        super.layout()
        scrollView.frame = bounds
        guard !cardViews.isEmpty else {
            stackContainer.frame = .zero
            return
        }
        let gap = WidgetMetrics.cardGap
        let count = CGFloat(cardViews.count)
        let available = max(bounds.width - gap * max(count - 1, 0), 0)
        let idealWidth = (available / count).rounded(.down)
        let cardWidth = min(max(idealWidth, WidgetMetrics.cardMinWidth), WidgetMetrics.cardMaxWidth)
        let cardHeight = min(WidgetMetrics.cardHeight, bounds.height)
        let cardY = RowLayout.centred(cardHeight, in: bounds.height)
        var cursorX: CGFloat = 0
        for view in cardViews {
            view.frame = NSRect(x: cursorX, y: cardY, width: cardWidth, height: cardHeight)
            cursorX += cardWidth + gap
        }
        let totalWidth = max(cursorX - gap, bounds.width)
        stackContainer.frame = NSRect(x: 0, y: 0, width: totalWidth, height: bounds.height)
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }
}

/// One compact clickable widget card inside `WidgetStripView`.
@MainActor
final class WidgetCardView: NSView {
    override var isFlipped: Bool { true }
    let card: WidgetCardDTO
    let showShortcut: Bool
    var onActivate: (@MainActor () -> Void)?
    var onSecondary: (@MainActor () -> Void)?

    private let iconContainer = FlippedView()
    private let iconView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let subtitleLabel = NSTextField(labelWithString: "")
    private let badgeContainer = FlippedView()
    private let badgeLabel = NSTextField(labelWithString: "")
    private let shortcutContainer = FlippedView()
    private let shortcutLabel = NSTextField(labelWithString: "")
    private let secondaryButton = NSButton()
    private var trackingAreaRef: NSTrackingArea?
    private var isHovered = false

    init(card: WidgetCardDTO, showShortcut: Bool) {
        self.card = card
        self.showShortcut = showShortcut
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = WidgetMetrics.cardRadius
        layer?.cornerCurve = .continuous
        layer?.borderWidth = WidgetMetrics.borderWidth

        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityIdentifier("flash.widgets.card.\(card.id)")
        setAccessibilityLabel("\(card.title), \(card.badge)")

        iconContainer.wantsLayer = true
        iconContainer.layer?.cornerRadius = WidgetMetrics.iconBoxRadius
        iconContainer.layer?.cornerCurve = .continuous
        let symbolName = WidgetMetrics.symbolName(for: card.icon)
        iconView.image = CommandSymbols.image(symbol: symbolName, description: card.title)
        iconView.imageScaling = .scaleProportionallyDown
        iconContainer.addSubview(iconView)
        addSubview(iconContainer)

        titleLabel.stringValue = card.title
        titleLabel.font = WidgetMetrics.titleFont
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.cell?.usesSingleLineMode = true
        addSubview(titleLabel)

        subtitleLabel.stringValue = card.subtitle
        subtitleLabel.font = WidgetMetrics.subtitleFont
        subtitleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.cell?.usesSingleLineMode = true
        addSubview(subtitleLabel)

        badgeContainer.wantsLayer = true
        badgeContainer.layer?.cornerRadius = WidgetMetrics.badgeRadius
        badgeContainer.layer?.cornerCurve = .continuous
        badgeLabel.stringValue = card.badge
        badgeLabel.font = WidgetMetrics.badgeFont
        badgeLabel.lineBreakMode = .byTruncatingTail
        badgeContainer.addSubview(badgeLabel)
        addSubview(badgeContainer)

        shortcutContainer.wantsLayer = true
        shortcutContainer.layer?.cornerRadius = WidgetMetrics.badgeRadius
        shortcutContainer.layer?.cornerCurve = .continuous
        shortcutLabel.stringValue = "\u{2325}\u{2318}\(card.slot)"
        shortcutLabel.font = WidgetMetrics.shortcutFont
        shortcutContainer.addSubview(shortcutLabel)
        shortcutContainer.isHidden = !showShortcut || card.slot == 0
        addSubview(shortcutContainer)

        secondaryButton.isBordered = false
        secondaryButton.bezelStyle = .inline
        secondaryButton.image = CommandSymbols.image(symbol: "forward.end", description: "Next")
        secondaryButton.target = self
        secondaryButton.action = #selector(secondaryClicked)
        secondaryButton.isHidden = card.secondaryActionId == nil
        secondaryButton.setAccessibilityIdentifier("flash.widgets.secondary.\(card.id)")
        addSubview(secondaryButton)

        resolveColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    func resolveColors() {
        layer?.backgroundColor = WidgetMetrics.cardFill(active: card.active, hovered: isHovered, for: self)
        layer?.borderColor = WidgetMetrics.cardBorder(active: card.active, hovered: isHovered, for: self)
        iconContainer.layer?.backgroundColor = WidgetMetrics.iconBoxFill(active: card.active, for: self)
        iconView.contentTintColor = card.active ? FlashColor.accentText : FlashColor.textPrimary
        titleLabel.textColor = FlashColor.textPrimary
        subtitleLabel.textColor = FlashColor.textSecondary
        badgeContainer.layer?.backgroundColor = WidgetMetrics.badgeFill(active: card.active, for: self)
        badgeLabel.textColor = card.active ? FlashColor.accentText : FlashColor.textSecondary
        shortcutContainer.layer?.backgroundColor = WidgetMetrics.shortcutFill(for: self)
        shortcutLabel.textColor = FlashColor.textTertiary
        secondaryButton.contentTintColor = FlashColor.textSecondary
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let existing = trackingAreaRef {
            removeTrackingArea(existing)
        }
        let area = NSTrackingArea(
            rect: bounds, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect], owner: self)
        addTrackingArea(area)
        trackingAreaRef = area
    }

    override func mouseEntered(with event: NSEvent) {
        isHovered = true
        resolveColors()
    }

    override func mouseExited(with event: NSEvent) {
        isHovered = false
        resolveColors()
    }

    override func mouseUp(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        guard bounds.contains(point) else { return }
        if !secondaryButton.isHidden, secondaryButton.frame.contains(point) {
            return
        }
        onActivate?()
    }

    override func accessibilityPerformPress() -> Bool {
        onActivate?()
        return true
    }

    @objc private func secondaryClicked() {
        onSecondary?()
    }

    override func layout() {
        super.layout()
        let padH = WidgetMetrics.cardPaddingH
        let padV = WidgetMetrics.cardPaddingV
        let iconSize = WidgetMetrics.iconBoxSize
        iconContainer.frame = NSRect(
            x: padH, y: RowLayout.centred(iconSize, in: bounds.height), width: iconSize, height: iconSize)
        let glyph = WidgetMetrics.iconGlyphSize
        iconView.frame = NSRect(
            x: RowLayout.centred(glyph, in: iconSize), y: RowLayout.centred(glyph, in: iconSize),
            width: glyph, height: glyph)

        var rightEdge = bounds.width - padH
        if !secondaryButton.isHidden {
            let btn = WidgetMetrics.secondaryButtonSize
            secondaryButton.frame = NSRect(
                x: rightEdge - btn, y: RowLayout.centred(btn, in: bounds.height), width: btn, height: btn)
            rightEdge = secondaryButton.frame.minX - WidgetMetrics.textGap
        }

        let badgeLine = FlashFont.lineHeight(WidgetMetrics.badgeFont)
        let badgeH = badgeLine + WidgetMetrics.badgeDoublePadV
        let textLeft = iconContainer.frame.maxX + WidgetMetrics.innerGap
        let badgeW = min(
            RowLayout.textWidth(badgeLabel) + WidgetMetrics.badgeDoublePadH,
            max((rightEdge - textLeft) * WidgetMetrics.badgeMaxWidthShare, 0))
        badgeContainer.frame = NSRect(x: rightEdge - badgeW, y: padV, width: badgeW, height: badgeH)
        badgeLabel.frame = NSRect(
            x: WidgetMetrics.badgePadH, y: WidgetMetrics.badgePadV,
            width: max(badgeW - WidgetMetrics.badgeDoublePadH, 0), height: badgeLine)

        let titleLine = FlashFont.lineHeight(WidgetMetrics.titleFont)
        let titleW = max(badgeContainer.frame.minX - WidgetMetrics.textGap - textLeft, 0)
        titleLabel.frame = NSRect(x: textLeft, y: padV, width: titleW, height: titleLine)

        let subLine = FlashFont.lineHeight(WidgetMetrics.subtitleFont)
        let subY = max(bounds.height - padV - subLine, titleLabel.frame.maxY + WidgetMetrics.textGap)
        var subRight = rightEdge
        if !shortcutContainer.isHidden {
            let keyLine = FlashFont.lineHeight(WidgetMetrics.shortcutFont)
            let keyH = keyLine + WidgetMetrics.badgePadV
            let keyW = RowLayout.textWidth(shortcutLabel) + WidgetMetrics.badgePadH
            shortcutContainer.frame = NSRect(x: subRight - keyW, y: subY, width: keyW, height: keyH)
            shortcutLabel.frame = NSRect(
                x: WidgetMetrics.badgeHalfPadH, y: WidgetMetrics.badgeHalfPadV,
                width: max(keyW - WidgetMetrics.badgePadH, 0), height: keyLine)
            subRight = shortcutContainer.frame.minX - WidgetMetrics.textGap
        }
        subtitleLabel.frame = NSRect(
            x: textLeft, y: subY, width: max(subRight - textLeft, 0), height: subLine)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }
}
