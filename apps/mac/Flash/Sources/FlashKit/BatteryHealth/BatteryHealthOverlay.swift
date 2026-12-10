import AppKit
import Foundation

/// Draggable, non-activating Space Black Matte floating `NSPanel` for the Battery Health,
/// Cycle Count & Charge-Target Alert HUD.
@MainActor
public final class BatteryHealthOverlayPanel: NSPanel {
    private let contentViewBox: BatteryHealthContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedHeroTitle: String { contentViewBox.renderedHeroTitle }
    public var renderedHeroSubtitle: String { contentViewBox.renderedHeroSubtitle }
    public var isTargetBannerVisible: Bool { contentViewBox.isTargetBannerVisible }

    public var onSelectTarget: (@MainActor (BatteryChargeTarget) -> Void)? {
        get { contentViewBox.onSelectTarget }
        set { contentViewBox.onSelectTarget = newValue }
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
            width: BatteryHealthMetrics.panelWidth,
            height: BatteryHealthMetrics.panelHeight
        )
        self.contentViewBox = BatteryHealthContentView(frame: NSRect(origin: .zero, size: initialRect.size))
        super.init(
            contentRect: initialRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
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
        setAccessibilityIdentifier("flash.batteryhealth.panel")
        setAccessibilityLabel("Battery Health and Charge Target HUD")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: BatteryHealthSnapshot) {
        contentViewBox.render(snapshot: snapshot)
        if !hasPositioned {
            setFrame(BatteryHealthModel.topRightFrame(in: screenFrameProvider()), display: false)
            hasPositioned = true
        }
        if ordersOnScreen {
            orderFrontRegardless()
        }
        isShown = true
    }

    public func hide() {
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
        }
    }

    public func tearDown() {
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
            close()
        }
    }

    private static func defaultVisibleFrame() -> NSRect {
        let screen = NSScreen.main ?? NSScreen.screens.first
        return screen?.visibleFrame
            ?? NSRect(
                x: 0,
                y: 0,
                width: BatteryHealthMetrics.fallbackScreenWidth,
                height: BatteryHealthMetrics.fallbackScreenHeight
            )
    }
}

/// Compact metric card showing a label and monospaced numeric readout.
@MainActor
private final class BatteryMetricTileView: NSView {
    private let label = NSTextField(labelWithString: "")
    private let value = NSTextField(labelWithString: "--")

    init(title: String) {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = BatteryHealthMetrics.cardCornerRadius
        layer?.borderWidth = BatteryHealthMetrics.borderWidth
        layer?.backgroundColor = BatteryHealthMetrics.cardBackground(for: self)
        layer?.borderColor = BatteryHealthMetrics.panelBorder(for: self)

        label.stringValue = title
        label.font = BatteryHealthMetrics.metaFont
        label.textColor = BatteryHealthMetrics.tertiaryTextColor

        value.font = BatteryHealthMetrics.metricValueFont
        value.textColor = BatteryHealthMetrics.primaryTextColor
        value.lineBreakMode = .byTruncatingTail

        addSubview(label)
        addSubview(value)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func setValue(_ text: String, color: NSColor = BatteryHealthMetrics.primaryTextColor) {
        value.stringValue = text
        value.textColor = color
    }

    override func layout() {
        super.layout()
        let padX = BatteryHealthMetrics.cardPadX
        let padY = BatteryHealthMetrics.cardPadY
        let innerW = max(0, bounds.width - padX * BatteryHealthMetrics.halfDivisor)
        label.frame = NSRect(
            x: padX,
            y: bounds.height - padY - BatteryHealthMetrics.cardTitleHeight,
            width: innerW,
            height: BatteryHealthMetrics.cardTitleHeight
        )
        value.frame = NSRect(
            x: padX,
            y: padY,
            width: innerW,
            height: BatteryHealthMetrics.cardValueHeight
        )
    }
}

/// Space Black Matte floating card hosting hero battery readout, 6 health metrics, alert banner,
/// and 5-step Charge Target Alert selector.
@MainActor
private final class BatteryHealthContentView: NSView {
    private let titleLabel = NSTextField(labelWithString: "Battery Health")
    private let refreshButton = NSButton()
    private let closeButton = NSButton()
    private let heroTitleLabel = NSTextField(labelWithString: "AC Power")
    private let heroSubtitleLabel = NSTextField(labelWithString: "No Internal Battery")
    private let progressTrack = NSView()
    private let progressFill = NSView()
    private let healthTile = BatteryMetricTileView(title: "Health")
    private let cyclesTile = BatteryMetricTileView(title: "Cycles")
    private let powerTile = BatteryMetricTileView(title: "Power")
    private let tempTile = BatteryMetricTileView(title: "Temp")
    private let timeTile = BatteryMetricTileView(title: "Time")
    private let capacityTile = BatteryMetricTileView(title: "Capacity")
    private let alertBanner = NSView()
    private let alertBannerLabel = NSTextField(labelWithString: "")
    private let targetTitleLabel = NSTextField(labelWithString: "Charge Target Alert")
    private var targetButtons: [(target: BatteryChargeTarget, button: NSButton)] = []

