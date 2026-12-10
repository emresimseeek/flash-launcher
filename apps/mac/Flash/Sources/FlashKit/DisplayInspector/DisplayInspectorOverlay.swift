import AppKit
import CoreGraphics
import FlashCore
import Foundation

/// Non-activating Space Black Matte floating HUD panel listing attached displays as live cards
/// with window-teleport and spec-copy actions. Zero timers and zero CPU while hidden.
@MainActor
public final class DisplayInspectorOverlayPanel: NSPanel {
    private let contentViewBox: DisplayInspectorContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var onNextDisplay: (@MainActor () -> Void)? {
        get { contentViewBox.onNextDisplay }
        set { contentViewBox.onNextDisplay = newValue }
    }

    public var onCenterOnDisplay: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onCenterOnDisplay }
        set { contentViewBox.onCenterOnDisplay = newValue }
    }

    public var onCopySpecs: (@MainActor () -> Void)? {
        get { contentViewBox.onCopySpecs }
        set { contentViewBox.onCopySpecs = newValue }
    }

    public var onRefresh: (@MainActor () -> Void)? {
        get { contentViewBox.onRefresh }
        set { contentViewBox.onRefresh = newValue }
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
            width: DisplayInspectorMetrics.hudWidth,
            height: DisplayInspectorMetrics.hudHeight
        )
        self.contentViewBox = DisplayInspectorContentView(frame: NSRect(origin: .zero, size: initialRect.size))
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
        setAccessibilityIdentifier("flash.displayinspector.panel")
        setAccessibilityLabel("Display Inspector and Window Teleport")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public func show(snapshot: DisplayInspectorSnapshot) {
        contentViewBox.render(snapshot: snapshot)
        if !hasPositioned {
            setFrame(DisplayInspectorModel.hudFrame(in: screenFrameProvider()), display: false)
            hasPositioned = true
        }
        if ordersOnScreen {
            orderFrontRegardless()
        }
        isShown = true
    }

    public func update(snapshot: DisplayInspectorSnapshot) {
        contentViewBox.render(snapshot: snapshot)
    }

    public func hide() {
        guard isShown else { return }
        if ordersOnScreen {
            orderOut(nil)
        }
        isShown = false
    }

    /// Number of rendered display cards currently shown inside the HUD content view (for tests).
    public var renderedCardCount: Int {
        contentViewBox.renderedCardCount
    }

    private static func defaultVisibleFrame() -> NSRect {
        let screen = NSScreen.main ?? NSScreen.screens.first
        return screen?.visibleFrame
            ?? NSRect(
                x: 0,
                y: 0,
                width: DisplayInspectorMetrics.fallbackScreenWidth,
                height: DisplayInspectorMetrics.fallbackScreenHeight
            )
    }
}

/// Top-left flipped document container so display cards stack naturally inside `NSScrollView`.
@MainActor
private final class FlippedCardContainerView: NSView {
    override var isFlipped: Bool { true }
}

/// Single Space Black Matte display card with specs and a `Center #N` teleport button.
@MainActor
private final class DisplayCardView: NSView {
    private let displayIndex: Int
    private let titleLabel = NSTextField(labelWithString: "")
    private let specLabel = NSTextField(labelWithString: "")
    private let primaryBadge = NSView()
    private let primaryBadgeLabel = NSTextField(labelWithString: "Primary")
    private let centerButton = NSButton()
    private let showsPrimaryBadge: Bool

    var onCenter: (@MainActor (Int) -> Void)?

