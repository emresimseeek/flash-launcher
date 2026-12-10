import AppKit
import Foundation

/// Non-activating Space Black Matte floating panel displaying sampled colours, live WCAG 2.1 contrast,
/// `NSColorSampler` pick controls, and the last 8 picked colours. Zero timers and zero CPU while hidden.
@MainActor
public final class ColorLoupeOverlayPanel: NSPanel {
    private let contentViewBox: ColorLoupeContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var onPickTarget: (@MainActor (ColorLoupePickTarget) -> Void)? {
        get { contentViewBox.onPickTarget }
        set { contentViewBox.onPickTarget = newValue }
    }

    public var onCopyActive: (@MainActor () -> Void)? {
        get { contentViewBox.onCopyActive }
        set { contentViewBox.onCopyActive = newValue }
    }

    public var onCycleFormat: (@MainActor () -> Void)? {
        get { contentViewBox.onCycleFormat }
        set { contentViewBox.onCycleFormat = newValue }
    }

    public var onSwapPair: (@MainActor () -> Void)? {
        get { contentViewBox.onSwapPair }
        set { contentViewBox.onSwapPair = newValue }
    }

    public var onSelectHistory: (@MainActor (RgbColor) -> Void)? {
        get { contentViewBox.onSelectHistory }
        set { contentViewBox.onSelectHistory = newValue }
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
        let initialRect = NSRect(
            x: 0,
            y: 0,
            width: ColorLoupeMetrics.panelWidth,
            height: ColorLoupeMetrics.panelHeight
        )
        self.contentViewBox = ColorLoupeContentView(frame: NSRect(origin: .zero, size: initialRect.size))
        super.init(
            contentRect: initialRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        isFloatingPanel = true
        appearance = NSAppearance(named: .darkAqua)
        level = .floating
        hidesOnDeactivate = false
        ignoresMouseEvents = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        isMovable = true
        isMovableByWindowBackground = true
        animationBehavior = .none
        setAccessibilityIdentifier("flash.colorloupe.panel")
        setAccessibilityLabel("Screen Color Loupe and Contrast Checker")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    /// Computes a top-right docked frame inside `visibleFrame`.
    public static func topRightFrame(in visibleFrame: NSRect) -> NSRect {
        let width = min(
            ColorLoupeMetrics.panelWidth,
            max(visibleFrame.width - ColorLoupeMetrics.screenMargin, ColorLoupeMetrics.minDockWidth)
        )
        let height = ColorLoupeMetrics.panelHeight
        let x = (visibleFrame.maxX - width - ColorLoupeMetrics.screenMargin).rounded()
        let y = (visibleFrame.maxY - height - ColorLoupeMetrics.screenMargin).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    public func show(snapshot: ColorLoupeSnapshot) {
        contentViewBox.render(snapshot: snapshot)
        if !hasPositioned {
            setFrame(Self.topRightFrame(in: screenFrameProvider()), display: false)
            hasPositioned = true
        }
        if ordersOnScreen {
            orderFrontRegardless()
        }
        isShown = true
    }

    public func update(snapshot: ColorLoupeSnapshot) {
        contentViewBox.render(snapshot: snapshot)
    }

    public func hide() {
        guard isShown else { return }
        if ordersOnScreen {
            orderOut(nil)
        }
        isShown = false
    }

    private static func defaultVisibleFrame() -> NSRect {
        let screen = NSScreen.main ?? NSScreen.screens.first
        return screen?.visibleFrame
            ?? NSRect(
                x: 0,
                y: 0,
                width: ColorLoupeMetrics.fallbackScreenWidth,
                height: ColorLoupeMetrics.fallbackScreenHeight
            )
    }
}

/// Space Black Matte floating panel content view with live swatch, WCAG 2.1 preview, and 8-colour history.
@MainActor
private final class ColorLoupeContentView: NSView {
    private let titleLabel = NSTextField(labelWithString: "Color Loupe & Contrast")
    private let closeButton = NSButton()
    private let activeSwatch = NSView()
    private let valueLabel = NSTextField(labelWithString: "")
    private let formatButton = NSButton()
    private let copyButton = NSButton()
    private let pickActiveButton = NSButton()
    private let pickFgButton = NSButton()
    private let pickBgButton = NSButton()
    private let swapButton = NSButton()
    private let previewCard = NSView()
    private let previewSampleLabel = NSTextField(labelWithString: "Aa Bb 123")
    private let pairCodesLabel = NSTextField(labelWithString: "")
    private let wcagBadge = NSView()
    private let wcagBadgeLabel = NSTextField(labelWithString: "")
    private var historyButtons: [NSButton] = []
    private var historyColors: [RgbColor] = []

    var onPickTarget: (@MainActor (ColorLoupePickTarget) -> Void)?
    var onCopyActive: (@MainActor () -> Void)?
    var onCycleFormat: (@MainActor () -> Void)?
    var onSwapPair: (@MainActor () -> Void)?
    var onSelectHistory: (@MainActor (RgbColor) -> Void)?
    var onClose: (@MainActor () -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = ColorLoupeMetrics.panelCornerRadius
        layer?.borderWidth = ColorLoupeMetrics.borderWidth
        layer?.backgroundColor = ColorLoupeMetrics.panelBackground(for: self)
        layer?.borderColor = ColorLoupeMetrics.panelBorder(for: self)

        titleLabel.font = ColorLoupeMetrics.titleFont
        titleLabel.textColor = ColorLoupeMetrics.primaryTextColor

        configureButton(closeButton, action: #selector(handleClose))
        closeButton.imagePosition = .imageOnly
        closeButton.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close Color Loupe")?
            .withSymbolConfiguration(ColorLoupeMetrics.buttonSymbolConfig)
        closeButton.contentTintColor = ColorLoupeMetrics.secondaryTextColor

        activeSwatch.wantsLayer = true
        activeSwatch.layer?.cornerRadius = ColorLoupeMetrics.swatchCornerRadius
        activeSwatch.layer?.borderWidth = ColorLoupeMetrics.borderWidth
        activeSwatch.layer?.borderColor = ColorLoupeMetrics.panelBorder(for: self)

        valueLabel.font = ColorLoupeMetrics.codeFont
        valueLabel.textColor = ColorLoupeMetrics.primaryTextColor
        valueLabel.lineBreakMode = .byTruncatingTail

        configureTextButton(formatButton, title: "HEX", action: #selector(handleCycleFormat))
        configureTextButton(copyButton, title: "Copy", action: #selector(handleCopyActive))
        configureTextButton(pickActiveButton, title: "Pick", action: #selector(handlePickActive))
        configureTextButton(pickFgButton, title: "Pick FG", action: #selector(handlePickFg))
        configureTextButton(pickBgButton, title: "Pick BG", action: #selector(handlePickBg))
        configureTextButton(swapButton, title: "Swap", action: #selector(handleSwapPair))

        previewCard.wantsLayer = true
        previewCard.layer?.cornerRadius = ColorLoupeMetrics.previewCornerRadius
        previewCard.layer?.borderWidth = ColorLoupeMetrics.borderWidth
        previewCard.layer?.borderColor = ColorLoupeMetrics.panelBorder(for: self)

        previewSampleLabel.font = ColorLoupeMetrics.previewSampleFont
        pairCodesLabel.font = ColorLoupeMetrics.controlFont

        wcagBadge.wantsLayer = true
        wcagBadge.layer?.cornerRadius = ColorLoupeMetrics.badgeCornerRadius
        wcagBadgeLabel.font = ColorLoupeMetrics.badgeFont
        wcagBadgeLabel.textColor = ColorLoupeMetrics.badgeTextColor
        wcagBadgeLabel.alignment = .center

        addSubview(titleLabel)
        addSubview(closeButton)
        addSubview(activeSwatch)
        addSubview(valueLabel)
        addSubview(formatButton)
        addSubview(copyButton)
        addSubview(pickActiveButton)
        addSubview(pickFgButton)
        addSubview(pickBgButton)
        addSubview(swapButton)
        addSubview(previewCard)
        previewCard.addSubview(previewSampleLabel)
        previewCard.addSubview(pairCodesLabel)
        previewCard.addSubview(wcagBadge)
        wcagBadge.addSubview(wcagBadgeLabel)

        for index in 0..<ColorLoupeMetrics.maxHistory {
            let swatchBtn = NSButton()
            swatchBtn.isBordered = false
            swatchBtn.title = ""
            swatchBtn.tag = index
            swatchBtn.wantsLayer = true
            swatchBtn.layer?.cornerRadius = ColorLoupeMetrics.historyDotRadius
            swatchBtn.layer?.borderWidth = ColorLoupeMetrics.borderWidth
            swatchBtn.layer?.borderColor = ColorLoupeMetrics.panelBorder(for: self)
            swatchBtn.target = self
            swatchBtn.action = #selector(handleSelectHistory(_:))
            swatchBtn.isHidden = true
            historyButtons.append(swatchBtn)
            addSubview(swatchBtn)
        }
        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: ColorLoupeSnapshot) {
        activeSwatch.layer?.backgroundColor = ColorLoupeMetrics.nsColor(for: snapshot.activeColor).cgColor
        valueLabel.stringValue = snapshot.formattedActiveColor
        formatButton.attributedTitle = styledControlTitle(snapshot.format.label)

        let fgNS = ColorLoupeMetrics.nsColor(for: snapshot.foreground)
        let bgNS = ColorLoupeMetrics.nsColor(for: snapshot.background)
        previewCard.layer?.backgroundColor = bgNS.cgColor
        previewSampleLabel.textColor = fgNS
        pairCodesLabel.textColor = fgNS
        pairCodesLabel.stringValue = "\(snapshot.foreground.formatHex()) / \(snapshot.background.formatHex())"

        wcagBadge.layer?.backgroundColor = ColorLoupeMetrics.wcagBadgeColor(for: snapshot.contrast.level).cgColor
        wcagBadgeLabel.stringValue = snapshot.contrast.formatLine()

        historyColors = snapshot.history
        for (index, button) in historyButtons.enumerated() {
            if index < historyColors.count {
                let color = historyColors[index]
                button.isHidden = false
                button.layer?.backgroundColor = ColorLoupeMetrics.nsColor(for: color).cgColor
                button.setAccessibilityLabel("Recent colour \(color.formatHex())")
            } else {
                button.isHidden = true
            }
        }
        layoutSubviews()
    }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private func configureButton(_ button: NSButton, action: Selector) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = ColorLoupeMetrics.buttonCornerRadius
        button.layer?.backgroundColor = ColorLoupeMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
    }

    private func configureTextButton(_ button: NSButton, title: String, action: Selector) {
        configureButton(button, action: action)
        button.attributedTitle = styledControlTitle(title)
    }

    private func styledControlTitle(_ title: String) -> NSAttributedString {
        NSAttributedString(
            string: title,
            attributes: [
                .font: ColorLoupeMetrics.controlFont,
                .foregroundColor: ColorLoupeMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutSubviews() {
        let pad = ColorLoupeMetrics.padding
        let innerWidth = bounds.width - pad * ColorLoupeMetrics.halfDivisor

        // Top header row.
        let headerY = bounds.height - pad - ColorLoupeMetrics.headerHeight
        closeButton.frame = NSRect(
            x: bounds.width - pad - ColorLoupeMetrics.iconButtonWidth,
            y: headerY,
            width: ColorLoupeMetrics.iconButtonWidth,
            height: ColorLoupeMetrics.headerHeight
        )
        titleLabel.sizeToFit()
        let titleOffset = (ColorLoupeMetrics.headerHeight - titleLabel.frame.height) / ColorLoupeMetrics.halfDivisor
        titleLabel.frame = NSRect(
            x: pad,
            y: (headerY + titleOffset).rounded(),
            width: titleLabel.frame.width,
            height: titleLabel.frame.height
        )

        // Active swatch + formatted code + Format + Copy row.
        let swatchY = headerY - ColorLoupeMetrics.rowGap - ColorLoupeMetrics.swatchSize
        activeSwatch.frame = NSRect(
            x: pad,
            y: swatchY,
            width: ColorLoupeMetrics.swatchSize,
            height: ColorLoupeMetrics.swatchSize
        )
        let btnOffset = (ColorLoupeMetrics.swatchSize - ColorLoupeMetrics.buttonHeight) / ColorLoupeMetrics.halfDivisor
        let btnY = swatchY + btnOffset.rounded()
        let copyX = bounds.width - pad - ColorLoupeMetrics.copyButtonWidth
        copyButton.frame = NSRect(
            x: copyX,
            y: btnY,
            width: ColorLoupeMetrics.copyButtonWidth,
            height: ColorLoupeMetrics.buttonHeight
        )
        let formatX = copyX - ColorLoupeMetrics.itemGap - ColorLoupeMetrics.formatButtonWidth
        formatButton.frame = NSRect(
            x: formatX,
            y: btnY,
            width: ColorLoupeMetrics.formatButtonWidth,
            height: ColorLoupeMetrics.buttonHeight
        )

        let valX = activeSwatch.frame.maxX + ColorLoupeMetrics.itemGap
        valueLabel.sizeToFit()
        let valOffset = (ColorLoupeMetrics.swatchSize - valueLabel.frame.height) / ColorLoupeMetrics.halfDivisor
        let valY = swatchY + valOffset.rounded()
        valueLabel.frame = NSRect(
            x: valX,
            y: valY,
            width: max(ColorLoupeMetrics.swatchSize, formatX - ColorLoupeMetrics.itemGap - valX),
            height: valueLabel.frame.height
        )

        // Pick & Swap 4-button row.
        let actionsY = swatchY - ColorLoupeMetrics.rowGap - ColorLoupeMetrics.buttonHeight
        let colWidth =
            ((innerWidth - ColorLoupeMetrics.itemGap * ColorLoupeMetrics.threeGapCount)
            / ColorLoupeMetrics.fourColumnCount).rounded(.down)
        let actionButtons = [pickActiveButton, pickFgButton, pickBgButton, swapButton]
        for (index, button) in actionButtons.enumerated() {
            let x = pad + CGFloat(index) * (colWidth + ColorLoupeMetrics.itemGap)
            button.frame = NSRect(x: x, y: actionsY, width: colWidth, height: ColorLoupeMetrics.buttonHeight)
        }

        // Live WCAG 2.1 contrast preview card.
        let previewY = actionsY - ColorLoupeMetrics.rowGap - ColorLoupeMetrics.previewHeight
        previewCard.frame = NSRect(x: pad, y: previewY, width: innerWidth, height: ColorLoupeMetrics.previewHeight)

        wcagBadgeLabel.sizeToFit()
        let badgeWidth = max(ColorLoupeMetrics.badgeMinWidth, wcagBadgeLabel.frame.width + ColorLoupeMetrics.padding)
        let badgeX = previewCard.bounds.width - ColorLoupeMetrics.itemGap - badgeWidth
        let badgeOffset =
            (previewCard.bounds.height - ColorLoupeMetrics.badgeHeight) / ColorLoupeMetrics.halfDivisor
        wcagBadge.frame = NSRect(
            x: badgeX,
            y: badgeOffset.rounded(),
            width: badgeWidth,
            height: ColorLoupeMetrics.badgeHeight
        )
        let badgeLabelOffset =
            (wcagBadge.bounds.height - wcagBadgeLabel.frame.height) / ColorLoupeMetrics.halfDivisor
        wcagBadgeLabel.frame = NSRect(
            x: 0,
            y: badgeLabelOffset.rounded(),
            width: badgeWidth,
            height: wcagBadgeLabel.frame.height
        )

        previewSampleLabel.sizeToFit()
        pairCodesLabel.sizeToFit()
        let textX = ColorLoupeMetrics.itemGap
        let textWidth = max(ColorLoupeMetrics.swatchSize, badgeX - ColorLoupeMetrics.itemGap - textX)
        let sampleY = previewCard.bounds.height - ColorLoupeMetrics.itemGap - previewSampleLabel.frame.height
        previewSampleLabel.frame = NSRect(
            x: textX,
            y: sampleY,
            width: textWidth,
            height: previewSampleLabel.frame.height
        )
        pairCodesLabel.frame = NSRect(
            x: textX,
            y: ColorLoupeMetrics.itemGap,
            width: textWidth,
            height: pairCodesLabel.frame.height
        )

        // Recent 8 history swatches row.
        let historyY = pad
        for (index, button) in historyButtons.enumerated() {
            let x = pad + CGFloat(index) * (ColorLoupeMetrics.historyDotSize + ColorLoupeMetrics.historyGap)
            button.frame = NSRect(
                x: x,
                y: historyY,
                width: ColorLoupeMetrics.historyDotSize,
                height: ColorLoupeMetrics.historyDotSize
            )
        }
    }

    @objc private func handlePickActive() { onPickTarget?(.active) }
    @objc private func handlePickFg() { onPickTarget?(.foreground) }
    @objc private func handlePickBg() { onPickTarget?(.background) }
    @objc private func handleCopyActive() { onCopyActive?() }
    @objc private func handleCycleFormat() { onCycleFormat?() }
    @objc private func handleSwapPair() { onSwapPair?() }
    @objc private func handleClose() { onClose?() }

    @objc private func handleSelectHistory(_ sender: NSButton) {
        let index = sender.tag
        guard index >= 0, index < historyColors.count else { return }
        onSelectHistory?(historyColors[index])
    }
}

/// Live driver owning the lazy `ColorLoupeOverlayPanel` and zero-permission `NSColorSampler`.
@MainActor
public final class LiveColorLoupeDriver: ColorLoupeDriver {
    public private(set) var panel: ColorLoupeOverlayPanel?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool

    public var onPickTarget: (@MainActor (ColorLoupePickTarget) -> Void)?
    public var onCopyActive: (@MainActor () -> Void)?
    public var onCycleFormat: (@MainActor () -> Void)?
    public var onSwapPair: (@MainActor () -> Void)?
    public var onSelectHistory: (@MainActor (RgbColor) -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
    }

    public func show(snapshot: ColorLoupeSnapshot) {
        let target = ensurePanel()
        target.show(snapshot: snapshot)
    }

    public func update(snapshot: ColorLoupeSnapshot) {
        panel?.update(snapshot: snapshot)
    }

    public func hide() {
        panel?.hide()
    }

    public func sampleScreenColor(completion: @escaping @MainActor (RgbColor?) -> Void) {
        let sampler = NSColorSampler()
        sampler.show { selectedColor in
            MainActor.assumeIsolated {
                guard let selectedColor, let rgb = ColorLoupeMetrics.rgbColor(from: selectedColor) else {
                    completion(nil)
                    return
                }
                completion(rgb)
            }
        }
    }

    private func ensurePanel() -> ColorLoupeOverlayPanel {
        if let panel {
            return panel
        }
        let created = ColorLoupeOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onPickTarget = { [weak self] target in self?.onPickTarget?(target) }
        created.onCopyActive = { [weak self] in self?.onCopyActive?() }
        created.onCycleFormat = { [weak self] in self?.onCycleFormat?() }
        created.onSwapPair = { [weak self] in self?.onSwapPair?() }
        created.onSelectHistory = { [weak self] color in self?.onSelectHistory?(color) }
        created.onClose = { [weak self] in self?.onClose?() }
        panel = created
        return created
    }
}

/// Headless recording driver used in `--system-runner record` and logic tests without WindowServer or `NSColorSampler`.
@MainActor
public final class RecordingColorLoupeDriver: ColorLoupeDriver {
    public var nextSampledColor: RgbColor?
    public private(set) var isShown = false
    public private(set) var showCount = 0
    public private(set) var updateCount = 0
    public private(set) var hideCount = 0
    public private(set) var sampleRequestCount = 0
    public private(set) var lastSnapshot: ColorLoupeSnapshot?

    public var onPickTarget: (@MainActor (ColorLoupePickTarget) -> Void)?
    public var onCopyActive: (@MainActor () -> Void)?
    public var onCycleFormat: (@MainActor () -> Void)?
    public var onSwapPair: (@MainActor () -> Void)?
    public var onSelectHistory: (@MainActor (RgbColor) -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init() {}

    public func show(snapshot: ColorLoupeSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func update(snapshot: ColorLoupeSnapshot) {
        updateCount += 1
        lastSnapshot = snapshot
    }

    public func hide() {
        guard isShown else { return }
        isShown = false
        hideCount += 1
    }

    public func sampleScreenColor(completion: @escaping @MainActor (RgbColor?) -> Void) {
        sampleRequestCount += 1
        completion(nextSampledColor)
    }
}