    private var fillFraction: CGFloat = 0

    var onSelectTarget: (@MainActor (BatteryChargeTarget) -> Void)?
    var onRefresh: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedHeroTitle: String { heroTitleLabel.stringValue }
    var renderedHeroSubtitle: String { heroSubtitleLabel.stringValue }
    var isTargetBannerVisible: Bool { !alertBanner.isHidden }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = BatteryHealthMetrics.panelCornerRadius
        layer?.borderWidth = BatteryHealthMetrics.borderWidth
        layer?.backgroundColor = BatteryHealthMetrics.panelBackground(for: self)
        layer?.borderColor = BatteryHealthMetrics.panelBorder(for: self)

        titleLabel.font = BatteryHealthMetrics.titleFont
        titleLabel.textColor = BatteryHealthMetrics.primaryTextColor

        configureButton(refreshButton, action: #selector(handleRefresh))
        refreshButton.imagePosition = .imageOnly
        refreshButton.image = NSImage(
            systemSymbolName: "arrow.clockwise",
            accessibilityDescription: "Refresh Battery Health"
        )?.withSymbolConfiguration(BatteryHealthMetrics.buttonSymbolConfig)
        refreshButton.contentTintColor = BatteryHealthMetrics.secondaryTextColor

        configureButton(closeButton, action: #selector(handleClose))
        closeButton.imagePosition = .imageOnly
        closeButton.image = NSImage(
            systemSymbolName: "xmark",
            accessibilityDescription: "Hide Battery Health"
        )?.withSymbolConfiguration(BatteryHealthMetrics.buttonSymbolConfig)
        closeButton.contentTintColor = BatteryHealthMetrics.secondaryTextColor

        heroTitleLabel.font = BatteryHealthMetrics.heroPercentFont
        heroTitleLabel.textColor = BatteryHealthMetrics.primaryTextColor

        heroSubtitleLabel.font = BatteryHealthMetrics.controlFont
        heroSubtitleLabel.textColor = BatteryHealthMetrics.secondaryTextColor
        heroSubtitleLabel.alignment = .right

        progressTrack.wantsLayer = true
        progressTrack.layer?.cornerRadius = BatteryHealthMetrics.progressCornerRadius
        progressTrack.layer?.backgroundColor = BatteryHealthMetrics.progressTrackColor

        progressFill.wantsLayer = true
        progressFill.layer?.cornerRadius = BatteryHealthMetrics.progressCornerRadius
        progressFill.layer?.backgroundColor = BatteryHealthMetrics.normalHealthCGColor
        progressTrack.addSubview(progressFill)

        alertBanner.wantsLayer = true
        alertBanner.layer?.cornerRadius = BatteryHealthMetrics.bannerCornerRadius
        alertBanner.layer?.backgroundColor = BatteryHealthMetrics.alertBannerBackground
        alertBanner.isHidden = true

        alertBannerLabel.font = BatteryHealthMetrics.selectedControlFont
        alertBannerLabel.textColor = BatteryHealthMetrics.fairHealthColor
        alertBannerLabel.alignment = .center
        alertBanner.addSubview(alertBannerLabel)

        targetTitleLabel.font = BatteryHealthMetrics.metaFont
        targetTitleLabel.textColor = BatteryHealthMetrics.secondaryTextColor

        addSubview(titleLabel)
        addSubview(refreshButton)
        addSubview(closeButton)
        addSubview(heroTitleLabel)
        addSubview(heroSubtitleLabel)
        addSubview(progressTrack)
        addSubview(healthTile)
        addSubview(cyclesTile)
        addSubview(powerTile)
        addSubview(tempTile)
        addSubview(timeTile)
        addSubview(capacityTile)
        addSubview(alertBanner)
        addSubview(targetTitleLabel)

        for (index, target) in BatteryChargeTarget.allCases.enumerated() {
            let btn = NSButton()
            configureButton(btn, action: #selector(handleTarget(_:)))
            btn.tag = index
            applyButtonStyle(btn, title: target.title, selected: target == .off)
            addSubview(btn)
            targetButtons.append((target: target, button: btn))
        }

        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: BatteryHealthSnapshot) {
        let r = snapshot.reading
        heroTitleLabel.stringValue = snapshot.heroTitle
        heroSubtitleLabel.stringValue = snapshot.heroSubtitle

        fillFraction =
            r.hasBattery
            ? CGFloat(r.currentPercent) / CGFloat(BatteryHealthMetrics.maxPercent)
            : 0
        progressFill.layer?.backgroundColor = Self.healthCGColor(for: snapshot.condition)

        let healthText: String
        if let pct = r.maxCapacityPercent {
            healthText = "\(pct)% \u{00B7} \(snapshot.condition.title)"
        } else {
            healthText = snapshot.condition.title
        }
        healthTile.setValue(healthText, color: Self.healthColor(for: snapshot.condition))
        cyclesTile.setValue(r.cycleCount.map(String.init) ?? "--")
        powerTile.setValue(BatteryHealthModel.formatWatts(r.watts))
        tempTile.setValue(BatteryHealthModel.formatCelsius(r.temperatureCelsius))
        timeTile.setValue(BatteryHealthModel.formatMinutesRemaining(r.minutesRemaining))
        if let maxMah = r.maxCapacityMah, let designMah = r.designCapacityMah, designMah > 0 {
            capacityTile.setValue("\(maxMah)/\(designMah)")
        } else {
            capacityTile.setValue("--")
        }

        if let bannerText = snapshot.targetBannerText {
            alertBanner.isHidden = false
            alertBannerLabel.stringValue = bannerText
        } else {
            alertBanner.isHidden = true
        }

        for entry in targetButtons {
            applyButtonStyle(entry.button, title: entry.target.title, selected: snapshot.chargeTarget == entry.target)
        }
        layoutSubviews()
    }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private static func healthColor(for condition: BatteryHealthCondition) -> NSColor {
        switch condition {
        case .normal: BatteryHealthMetrics.normalHealthColor
        case .fair: BatteryHealthMetrics.fairHealthColor
        case .serviceRecommended: BatteryHealthMetrics.serviceHealthColor
        case .desktopNoBattery: BatteryHealthMetrics.secondaryTextColor
        }
    }

    private static func healthCGColor(for condition: BatteryHealthCondition) -> CGColor {
        switch condition {
        case .normal: BatteryHealthMetrics.normalHealthCGColor
        case .fair: BatteryHealthMetrics.fairHealthCGColor
        case .serviceRecommended: BatteryHealthMetrics.serviceHealthCGColor
        case .desktopNoBattery: BatteryHealthMetrics.accentCGColor
        }
    }

    private func configureButton(_ button: NSButton, action: Selector) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = BatteryHealthMetrics.buttonCornerRadius
        button.layer?.backgroundColor = BatteryHealthMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
    }

    private func applyButtonStyle(_ button: NSButton, title: String, selected: Bool) {
        button.layer?.backgroundColor =
            selected
            ? BatteryHealthMetrics.selectedBackground(for: self)
            : BatteryHealthMetrics.surfaceBackground(for: self)
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: selected ? BatteryHealthMetrics.selectedControlFont : BatteryHealthMetrics.controlFont,
                .foregroundColor: selected
                    ? BatteryHealthMetrics.accentTextColor
                    : BatteryHealthMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutSubviews() {
        let pad = BatteryHealthMetrics.padding
        let gap = BatteryHealthMetrics.itemGap
        let rowGap = BatteryHealthMetrics.rowGap
        let innerWidth = max(0, bounds.width - pad * BatteryHealthMetrics.halfDivisor)

        // Header: Title + Refresh + Close.
        let headerY = bounds.height - pad - BatteryHealthMetrics.headerHeight
        let closeX = bounds.width - pad - BatteryHealthMetrics.iconButtonWidth
        closeButton.frame = NSRect(
            x: closeX,
            y: headerY,
            width: BatteryHealthMetrics.iconButtonWidth,
            height: BatteryHealthMetrics.headerHeight
        )
        let refreshX = closeX - gap - BatteryHealthMetrics.iconButtonWidth
        refreshButton.frame = NSRect(
            x: refreshX,
            y: headerY,
            width: BatteryHealthMetrics.iconButtonWidth,
            height: BatteryHealthMetrics.headerHeight
        )
        titleLabel.sizeToFit()
        let titleY =
            headerY
            + ((BatteryHealthMetrics.headerHeight - titleLabel.frame.height) / BatteryHealthMetrics.halfDivisor)
            .rounded()
        titleLabel.frame = NSRect(
            x: pad,
            y: titleY,
            width: max(0, refreshX - gap - pad),
            height: titleLabel.frame.height
        )

        // Hero percentage + charging subtitle.
        let heroY = headerY - rowGap - BatteryHealthMetrics.heroHeight
        heroTitleLabel.sizeToFit()
        heroTitleLabel.frame = NSRect(
            x: pad,
            y: heroY,
            width: heroTitleLabel.frame.width,
            height: BatteryHealthMetrics.heroHeight
        )
        heroSubtitleLabel.sizeToFit()
        let subY =
            heroY
            + ((BatteryHealthMetrics.heroHeight - heroSubtitleLabel.frame.height) / BatteryHealthMetrics.halfDivisor)
            .rounded()
        let subX = heroTitleLabel.frame.maxX + gap
        heroSubtitleLabel.frame = NSRect(
            x: subX,
            y: subY,
            width: max(0, bounds.width - pad - subX),
            height: heroSubtitleLabel.frame.height
        )

        // Charge fill bar.
        let barY = heroY - gap - BatteryHealthMetrics.progressHeight
        progressTrack.frame = NSRect(x: pad, y: barY, width: innerWidth, height: BatteryHealthMetrics.progressHeight)
        let fillW = (innerWidth * min(max(fillFraction, 0), 1)).rounded()
        progressFill.frame = NSRect(x: 0, y: 0, width: fillW, height: BatteryHealthMetrics.progressHeight)

        // 2x3 Metric cards grid.
        let col3W =
            ((innerWidth - gap * BatteryHealthMetrics.twoGapCount) / BatteryHealthMetrics.threeColumnCount)
            .rounded(.down)
        let row1Y = barY - rowGap - BatteryHealthMetrics.gridCardHeight
        let topTiles = [healthTile, cyclesTile, powerTile]
        for (index, tile) in topTiles.enumerated() {
            tile.frame = NSRect(
                x: pad + CGFloat(index) * (col3W + gap),
                y: row1Y,
                width: col3W,
                height: BatteryHealthMetrics.gridCardHeight
            )
        }
        let row2Y = row1Y - gap - BatteryHealthMetrics.gridCardHeight
        let bottomTiles = [tempTile, timeTile, capacityTile]
        for (index, tile) in bottomTiles.enumerated() {
            tile.frame = NSRect(
                x: pad + CGFloat(index) * (col3W + gap),
                y: row2Y,
                width: col3W,
                height: BatteryHealthMetrics.gridCardHeight
            )
        }

        // Target Alert banner.
        let bannerY = row2Y - rowGap - BatteryHealthMetrics.bannerHeight
        alertBanner.frame = NSRect(x: pad, y: bannerY, width: innerWidth, height: BatteryHealthMetrics.bannerHeight)
        alertBannerLabel.sizeToFit()
        let bannerLblY =
            ((BatteryHealthMetrics.bannerHeight - alertBannerLabel.frame.height) / BatteryHealthMetrics.halfDivisor)
            .rounded()
        alertBannerLabel.frame = NSRect(
            x: gap,
            y: bannerLblY,
            width: max(0, innerWidth - gap * BatteryHealthMetrics.halfDivisor),
            height: alertBannerLabel.frame.height
        )

        // Charge Target selector at bottom.
        let buttonsY = pad
        let targetW =
            ((innerWidth - gap * BatteryHealthMetrics.fourGapCount) / BatteryHealthMetrics.fiveColumnCount)
            .rounded(.down)
        for (index, entry) in targetButtons.enumerated() {
            let x = pad + CGFloat(index) * (targetW + gap)
            entry.button.frame = NSRect(
                x: x,
                y: buttonsY,
                width: targetW,
                height: BatteryHealthMetrics.buttonHeight
            )
        }
        let targetLblY = buttonsY + BatteryHealthMetrics.buttonHeight + gap
        targetTitleLabel.frame = NSRect(
            x: pad,
            y: targetLblY,
            width: innerWidth,
            height: BatteryHealthMetrics.sectionLabelHeight
        )
    }

    @objc private func handleTarget(_ sender: NSButton) {
        let all = BatteryChargeTarget.allCases
        guard sender.tag >= 0, sender.tag < all.count else { return }
        onSelectTarget?(all[sender.tag])
    }

    @objc private func handleRefresh() { onRefresh?() }
    @objc private func handleClose() { onClose?() }
}