    init(display: DisplayInfo, frame frameRect: NSRect) {
        self.displayIndex = display.index
        self.showsPrimaryBadge = display.isPrimary
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = DisplayInspectorMetrics.cardCornerRadius
        layer?.borderWidth = DisplayInspectorMetrics.borderWidth
        layer?.backgroundColor = DisplayInspectorMetrics.cardBackground(for: self)
        layer?.borderColor =
            display.isPrimary
            ? DisplayInspectorMetrics.primaryCardBorder(for: self)
            : DisplayInspectorMetrics.panelBorder(for: self)

        let displayName = display.name.trimmingCharacters(in: .whitespacesAndNewlines)
        titleLabel.stringValue =
            displayName.isEmpty
            ? "Display \(display.index)"
            : "Display \(display.index) \u{00B7} \(displayName)"
        titleLabel.font = DisplayInspectorMetrics.cardTitleFont
        titleLabel.textColor = DisplayInspectorMetrics.primaryTextColor
        titleLabel.lineBreakMode = .byTruncatingTail

        specLabel.stringValue = DisplayInspectorModel.formatCardSpecLine(display)
        specLabel.font = DisplayInspectorMetrics.specFont
        specLabel.textColor = DisplayInspectorMetrics.secondaryTextColor
        specLabel.lineBreakMode = .byTruncatingTail

        primaryBadge.wantsLayer = true
        primaryBadge.layer?.cornerRadius = DisplayInspectorMetrics.badgeCornerRadius
        primaryBadge.layer?.backgroundColor = DisplayInspectorMetrics.primaryBadgeFill
        primaryBadge.isHidden = !display.isPrimary
        primaryBadgeLabel.font = DisplayInspectorMetrics.badgeFont
        primaryBadgeLabel.textColor = DisplayInspectorMetrics.badgeTextColor
        primaryBadgeLabel.alignment = .center

        centerButton.isBordered = false
        centerButton.bezelStyle = .regularSquare
        centerButton.wantsLayer = true
        centerButton.layer?.cornerRadius = DisplayInspectorMetrics.buttonCornerRadius
        centerButton.layer?.backgroundColor = DisplayInspectorMetrics.surfaceBackground(for: self)
        centerButton.attributedTitle = NSAttributedString(
            string: "Center #\(display.index)",
            attributes: [
                .font: DisplayInspectorMetrics.controlFont,
                .foregroundColor: DisplayInspectorMetrics.primaryTextColor,
            ]
        )
        centerButton.target = self
        centerButton.action = #selector(handleCenter)
        centerButton.setAccessibilityLabel("Center active window on Display \(display.index)")

        addSubview(titleLabel)
        addSubview(specLabel)
        addSubview(primaryBadge)
        primaryBadge.addSubview(primaryBadgeLabel)
        addSubview(centerButton)
        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private func layoutSubviews() {
        let padX = DisplayInspectorMetrics.cardPaddingX
        let padY = DisplayInspectorMetrics.cardPaddingY
        let buttonWidth = DisplayInspectorMetrics.centerButtonWidth
        let buttonHeight = DisplayInspectorMetrics.smallButtonHeight
        let buttonX = bounds.width - padX - buttonWidth
        let buttonY = ((bounds.height - buttonHeight) / DisplayInspectorMetrics.halfDivisor).rounded()
        centerButton.frame = NSRect(x: buttonX, y: buttonY, width: buttonWidth, height: buttonHeight)

        let textMaxRight = buttonX - DisplayInspectorMetrics.itemGap
        let availableWidth = max(DisplayInspectorMetrics.minCardTextWidth, textMaxRight - padX)

        titleLabel.sizeToFit()
        specLabel.sizeToFit()
        let titleY = bounds.height - padY - titleLabel.frame.height
        if showsPrimaryBadge {
            let badgeW = DisplayInspectorMetrics.primaryBadgeWidth
            let badgeH = DisplayInspectorMetrics.primaryBadgeHeight
            let titleWidth = min(
                titleLabel.frame.width,
                max(DisplayInspectorMetrics.minCardTextWidth, availableWidth - badgeW - DisplayInspectorMetrics.itemGap)
            )
            titleLabel.frame = NSRect(x: padX, y: titleY, width: titleWidth, height: titleLabel.frame.height)
            let badgeX = min(titleLabel.frame.maxX + DisplayInspectorMetrics.itemGap, textMaxRight - badgeW)
            let badgeY =
                (titleY + ((titleLabel.frame.height - badgeH) / DisplayInspectorMetrics.halfDivisor)).rounded()
            primaryBadge.frame = NSRect(x: badgeX, y: badgeY, width: badgeW, height: badgeH)
            primaryBadgeLabel.sizeToFit()
            let badgeLabelY =
                ((badgeH - primaryBadgeLabel.frame.height) / DisplayInspectorMetrics.halfDivisor).rounded()
            primaryBadgeLabel.frame = NSRect(
                x: 0,
                y: badgeLabelY,
                width: badgeW,
                height: primaryBadgeLabel.frame.height
            )
        } else {
            titleLabel.frame = NSRect(x: padX, y: titleY, width: availableWidth, height: titleLabel.frame.height)
        }

        specLabel.frame = NSRect(x: padX, y: padY, width: availableWidth, height: specLabel.frame.height)
    }

    @objc private func handleCenter() {
        onCenter?(displayIndex)
    }
}

/// Space Black Matte floating HUD content view hosting live display cards and teleport actions.
@MainActor
private final class DisplayInspectorContentView: NSView {
    private let titleLabel = NSTextField(labelWithString: "Display Inspector & Teleport")
    private let closeButton = NSButton()
    private let scrollView = NSScrollView()
    private let cardsContainer = FlippedCardContainerView()
    private let emptyLabel = NSTextField(labelWithString: "No displays detected")
    private let statusLabel = NSTextField(labelWithString: "")
    private let nextDisplayButton = NSButton()
    private let copySpecsButton = NSButton()
    private let refreshButton = NSButton()
    private var cardViews: [DisplayCardView] = []

