import AppKit
import Foundation

/// Centered Space Black Matte `NSPanel` for the Menu Bar Organizer & Auto-Hide Spacer HUD.
/// Created lazily on show and destroyed on hide so hidden state keeps zero HUD panels.
@MainActor
public final class MenuBarOrganizerOverlayPanel: NSPanel {
    private let contentViewBox: MenuBarOrganizerContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedStatusText: String {
        contentViewBox.renderedStatusText
    }

    public var onToggleEnabled: (@MainActor () -> Void)? {
        get { contentViewBox.onToggleEnabled }
        set { contentViewBox.onToggleEnabled = newValue }
    }

    public var onToggleCollapsed: (@MainActor () -> Void)? {
        get { contentViewBox.onToggleCollapsed }
        set { contentViewBox.onToggleCollapsed = newValue }
    }

    public var onSelectDividerStyle: (@MainActor (MenuBarDividerStyle) -> Void)? {
        get { contentViewBox.onSelectDividerStyle }
        set { contentViewBox.onSelectDividerStyle = newValue }
    }

    public var onSelectAutoRehide: (@MainActor (MenuBarAutoRehideInterval) -> Void)? {
        get { contentViewBox.onSelectAutoRehide }
        set { contentViewBox.onSelectAutoRehide = newValue }
    }

    public var onSelectWidthMode: (@MainActor (MenuBarCollapseWidthMode) -> Void)? {
        get { contentViewBox.onSelectWidthMode }
        set { contentViewBox.onSelectWidthMode = newValue }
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
            width: MenuBarOrganizerMetrics.panelWidth,
            height: MenuBarOrganizerMetrics.panelHeight
        )
        self.contentViewBox = MenuBarOrganizerContentView(frame: initialRect)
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
        isMovable = true
        isMovableByWindowBackground = true
        animationBehavior = .none
        setAccessibilityIdentifier("flash.menubarorganizer.panel")
        setAccessibilityLabel("Menu Bar Organizer")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: MenuBarOrganizerSnapshot) {
        if !hasPositioned {
            setFrame(Self.centeredFrame(in: screenFrameProvider()), display: false)
            hasPositioned = true
        }
        contentViewBox.frame = NSRect(origin: .zero, size: frame.size)
        contentViewBox.render(snapshot: snapshot)
        if !isShown {
            isShown = true
            if ordersOnScreen {
                makeKeyAndOrderFront(nil)
            }
        }
    }

    public func hidePanel() {
        isShown = false
        hasPositioned = false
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
        if event.keyCode == MenuBarOrganizerMetrics.escapeKeyCode {
            onClose?()
            return true
        }
        if event.keyCode == MenuBarOrganizerMetrics.spaceKeyCode, flags.isEmpty {
            onToggleCollapsed?()
            return true
        }
        return false
    }

    public static func centeredFrame(in screenFrame: NSRect) -> NSRect {
        let width = MenuBarOrganizerMetrics.panelWidth
        let height = MenuBarOrganizerMetrics.panelHeight
        let x = screenFrame.minX + ((screenFrame.width - width) / MenuBarOrganizerMetrics.halfDivisor).rounded()
        let y = screenFrame.minY + ((screenFrame.height - height) / MenuBarOrganizerMetrics.halfDivisor).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    private static func defaultVisibleFrame() -> NSRect {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            return screen.visibleFrame
        }
        return NSRect(
            x: 0,
            y: 0,
            width: MenuBarOrganizerMetrics.fallbackScreenWidth,
            height: MenuBarOrganizerMetrics.fallbackScreenHeight
        )
    }
}

@MainActor
private final class MenuBarOrganizerContentView: NSView {
    private let headerLabel = NSTextField(labelWithString: "Menu Bar Organizer")
    private let statusPill = NSTextField(labelWithString: "Disabled")
    private let closeButton = NSButton()
    private let enableButton = NSButton()
    private let collapseButton = NSButton()
    private let dividerSectionLabel = NSTextField(labelWithString: "Divider Glyph")
    private var dividerButtons: [(MenuBarDividerStyle, NSButton)] = []
    private let autoHideSectionLabel = NSTextField(labelWithString: "Auto Re-Hide When Expanded")
    private var autoHideButtons: [(MenuBarAutoRehideInterval, NSButton)] = []
    private let widthSectionLabel = NSTextField(labelWithString: "Collapse Spacer Mode")
    private var widthButtons: [(MenuBarCollapseWidthMode, NSButton)] = []
    private let tipContainer = NSView()
    private let tipLabel = NSTextField(
        labelWithString: "Hold Command and drag icons left of the Flash divider to hide them"
    )
    private let footerLabel = NSTextField(labelWithString: "")
    private var latestSnapshot: MenuBarOrganizerSnapshot?

