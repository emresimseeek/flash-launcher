import AppKit
import Foundation

/// Compact horizontal opt-in Liquid Glass widget strip rendered under the Root Search input ONLY
/// when `[widgets] enabled = true` and Root Search holds the empty Home view.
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

/// One sleek Liquid Glass clickable mini-card inside `WidgetStripView`:
/// - Left: 32pt semantic tinted continuous squircle icon tile
/// - Top: full-width single-line title with generous breathing room
/// - Bottom: subtitle paired with a subtle trailing `⌥⌘1–9` monospaced keycap (swapped cleanly
///   for the circular 20pt secondary action button on hover when `secondaryActionId` exists)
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
    private let shortcutContainer = FlippedView()
    private let shortcutLabel = NSTextField(labelWithString: "")
    private let secondaryButton = NSButton()
    private var trackingAreaRef: NSTrackingArea?
    private var isHovered = false

    private var hasSecondaryAction: Bool { card.secondaryActionId != nil }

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
        setAccessibilityLabel(card.badge.isEmpty ? card.title : "\(card.title), \(card.badge)")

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

        let subtitleText = Self.resolvedSubtitle(card: card, showShortcut: showShortcut)
        subtitleLabel.stringValue = subtitleText
        subtitleLabel.font = WidgetMetrics.subtitleFont
        subtitleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.cell?.usesSingleLineMode = true
        addSubview(subtitleLabel)

        shortcutContainer.wantsLayer = true
        shortcutContainer.layer?.cornerRadius = WidgetMetrics.shortcutRadius
        shortcutContainer.layer?.cornerCurve = .continuous
        shortcutContainer.layer?.borderWidth = WidgetMetrics.borderWidth
        if showShortcut && card.slot > 0 {
            shortcutLabel.stringValue = "\u{2325}\u{2318}\(card.slot)"
            shortcutLabel.font = WidgetMetrics.shortcutFont
            shortcutContainer.isHidden = false
        } else if !card.badge.isEmpty {
            shortcutLabel.stringValue = card.badge
            shortcutLabel.font = WidgetMetrics.badgeFont
            shortcutContainer.isHidden = false
        } else {
            shortcutContainer.isHidden = true
        }
        shortcutLabel.lineBreakMode = .byTruncatingTail
        shortcutContainer.addSubview(shortcutLabel)
        addSubview(shortcutContainer)

        secondaryButton.wantsLayer = true
        secondaryButton.layer?.cornerRadius = WidgetMetrics.secondaryRadius
        secondaryButton.layer?.cornerCurve = .continuous
        secondaryButton.isBordered = false
        secondaryButton.bezelStyle = .inline
        secondaryButton.image = CommandSymbols.image(symbol: "forward.end.fill", description: "Next")
        secondaryButton.imageScaling = .scaleProportionallyDown
        secondaryButton.target = self
        secondaryButton.action = #selector(secondaryClicked)
        secondaryButton.isHidden = !hasSecondaryAction
        secondaryButton.alphaValue = WidgetMetrics.hiddenAlpha
        secondaryButton.setAccessibilityIdentifier("flash.widgets.secondary.\(card.id)")
        addSubview(secondaryButton)

        resolveColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    private static func resolvedSubtitle(card: WidgetCardDTO, showShortcut: Bool) -> String {
        if !card.subtitle.isEmpty {
            return card.subtitle
        }
        if showShortcut && !card.badge.isEmpty {
            return card.badge
        }
        return ""
    }

    func resolveColors() {
        layer?.backgroundColor = WidgetMetrics.cardFill(active: card.active, hovered: isHovered, for: self)
        layer?.borderColor = WidgetMetrics.cardBorder(active: card.active, hovered: isHovered, for: self)
        iconContainer.layer?.backgroundColor = WidgetMetrics.iconBoxFill(
            widgetID: card.id, iconToken: card.icon, active: card.active, for: self)
        iconView.contentTintColor = WidgetMetrics.iconTint(
            widgetID: card.id, iconToken: card.icon, active: card.active)
        titleLabel.textColor = FlashColor.textPrimary
        subtitleLabel.textColor = FlashColor.textSecondary
        shortcutContainer.layer?.backgroundColor = WidgetMetrics.shortcutFill(for: self)
        shortcutContainer.layer?.borderColor = WidgetMetrics.shortcutBorder(for: self)
        shortcutLabel.textColor = card.active && !showShortcut ? FlashColor.accentText : FlashColor.textTertiary
        secondaryButton.layer?.backgroundColor = WidgetMetrics.secondaryFill(hovered: isHovered, for: self)
        secondaryButton.contentTintColor = FlashColor.textPrimary
    }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .pointingHand)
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
        if hasSecondaryAction {
            secondaryButton.animator().alphaValue = WidgetMetrics.visibleAlpha
            shortcutContainer.animator().alphaValue = WidgetMetrics.hiddenAlpha
        }
    }

    override func mouseExited(with event: NSEvent) {
        isHovered = false
        resolveColors()
        if hasSecondaryAction {
            secondaryButton.animator().alphaValue = WidgetMetrics.hiddenAlpha
            shortcutContainer.animator().alphaValue = WidgetMetrics.visibleAlpha
        }
    }

    override func mouseUp(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        guard bounds.contains(point) else { return }
        if hasSecondaryAction, !secondaryButton.isHidden, secondaryButton.frame.contains(point) {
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

        let textLeft = iconContainer.frame.maxX + WidgetMetrics.innerGap
        let rightEdge = bounds.width - padH

        let titleLine = FlashFont.lineHeight(WidgetMetrics.titleFont)
        let subLine = FlashFont.lineHeight(WidgetMetrics.subtitleFont)
        let stackHeight = titleLine + WidgetMetrics.titleSubtitleGap + subLine
        let stackTop = RowLayout.centred(stackHeight, in: bounds.height)

        titleLabel.frame = NSRect(
            x: textLeft, y: stackTop, width: max(rightEdge - textLeft, 0), height: titleLine)

        let subY = titleLabel.frame.maxY + WidgetMetrics.titleSubtitleGap
        var subRight = rightEdge
        if !shortcutContainer.isHidden {
            let keyLine = FlashFont.lineHeight(shortcutLabel.font ?? WidgetMetrics.shortcutFont)
            let keyH = keyLine + WidgetMetrics.shortcutDoublePadV
            let maxPillW = max((rightEdge - textLeft) / 2, 0)
            let keyW = min(RowLayout.textWidth(shortcutLabel) + WidgetMetrics.shortcutDoublePadH, maxPillW)
            let keyY = min(max(padV, subY + (subLine - keyH) / 2), max(bounds.height - padV - keyH, padV))
            shortcutContainer.frame = NSRect(x: rightEdge - keyW, y: keyY, width: keyW, height: keyH)
            shortcutLabel.frame = NSRect(
                x: WidgetMetrics.shortcutPadH, y: WidgetMetrics.shortcutPadV,
                width: max(keyW - WidgetMetrics.shortcutDoublePadH, 0), height: keyLine)
            subRight = shortcutContainer.frame.minX - WidgetMetrics.trailingGap
        }
        if hasSecondaryAction {
            let btn = WidgetMetrics.secondaryButtonSize
            let btnY = min(max(padV, subY + (subLine - btn) / 2), max(bounds.height - padV - btn, padV))
            secondaryButton.frame = NSRect(x: rightEdge - btn, y: btnY, width: btn, height: btn)
            subRight = min(subRight, secondaryButton.frame.minX - WidgetMetrics.trailingGap)
        }
        subtitleLabel.frame = NSRect(
            x: textLeft, y: subY, width: max(subRight - textLeft, 0), height: subLine)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }
}