    var onNextDisplay: (@MainActor () -> Void)?
    var onCenterOnDisplay: (@MainActor (Int) -> Void)?
    var onCopySpecs: (@MainActor () -> Void)?
    var onRefresh: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedCardCount: Int {
        cardViews.count
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = DisplayInspectorMetrics.panelCornerRadius
        layer?.borderWidth = DisplayInspectorMetrics.borderWidth
        layer?.backgroundColor = DisplayInspectorMetrics.panelBackground(for: self)
        layer?.borderColor = DisplayInspectorMetrics.panelBorder(for: self)

        titleLabel.font = DisplayInspectorMetrics.titleFont
        titleLabel.textColor = DisplayInspectorMetrics.primaryTextColor

        configureButton(closeButton, action: #selector(handleClose))
        closeButton.imagePosition = .imageOnly
        closeButton.image = NSImage(
            systemSymbolName: "xmark",
            accessibilityDescription: "Close Display Inspector"
        )?.withSymbolConfiguration(DisplayInspectorMetrics.buttonSymbolConfig)
        closeButton.contentTintColor = DisplayInspectorMetrics.secondaryTextColor

        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.documentView = cardsContainer

        emptyLabel.font = DisplayInspectorMetrics.controlFont
        emptyLabel.textColor = DisplayInspectorMetrics.secondaryTextColor
        emptyLabel.alignment = .center
        emptyLabel.isHidden = true

        statusLabel.font = DisplayInspectorMetrics.statusFont
        statusLabel.textColor = DisplayInspectorMetrics.tertiaryTextColor
        statusLabel.lineBreakMode = .byTruncatingTail

        configureTextButton(nextDisplayButton, title: "Next Display", action: #selector(handleNextDisplay))
        configureTextButton(copySpecsButton, title: "Copy Specs", action: #selector(handleCopySpecs))
        configureTextButton(refreshButton, title: "Refresh", action: #selector(handleRefresh))

        addSubview(titleLabel)
        addSubview(closeButton)
        addSubview(scrollView)
        addSubview(emptyLabel)
        addSubview(statusLabel)
        addSubview(nextDisplayButton)
        addSubview(copySpecsButton)
        addSubview(refreshButton)
        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: DisplayInspectorSnapshot) {
        for card in cardViews {
            card.removeFromSuperview()
        }
        cardViews.removeAll(keepingCapacity: true)

        for display in snapshot.displays {
            let card = DisplayCardView(
                display: display,
                frame: NSRect(
                    x: 0,
                    y: 0,
                    width: bounds.width,
                    height: DisplayInspectorMetrics.cardHeight
                )
            )
            card.onCenter = { [weak self] index in
                self?.onCenterOnDisplay?(index)
            }
            cardsContainer.addSubview(card)
            cardViews.append(card)
        }
        emptyLabel.isHidden = !snapshot.displays.isEmpty
        scrollView.isHidden = snapshot.displays.isEmpty

        if let message = snapshot.statusMessage, !message.isEmpty {
            statusLabel.stringValue = message
        } else {
            let count = snapshot.displays.count
            statusLabel.stringValue = count == 1 ? "1 display attached" : "\(count) displays attached"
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
        button.layer?.cornerRadius = DisplayInspectorMetrics.buttonCornerRadius
        button.layer?.backgroundColor = DisplayInspectorMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
    }

    private func configureTextButton(_ button: NSButton, title: String, action: Selector) {
        configureButton(button, action: action)
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: DisplayInspectorMetrics.controlFont,
                .foregroundColor: DisplayInspectorMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutSubviews() {
        let pad = DisplayInspectorMetrics.padding
        let innerWidth = bounds.width - pad * DisplayInspectorMetrics.halfDivisor

        // Header row.
        let headerY = bounds.height - pad - DisplayInspectorMetrics.headerHeight
        closeButton.frame = NSRect(
            x: bounds.width - pad - DisplayInspectorMetrics.iconButtonWidth,
            y: headerY,
            width: DisplayInspectorMetrics.iconButtonWidth,
            height: DisplayInspectorMetrics.headerHeight
        )
        titleLabel.sizeToFit()
        let titleOffset =
            (DisplayInspectorMetrics.headerHeight - titleLabel.frame.height) / DisplayInspectorMetrics.halfDivisor
        let maxTitleW = innerWidth - DisplayInspectorMetrics.iconButtonWidth - DisplayInspectorMetrics.itemGap
        titleLabel.frame = NSRect(
            x: pad,
            y: (headerY + titleOffset).rounded(),
            width: min(titleLabel.frame.width, maxTitleW),
            height: titleLabel.frame.height
        )

        // Footer action buttons row.
        let footerY = pad
        let colWidth =
            ((innerWidth - DisplayInspectorMetrics.itemGap * DisplayInspectorMetrics.twoGapCount)
            / DisplayInspectorMetrics.threeColumnCount).rounded(.down)
        let footerButtons = [nextDisplayButton, copySpecsButton, refreshButton]
        for (index, button) in footerButtons.enumerated() {
            let x = pad + CGFloat(index) * (colWidth + DisplayInspectorMetrics.itemGap)
            button.frame = NSRect(x: x, y: footerY, width: colWidth, height: DisplayInspectorMetrics.buttonHeight)
        }

        // Status line above footer.
        let statusY = footerY + DisplayInspectorMetrics.buttonHeight + DisplayInspectorMetrics.itemGap
        statusLabel.frame = NSRect(
            x: pad,
            y: statusY,
            width: innerWidth,
            height: DisplayInspectorMetrics.statusLineHeight
        )

        // Display cards scroll area between header and status line.
        let listBottom = statusY + DisplayInspectorMetrics.statusLineHeight + DisplayInspectorMetrics.itemGap
        let listTop = headerY - DisplayInspectorMetrics.rowGap
        let listHeight = max(DisplayInspectorMetrics.emptyLabelHeight, listTop - listBottom)
        let listFrame = NSRect(x: pad, y: listBottom, width: innerWidth, height: listHeight)
        scrollView.frame = listFrame

        let emptyOffset =
            ((listHeight - DisplayInspectorMetrics.emptyLabelHeight) / DisplayInspectorMetrics.halfDivisor).rounded()
        let emptyY = listBottom + emptyOffset
        emptyLabel.frame = NSRect(
            x: pad,
            y: emptyY,
            width: innerWidth,
            height: DisplayInspectorMetrics.emptyLabelHeight
        )

        let cardH = DisplayInspectorMetrics.cardHeight
        let cardGap = DisplayInspectorMetrics.cardGap
        let totalHeight =
            cardViews.isEmpty
            ? listHeight
            : CGFloat(cardViews.count) * cardH + CGFloat(max(0, cardViews.count - 1)) * cardGap
        cardsContainer.frame = NSRect(x: 0, y: 0, width: innerWidth, height: max(listHeight, totalHeight))
        for (index, card) in cardViews.enumerated() {
            let y = CGFloat(index) * (cardH + cardGap)
            card.frame = NSRect(x: 0, y: y, width: innerWidth, height: cardH)
        }
    }

    @objc private func handleNextDisplay() { onNextDisplay?() }
    @objc private func handleCopySpecs() { onCopySpecs?() }
    @objc private func handleRefresh() { onRefresh?() }
    @objc private func handleClose() { onClose?() }
}

/// Live macOS driver using `NSScreen`, `CGDisplayCopyDisplayMode`, lazy `DisplayInspectorOverlayPanel`,
/// and the existing `WindowAccess` Accessibility seam (zero permission prompts).
@MainActor
public final class LiveDisplayInspectorDriver: DisplayInspectorDriver {
    public private(set) var panel: DisplayInspectorOverlayPanel?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let displaysProvider: @MainActor () -> [DisplayInfo]
    private let windowAccess: any WindowAccess
    private let frontPIDProvider: @MainActor () -> pid_t
    private let ownPID: pid_t
    private let ordersOnScreen: Bool

    public var onNextDisplay: (@MainActor () -> Void)?
    public var onCenterOnDisplay: (@MainActor (Int) -> Void)?
    public var onCopySpecs: (@MainActor () -> Void)?
    public var onRefresh: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        displaysProvider: (@MainActor () -> [DisplayInfo])? = nil,
        windowAccess: any WindowAccess = SystemWindowAccess(),
        frontPIDProvider: (@MainActor () -> pid_t)? = nil,
        ownPID: pid_t = ProcessInfo.processInfo.processIdentifier,
        ordersOnScreen: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.displaysProvider = displaysProvider ?? Self.readAttachedDisplays
        self.windowAccess = windowAccess
        self.frontPIDProvider =
            frontPIDProvider ?? {
                NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0
            }
        self.ownPID = ownPID
        self.ordersOnScreen = ordersOnScreen
    }

    public func enumerateDisplays() -> [DisplayInfo] {
        displaysProvider()
    }

    public func show(snapshot: DisplayInspectorSnapshot) {
        let target = ensurePanel()
        target.show(snapshot: snapshot)
    }

    public func update(snapshot: DisplayInspectorSnapshot) {
        panel?.update(snapshot: snapshot)
    }

    public func hide() {
        panel?.hide()
    }

    public func activeWindow() -> ActiveWindowLookup {
        guard windowAccess.isTrusted() else {
            return .missingAccessibility
        }
        let pid = frontPIDProvider()
        switch windowAccess.frontWindow(pid: pid, ownPID: ownPID, readTitle: false) {
        case .success(let handle):
            switch windowAccess.readFrame(of: handle) {
            case .success(let rect):
                let frame = CGRect(x: rect.x, y: rect.y, width: rect.width, height: rect.height)
                return .window(DisplayWindowTarget(handle: handle, token: handle.fakeID, frame: frame))
            case .failure(.apiDisabled):
                return .missingAccessibility
            case .failure:
                return .none
            }
        case .failure(.apiDisabled):
            return .missingAccessibility
        case .failure:
            return .none
        }
    }

    public func moveWindow(_ target: DisplayWindowTarget, to bounds: CGRect) -> Bool {
        guard windowAccess.isTrusted(), let handle = target.handle else {
            return false
        }
        let rect = WindowRect(
            x: Double(bounds.origin.x),
            y: Double(bounds.origin.y),
            width: Double(bounds.size.width),
            height: Double(bounds.size.height)
        )
        if case .success = windowAccess.setFrame(rect, on: handle) {
            return true
        }
        return false
    }

    /// Reads currently attached macOS displays via `NSScreen` and `CGDisplayCopyDisplayMode`.
    public static func readAttachedDisplays() -> [DisplayInfo] {
        let screens = NSScreen.screens
        guard let primaryMaxY = screens.first?.frame.maxY else { return [] }
        let mainDisplayID = CGMainDisplayID()
        return screens.enumerated().map { offset, screen in
            let number = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber
            let displayID = CGDirectDisplayID(number?.uint32Value ?? 0)
            let scaleFactor = screen.backingScaleFactor
            let scalePercent = DisplayInspectorModel.computeScalePercent(backingScaleFactor: scaleFactor)
            var pixelWidth = Int((screen.frame.width * scaleFactor).rounded())
            var pixelHeight = Int((screen.frame.height * scaleFactor).rounded())
            var refreshHz = 0
            if displayID != 0, let mode = CGDisplayCopyDisplayMode(displayID) {
                let modeW = Int(mode.pixelWidth)
                let modeH = Int(mode.pixelHeight)
                if modeW > 0, modeH > 0 {
                    pixelWidth = modeW
                    pixelHeight = modeH
                }
                let rate = mode.refreshRate
                if rate.isFinite, rate > 0 {
                    refreshHz = Int(rate.rounded())
                }
            }
            if refreshHz == 0, screen.maximumFramesPerSecond > 0 {
                refreshHz = screen.maximumFramesPerSecond
            }
            let isPrimary = displayID != 0 ? (displayID == mainDisplayID) : (offset == 0)
            let axFrame = ScreenCoordinates.flipRect(screen.frame, primaryMaxY: primaryMaxY)
            let axVisible = ScreenCoordinates.flipRect(screen.visibleFrame, primaryMaxY: primaryMaxY)
            return DisplayInfo(
                index: offset + 1,
                displayID: displayID,
                name: screen.localizedName,
                pixelWidth: pixelWidth,
                pixelHeight: pixelHeight,
                scalePercent: scalePercent,
                refreshHz: refreshHz,
                isPrimary: isPrimary,
                orientation: DisplayOrientation.from(width: pixelWidth, height: pixelHeight),
                frame: CGRect(x: axFrame.x, y: axFrame.y, width: axFrame.width, height: axFrame.height),
                visibleFrame: CGRect(
                    x: axVisible.x,
                    y: axVisible.y,
                    width: axVisible.width,
                    height: axVisible.height
                )
            )
        }
    }

    private func ensurePanel() -> DisplayInspectorOverlayPanel {
        if let panel {
            return panel
        }
        let created = DisplayInspectorOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onNextDisplay = { [weak self] in self?.onNextDisplay?() }
        created.onCenterOnDisplay = { [weak self] index in self?.onCenterOnDisplay?(index) }
        created.onCopySpecs = { [weak self] in self?.onCopySpecs?() }
        created.onRefresh = { [weak self] in self?.onRefresh?() }
        created.onClose = { [weak self] in self?.onClose?() }
        panel = created
        return created
    }
}

/// Headless recording driver used in `--system-runner record` and unit tests without WindowServer or AX calls.
@MainActor
public final class RecordingDisplayInspectorDriver: DisplayInspectorDriver {
    public var stubDisplays: [DisplayInfo]
    public var stubActiveWindow: ActiveWindowLookup
    public var moveResult = true
    public private(set) var isShown = false
    public private(set) var showCount = 0
    public private(set) var updateCount = 0
    public private(set) var hideCount = 0
    public private(set) var moveCalls: [(target: DisplayWindowTarget, bounds: CGRect)] = []
    public private(set) var lastSnapshot: DisplayInspectorSnapshot?

    public var onNextDisplay: (@MainActor () -> Void)?
    public var onCenterOnDisplay: (@MainActor (Int) -> Void)?
    public var onCopySpecs: (@MainActor () -> Void)?
    public var onRefresh: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(
        stubDisplays: [DisplayInfo] = [],
        stubActiveWindow: ActiveWindowLookup = .none
    ) {
        self.stubDisplays = stubDisplays
        self.stubActiveWindow = stubActiveWindow
    }

    public func enumerateDisplays() -> [DisplayInfo] {
        stubDisplays
    }

    public func show(snapshot: DisplayInspectorSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func update(snapshot: DisplayInspectorSnapshot) {
        updateCount += 1
        lastSnapshot = snapshot
    }

    public func hide() {
        guard isShown else { return }
        isShown = false
        hideCount += 1
    }

    public func activeWindow() -> ActiveWindowLookup {
        stubActiveWindow
    }

    public func moveWindow(_ target: DisplayWindowTarget, to bounds: CGRect) -> Bool {
        moveCalls.append((target: target, bounds: bounds))
        if moveResult {
            stubActiveWindow = .window(
                DisplayWindowTarget(handle: target.handle, token: target.token, frame: bounds)
            )
        }
        return moveResult
    }
}