    var onToggleEnabled: (@MainActor () -> Void)?
    var onToggleCollapsed: (@MainActor () -> Void)?
    var onSelectDividerStyle: (@MainActor (MenuBarDividerStyle) -> Void)?
    var onSelectAutoRehide: (@MainActor (MenuBarAutoRehideInterval) -> Void)?
    var onSelectWidthMode: (@MainActor (MenuBarCollapseWidthMode) -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedStatusText: String {
        statusPill.stringValue
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = MenuBarOrganizerMetrics.panelCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = MenuBarOrganizerMetrics.borderWidth

        configureHeader()
        configurePrimaryButtons()
        configureOptionRows()
        configureTipCard()
        configureFooter()
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    func render(snapshot: MenuBarOrganizerSnapshot) {
        latestSnapshot = snapshot
        statusPill.stringValue = snapshot.state.badgeTitle
        enableButton.title = snapshot.isEnabled ? "Disable Organizer" : "Enable Organizer"
        collapseButton.title = snapshot.isCollapsed ? "Expand Icons (Space)" : "Collapse Icons (Space)"
        collapseButton.isEnabled = snapshot.isEnabled

        if let status = snapshot.statusMessage, !status.isEmpty {
            footerLabel.stringValue = status
        } else {
            footerLabel.stringValue = "Space Collapse / Expand \u{00B7} Esc Close"
        }

        applySelectionColors(snapshot: snapshot)
        needsLayout = true
        layoutSubtreeIfNeeded()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
        if let latestSnapshot {
            applySelectionColors(snapshot: latestSnapshot)
        }
    }

    override func layout() {
        super.layout()
        let pad = MenuBarOrganizerMetrics.panelPadding
        let gap = MenuBarOrganizerMetrics.itemGap
        let secGap = MenuBarOrganizerMetrics.sectionGap
        let half = MenuBarOrganizerMetrics.halfDivisor
        let contentW = max(0, bounds.width - pad * half)

        let headerY = bounds.height - pad - MenuBarOrganizerMetrics.headerHeight
        let closeSide = MenuBarOrganizerMetrics.closeButtonSize
        closeButton.frame = NSRect(
            x: bounds.width - pad - closeSide,
            y: headerY + ((MenuBarOrganizerMetrics.headerHeight - closeSide) / half).rounded(),
            width: closeSide,
            height: closeSide
        )
        let pillW = MenuBarOrganizerMetrics.statusPillWidth
        let pillH = MenuBarOrganizerMetrics.pillHeight
        statusPill.frame = NSRect(
            x: closeButton.frame.minX - gap - pillW,
            y: headerY + ((MenuBarOrganizerMetrics.headerHeight - pillH) / half).rounded(),
            width: pillW,
            height: pillH
        )
        headerLabel.frame = NSRect(
            x: pad,
            y: headerY,
            width: max(0, statusPill.frame.minX - pad - gap),
            height: MenuBarOrganizerMetrics.headerHeight
        )

        var cursorY = headerY - secGap - MenuBarOrganizerMetrics.primaryRowHeight
        let halfW = ((contentW - gap) / half).rounded(.down)
        enableButton.frame = NSRect(x: pad, y: cursorY, width: halfW, height: MenuBarOrganizerMetrics.primaryRowHeight)
        collapseButton.frame = NSRect(
            x: pad + halfW + gap,
            y: cursorY,
            width: max(0, contentW - halfW - gap),
            height: MenuBarOrganizerMetrics.primaryRowHeight
        )

        cursorY = layoutSection(
            label: dividerSectionLabel,
            buttons: dividerButtons.map(\.1),
            topY: cursorY - secGap,
            x: pad,
            width: contentW
        )
        cursorY = layoutSection(
            label: autoHideSectionLabel,
            buttons: autoHideButtons.map(\.1),
            topY: cursorY - secGap,
            x: pad,
            width: contentW
        )
        cursorY = layoutSection(
            label: widthSectionLabel,
            buttons: widthButtons.map(\.1),
            topY: cursorY - secGap,
            x: pad,
            width: contentW
        )

        let tipY = cursorY - secGap - MenuBarOrganizerMetrics.tipCardHeight
        tipContainer.frame = NSRect(x: pad, y: tipY, width: contentW, height: MenuBarOrganizerMetrics.tipCardHeight)
        let tipPadX = MenuBarOrganizerMetrics.tipPadX
        let tipTextH = MenuBarOrganizerMetrics.sectionLabelHeight
        tipLabel.frame = NSRect(
            x: tipPadX,
            y: ((tipContainer.bounds.height - tipTextH) / half).rounded(),
            width: max(0, tipContainer.bounds.width - tipPadX * half),
            height: tipTextH
        )

        footerLabel.frame = NSRect(x: pad, y: pad, width: contentW, height: MenuBarOrganizerMetrics.footerHeight)
    }

    private func layoutSection(
        label: NSTextField,
        buttons: [NSButton],
        topY: CGFloat,
        x startX: CGFloat,
        width: CGFloat
    ) -> CGFloat {
        let labelY = topY - MenuBarOrganizerMetrics.sectionLabelHeight
        label.frame = NSRect(x: startX, y: labelY, width: width, height: MenuBarOrganizerMetrics.sectionLabelHeight)
        let rowY = labelY - MenuBarOrganizerMetrics.smallGap - MenuBarOrganizerMetrics.optionRowHeight
        let count = buttons.count
        guard count > 0 else { return rowY }
        let gap = MenuBarOrganizerMetrics.itemGap
        let totalGaps = CGFloat(max(0, count - 1)) * gap
        let btnW = max(0, ((width - totalGaps) / CGFloat(count)).rounded(.down))
        var x = startX
        for button in buttons {
            button.frame = NSRect(x: x, y: rowY, width: btnW, height: MenuBarOrganizerMetrics.optionRowHeight)
            x += btnW + gap
        }
        return rowY
    }

    private func configureHeader() {
        headerLabel.font = MenuBarOrganizerMetrics.headerFont
        headerLabel.textColor = MenuBarOrganizerMetrics.primaryTextColor
        addSubview(headerLabel)

        statusPill.wantsLayer = true
        statusPill.layer?.cornerRadius = MenuBarOrganizerMetrics.pillCornerRadius
        statusPill.layer?.masksToBounds = true
        statusPill.font = MenuBarOrganizerMetrics.pillFont
        statusPill.alignment = .center
        addSubview(statusPill)

        closeButton.isBordered = false
        closeButton.wantsLayer = true
        closeButton.layer?.cornerRadius = MenuBarOrganizerMetrics.optionButtonCornerRadius
        closeButton.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close")?
            .withSymbolConfiguration(MenuBarOrganizerMetrics.closeSymbolConfig)
        closeButton.contentTintColor = MenuBarOrganizerMetrics.secondaryTextColor
        closeButton.target = self
        closeButton.action = #selector(handleCloseClick)
        addSubview(closeButton)
    }

    private func configurePrimaryButtons() {
        for (button, action) in [
            (enableButton, #selector(handleEnableClick)),
            (collapseButton, #selector(handleCollapseClick)),
        ] {
            button.isBordered = false
            button.wantsLayer = true
            button.layer?.cornerRadius = MenuBarOrganizerMetrics.primaryButtonCornerRadius
            button.font = MenuBarOrganizerMetrics.primaryButtonFont
            button.target = self
            button.action = action
            addSubview(button)
        }
    }

    private func configureOptionRows() {
        for label in [dividerSectionLabel, autoHideSectionLabel, widthSectionLabel] {
            label.font = MenuBarOrganizerMetrics.sectionFont
            label.textColor = MenuBarOrganizerMetrics.secondaryTextColor
            addSubview(label)
        }

        for (index, style) in MenuBarDividerStyle.allCases.enumerated() {
            let button = makeOptionButton(
                title: "\(style.title) (\(style.glyph(collapsed: true)))",
                tag: index,
                action: #selector(handleDividerStyleClick(_:))
            )
            dividerButtons.append((style, button))
        }

        for interval in MenuBarAutoRehideInterval.allCases {
            let button = makeOptionButton(
                title: interval.title,
                tag: interval.rawValue,
                action: #selector(handleAutoRehideClick(_:))
            )
            autoHideButtons.append((interval, button))
        }

        for (index, mode) in MenuBarCollapseWidthMode.allCases.enumerated() {
            let button = makeOptionButton(
                title: mode.title,
                tag: index,
                action: #selector(handleWidthModeClick(_:))
            )
            widthButtons.append((mode, button))
        }
    }

    private func makeOptionButton(title: String, tag: Int, action: Selector) -> NSButton {
        let button = NSButton()
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = MenuBarOrganizerMetrics.optionButtonCornerRadius
        button.font = MenuBarOrganizerMetrics.optionFont
        button.title = title
        button.tag = tag
        button.target = self
        button.action = action
        addSubview(button)
        return button
    }

    private func configureTipCard() {
        tipContainer.wantsLayer = true
        tipContainer.layer?.cornerRadius = MenuBarOrganizerMetrics.tipCardCornerRadius
        tipContainer.layer?.borderWidth = MenuBarOrganizerMetrics.borderWidth
        addSubview(tipContainer)

        tipLabel.font = MenuBarOrganizerMetrics.tipFont
        tipLabel.textColor = MenuBarOrganizerMetrics.secondaryTextColor
        tipLabel.lineBreakMode = .byTruncatingTail
        tipContainer.addSubview(tipLabel)
    }

    private func configureFooter() {
        footerLabel.font = MenuBarOrganizerMetrics.footerFont
        footerLabel.textColor = MenuBarOrganizerMetrics.tertiaryTextColor
        footerLabel.lineBreakMode = .byTruncatingTail
        addSubview(footerLabel)
    }

    private func applyColors() {
        layer?.backgroundColor = MenuBarOrganizerMetrics.panelBackground(for: self)
        layer?.borderColor = MenuBarOrganizerMetrics.panelBorder(for: self)
        closeButton.layer?.backgroundColor = MenuBarOrganizerMetrics.buttonBackground(for: self)
        tipContainer.layer?.backgroundColor = MenuBarOrganizerMetrics.tipBackground(for: self)
        tipContainer.layer?.borderColor = MenuBarOrganizerMetrics.panelBorder(for: self)
    }

    private func applySelectionColors(snapshot: MenuBarOrganizerSnapshot) {
        let idleBg = MenuBarOrganizerMetrics.buttonBackground(for: self)
        let activeBg = MenuBarOrganizerMetrics.selectedBackground

        switch snapshot.state {
        case .disabled:
            statusPill.layer?.backgroundColor = idleBg
            statusPill.textColor = MenuBarOrganizerMetrics.secondaryTextColor
        case .expanded:
            statusPill.layer?.backgroundColor = MenuBarOrganizerMetrics.expandedPillBackground
            statusPill.textColor = MenuBarOrganizerMetrics.expandedTextColor
        case .collapsed:
            statusPill.layer?.backgroundColor = MenuBarOrganizerMetrics.collapsedPillBackground
            statusPill.textColor = MenuBarOrganizerMetrics.accentTextColor
        }

        enableButton.layer?.backgroundColor = snapshot.isEnabled ? activeBg : idleBg
        enableButton.contentTintColor =
            snapshot.isEnabled ? MenuBarOrganizerMetrics.accentTextColor : MenuBarOrganizerMetrics.primaryTextColor

        collapseButton.layer?.backgroundColor = snapshot.isCollapsed ? activeBg : idleBg
        collapseButton.contentTintColor =
            snapshot.isCollapsed ? MenuBarOrganizerMetrics.accentTextColor : MenuBarOrganizerMetrics.primaryTextColor

        for (style, button) in dividerButtons {
            let selected = style == snapshot.dividerStyle
            button.layer?.backgroundColor = selected ? activeBg : idleBg
            button.contentTintColor =
                selected ? MenuBarOrganizerMetrics.accentTextColor : MenuBarOrganizerMetrics.secondaryTextColor
        }

        for (interval, button) in autoHideButtons {
            let selected = interval == snapshot.autoRehide
            button.layer?.backgroundColor = selected ? activeBg : idleBg
            button.contentTintColor =
                selected ? MenuBarOrganizerMetrics.accentTextColor : MenuBarOrganizerMetrics.secondaryTextColor
        }

        for (mode, button) in widthButtons {
            let selected = mode == snapshot.collapseWidthMode
            button.layer?.backgroundColor = selected ? activeBg : idleBg
            button.contentTintColor =
                selected ? MenuBarOrganizerMetrics.accentTextColor : MenuBarOrganizerMetrics.secondaryTextColor
        }
    }

    @objc private func handleEnableClick() { onToggleEnabled?() }
    @objc private func handleCollapseClick() { onToggleCollapsed?() }
    @objc private func handleCloseClick() { onClose?() }

    @objc private func handleDividerStyleClick(_ sender: NSButton) {
        let cases = MenuBarDividerStyle.allCases
        guard cases.indices.contains(sender.tag) else { return }
        onSelectDividerStyle?(cases[sender.tag])
    }

    @objc private func handleAutoRehideClick(_ sender: NSButton) {
        guard let interval = MenuBarAutoRehideInterval(rawValue: sender.tag) else { return }
        onSelectAutoRehide?(interval)
    }

    @objc private func handleWidthModeClick(_ sender: NSButton) {
        let cases = MenuBarCollapseWidthMode.allCases
        guard cases.indices.contains(sender.tag) else { return }
        onSelectWidthMode?(cases[sender.tag])
    }
}
