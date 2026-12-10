import AppKit
import Foundation

/// Non-activating, draggable Space Black Matte horizontal strip `NSPanel` for Floating World Clock
/// & Team Timezone Scrubber HUD.
@MainActor
public final class WorldClockOverlayPanel: NSPanel {
    private let contentViewBox: WorldClockContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    /// Counts the times the panel decided to order itself front, so tests can prove that refresh ticks and
    /// scrubbing only re-render content and never cost a WindowServer reorder.
    public private(set) var orderFrontCount = 0
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedCityCount: Int {
        contentViewBox.renderedCityCount
    }

    public var isOverlapBadgeVisible: Bool {
        contentViewBox.isOverlapBadgeVisible
    }

    public var onScrubMinutes: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onScrubMinutes }
        set { contentViewBox.onScrubMinutes = newValue }
    }

    public var onResetScrub: (@MainActor () -> Void)? {
        get { contentViewBox.onResetScrub }
        set { contentViewBox.onResetScrub = newValue }
    }

    public var onToggle24Hour: (@MainActor () -> Void)? {
        get { contentViewBox.onToggle24Hour }
        set { contentViewBox.onToggle24Hour = newValue }
    }

    public var onCyclePreset: (@MainActor () -> Void)? {
        get { contentViewBox.onCyclePreset }
        set { contentViewBox.onCyclePreset = newValue }
    }

    public var onCopyTimes: (@MainActor () -> Void)? {
        get { contentViewBox.onCopyTimes }
        set { contentViewBox.onCopyTimes = newValue }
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
            width: WorldClockMetrics.panelWidth,
            height: WorldClockMetrics.panelHeight
        )
        self.contentViewBox = WorldClockContentView(frame: NSRect(origin: .zero, size: initialRect.size))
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
        setAccessibilityIdentifier("flash.worldclock.panel")
        setAccessibilityLabel("World Clock Strip")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: WorldClockSnapshot) {
        contentViewBox.render(snapshot: snapshot)
        if !hasPositioned {
            setFrame(WorldClockModel.topCenterFrame(in: screenFrameProvider()), display: false)
            hasPositioned = true
        }
        if !isShown {
            orderFrontCount += 1
            if ordersOnScreen {
                orderFrontRegardless()
            }
        }
        isShown = true
    }

    public func hide() {
        guard isShown else { return }
        if ordersOnScreen {
            orderOut(nil)
        }
        isShown = false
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
                width: WorldClockMetrics.fallbackScreenWidth,
                height: WorldClockMetrics.fallbackScreenHeight
            )
    }
}

/// One city clock card showing airport/city code, working-hours dot, monospaced time, day-delta badge,
/// city name, and UTC offset.
@MainActor
private final class WorldClockCityCardView: NSView {
    private let codeLabel = NSTextField(labelWithString: "")
    private let statusDot = NSView()
    private let timeLabel = NSTextField(labelWithString: "")
    private let dayBadgeLabel = NSTextField(labelWithString: "")
    private let nameLabel = NSTextField(labelWithString: "")
    private let utcLabel = NSTextField(labelWithString: "")

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = WorldClockMetrics.cardCornerRadius
        layer?.borderWidth = WorldClockMetrics.borderWidth
        layer?.backgroundColor = WorldClockMetrics.cardBackground(for: self)
        layer?.borderColor = WorldClockMetrics.panelBorder(for: self)

        codeLabel.font = WorldClockMetrics.cityCodeFont
        codeLabel.textColor = WorldClockMetrics.secondaryTextColor

        statusDot.wantsLayer = true
        statusDot.layer?.cornerRadius = WorldClockMetrics.dotRadius

        timeLabel.font = WorldClockMetrics.timeFont
        timeLabel.textColor = WorldClockMetrics.primaryTextColor

        dayBadgeLabel.font = WorldClockMetrics.badgeFont
        dayBadgeLabel.textColor = WorldClockMetrics.accentTextColor
        dayBadgeLabel.alignment = .right

        nameLabel.font = WorldClockMetrics.metaFont
        nameLabel.textColor = WorldClockMetrics.tertiaryTextColor
        nameLabel.lineBreakMode = .byTruncatingTail

        utcLabel.font = WorldClockMetrics.metaFont
        utcLabel.textColor = WorldClockMetrics.secondaryTextColor
        utcLabel.alignment = .right

        addSubview(codeLabel)
        addSubview(statusDot)
        addSubview(timeLabel)
        addSubview(dayBadgeLabel)
        addSubview(nameLabel)
        addSubview(utcLabel)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(_ state: WorldClockCityState) {
        codeLabel.stringValue = state.city.code
        statusDot.layer?.backgroundColor =
            state.isWorkingHours
            ? WorldClockMetrics.workingDotColor
            : WorldClockMetrics.offHoursDotColor
        timeLabel.stringValue = state.formattedTime
        dayBadgeLabel.stringValue = state.dayDeltaBadge
        dayBadgeLabel.isHidden = state.dayDeltaBadge.isEmpty
        nameLabel.stringValue = state.city.cityName
        utcLabel.stringValue = state.utcOffsetLabel
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let padX = WorldClockMetrics.cardPadX
        let padY = WorldClockMetrics.cardPadY
        let gap = WorldClockMetrics.cardInnerGap
        let innerW = max(0, bounds.width - padX * WorldClockMetrics.halfDivisor)

        // Top row: city code on left, working-hours dot on right.
        let topY = bounds.height - padY - WorldClockMetrics.cardTopRowHeight
        let dotD = WorldClockMetrics.dotSize
        let dotY =
            topY + ((WorldClockMetrics.cardTopRowHeight - dotD) / WorldClockMetrics.halfDivisor).rounded()
        statusDot.frame = NSRect(x: bounds.width - padX - dotD, y: dotY, width: dotD, height: dotD)
        codeLabel.frame = NSRect(
            x: padX,
            y: topY,
            width: max(0, innerW - dotD - gap),
            height: WorldClockMetrics.cardTopRowHeight
        )

        // Middle row: monospaced time on left, optional +1d/-1d badge on right.
        let timeY = topY - gap - WorldClockMetrics.cardTimeRowHeight
        dayBadgeLabel.sizeToFit()
        let badgeW = dayBadgeLabel.isHidden ? 0 : dayBadgeLabel.frame.width
        let timeW = max(0, innerW - (badgeW > 0 ? badgeW + gap : 0))
        timeLabel.frame = NSRect(
            x: padX,
            y: timeY,
            width: timeW,
            height: WorldClockMetrics.cardTimeRowHeight
        )
        dayBadgeLabel.frame = NSRect(
            x: bounds.width - padX - badgeW,
            y: timeY + gap,
            width: badgeW,
            height: WorldClockMetrics.cardTopRowHeight
        )

        // Bottom row: city name on left, UTC offset on right.
        utcLabel.sizeToFit()
        let utcW = utcLabel.frame.width
        let nameW = max(0, innerW - utcW - gap)
        nameLabel.frame = NSRect(
            x: padX,
            y: padY,
            width: nameW,
            height: WorldClockMetrics.cardBottomRowHeight
        )
        utcLabel.frame = NSRect(
            x: bounds.width - padX - utcW,
            y: padY,
            width: utcW,
            height: WorldClockMetrics.cardBottomRowHeight
        )
    }
}

/// Space Black Matte horizontal strip view hosting header, equal-width city tiles, and meeting scrubber bar.
@MainActor
private final class WorldClockContentView: NSView {
    private let titleLabel = NSTextField(labelWithString: "World Clock")
    private let overlapBadge = NSView()
    private let overlapBadgeLabel = NSTextField(labelWithString: "All Working")
    private let closeButton = NSButton()
    private var cityCards: [WorldClockCityCardView] = []
    private let scrubSlider = NSSlider()
    private let scrubLabel = NSTextField(labelWithString: "Now")
    private let nowButton = NSButton()
    private let formatButton = NSButton()
    private let presetButton = NSButton()
    private let copyButton = NSButton()

    var onScrubMinutes: (@MainActor (Int) -> Void)?
    var onResetScrub: (@MainActor () -> Void)?
    var onToggle24Hour: (@MainActor () -> Void)?
    var onCyclePreset: (@MainActor () -> Void)?
    var onCopyTimes: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedCityCount: Int {
        cityCards.count
    }

    var isOverlapBadgeVisible: Bool {
        !overlapBadge.isHidden
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = WorldClockMetrics.panelCornerRadius
        layer?.borderWidth = WorldClockMetrics.borderWidth
        layer?.backgroundColor = WorldClockMetrics.panelBackground(for: self)
        layer?.borderColor = WorldClockMetrics.panelBorder(for: self)

        titleLabel.font = WorldClockMetrics.titleFont
        titleLabel.textColor = WorldClockMetrics.primaryTextColor

        overlapBadge.wantsLayer = true
        overlapBadge.layer?.cornerRadius = WorldClockMetrics.badgeCornerRadius
        overlapBadge.layer?.backgroundColor = WorldClockMetrics.overlapBadgeBackground
        overlapBadge.isHidden = true

        overlapBadgeLabel.font = WorldClockMetrics.badgeFont
        overlapBadgeLabel.textColor = WorldClockMetrics.overlapTextColor
        overlapBadgeLabel.alignment = .center
        overlapBadge.addSubview(overlapBadgeLabel)

        configureButton(closeButton, action: #selector(handleClose))
        closeButton.imagePosition = .imageOnly
        closeButton.image = NSImage(
            systemSymbolName: "xmark",
            accessibilityDescription: "Hide World Clock Strip"
        )?.withSymbolConfiguration(WorldClockMetrics.buttonSymbolConfig)
        closeButton.contentTintColor = WorldClockMetrics.secondaryTextColor

        scrubSlider.minValue = Double(WorldClockMetrics.minScrubMinutes)
        scrubSlider.maxValue = Double(WorldClockMetrics.maxScrubMinutes)
        scrubSlider.numberOfTickMarks = WorldClockMetrics.sliderTickCount
        scrubSlider.isContinuous = true
        scrubSlider.target = self
        scrubSlider.action = #selector(handleScrub(_:))

        scrubLabel.font = WorldClockMetrics.metaFont
        scrubLabel.textColor = WorldClockMetrics.accentTextColor
        scrubLabel.alignment = .center

        configureButton(nowButton, action: #selector(handleResetScrub))
        applyButtonTitle(nowButton, title: "Now")

        configureButton(formatButton, action: #selector(handleToggle24Hour))
        applyButtonTitle(formatButton, title: "24h")

        configureButton(presetButton, action: #selector(handleCyclePreset))
        applyButtonTitle(presetButton, title: WorldClockPreset.globalRemote.title)

        configureButton(copyButton, action: #selector(handleCopyTimes))
        applyButtonTitle(copyButton, title: "Copy Times")

        addSubview(titleLabel)
        addSubview(overlapBadge)
        addSubview(closeButton)
        addSubview(scrubSlider)
        addSubview(scrubLabel)
        addSubview(nowButton)
        addSubview(formatButton)
        addSubview(presetButton)
        addSubview(copyButton)

        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: WorldClockSnapshot) {
        overlapBadge.isHidden = !snapshot.allInWorkingHours
        scrubSlider.integerValue = snapshot.scrubOffsetMinutes
        scrubLabel.stringValue = snapshot.scrubLabel
        applyButtonTitle(formatButton, title: snapshot.is24Hour ? "24h" : "12h")
        applyButtonTitle(presetButton, title: snapshot.preset.title)

        syncCardCount(snapshot.cities.count)
        for (card, state) in zip(cityCards, snapshot.cities) {
            card.render(state)
        }
        layoutSubviews()
    }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private func syncCardCount(_ count: Int) {
        let clamped = min(max(count, 0), WorldClockMetrics.maxCities)
        while cityCards.count < clamped {
            let card = WorldClockCityCardView(frame: .zero)
            addSubview(card)
            cityCards.append(card)
        }
        while cityCards.count > clamped {
            cityCards.removeLast().removeFromSuperview()
        }
    }

    private func configureButton(_ button: NSButton, action: Selector) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = WorldClockMetrics.buttonCornerRadius
        button.layer?.backgroundColor = WorldClockMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
    }

    private func applyButtonTitle(_ button: NSButton, title: String) {
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: WorldClockMetrics.controlFont,
                .foregroundColor: WorldClockMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutSubviews() {
        let pad = WorldClockMetrics.padding
        let gap = WorldClockMetrics.itemGap
        let innerWidth = bounds.width - pad * WorldClockMetrics.halfDivisor

        // Top header row: Title + optional "All Working" pill + Close button.
        let headerY = bounds.height - pad - WorldClockMetrics.headerHeight
        let closeX = bounds.width - pad - WorldClockMetrics.iconButtonWidth
        closeButton.frame = NSRect(
            x: closeX,
            y: headerY,
            width: WorldClockMetrics.iconButtonWidth,
            height: WorldClockMetrics.headerHeight
        )
        titleLabel.sizeToFit()
        let titleY =
            headerY
            + ((WorldClockMetrics.headerHeight - titleLabel.frame.height) / WorldClockMetrics.halfDivisor).rounded()
        titleLabel.frame = NSRect(
            x: pad,
            y: titleY,
            width: titleLabel.frame.width,
            height: titleLabel.frame.height
        )
        let badgeY =
            headerY
            + ((WorldClockMetrics.headerHeight - WorldClockMetrics.overlapBadgeHeight) / WorldClockMetrics.halfDivisor)
            .rounded()
        overlapBadge.frame = NSRect(
            x: titleLabel.frame.maxX + gap,
            y: badgeY,
            width: WorldClockMetrics.overlapBadgeWidth,
            height: WorldClockMetrics.overlapBadgeHeight
        )
        overlapBadgeLabel.sizeToFit()
        let badgeLabelY =
            ((WorldClockMetrics.overlapBadgeHeight - overlapBadgeLabel.frame.height) / WorldClockMetrics.halfDivisor)
            .rounded()
        overlapBadgeLabel.frame = NSRect(
            x: 0,
            y: badgeLabelY,
            width: WorldClockMetrics.overlapBadgeWidth,
            height: overlapBadgeLabel.frame.height
        )

        // Middle city cards row.
        let cardsY = headerY - WorldClockMetrics.rowGap - WorldClockMetrics.cardsHeight
        if !cityCards.isEmpty {
            let totalGaps = WorldClockMetrics.cardGap * CGFloat(cityCards.count - 1)
            let cardW = ((innerWidth - totalGaps) / CGFloat(cityCards.count)).rounded(.down)
            for (index, card) in cityCards.enumerated() {
                let x = pad + CGFloat(index) * (cardW + WorldClockMetrics.cardGap)
                card.frame = NSRect(x: x, y: cardsY, width: cardW, height: WorldClockMetrics.cardsHeight)
            }
        }

        // Bottom scrubber bar: Slider + Scrub Label + Now + 24h/12h + Preset + Copy Times.
        let controlsY = pad
        let btnH = WorldClockMetrics.buttonHeight
        let copyX = bounds.width - pad - WorldClockMetrics.copyButtonWidth
        copyButton.frame = NSRect(
            x: copyX,
            y: controlsY,
            width: WorldClockMetrics.copyButtonWidth,
            height: btnH
        )
        let presetX = copyX - gap - WorldClockMetrics.presetButtonWidth
        presetButton.frame = NSRect(
            x: presetX,
            y: controlsY,
            width: WorldClockMetrics.presetButtonWidth,
            height: btnH
        )
        let formatX = presetX - gap - WorldClockMetrics.formatButtonWidth
        formatButton.frame = NSRect(
            x: formatX,
            y: controlsY,
            width: WorldClockMetrics.formatButtonWidth,
            height: btnH
        )
        let nowX = formatX - gap - WorldClockMetrics.nowButtonWidth
        nowButton.frame = NSRect(
            x: nowX,
            y: controlsY,
            width: WorldClockMetrics.nowButtonWidth,
            height: btnH
        )
        let labelX = nowX - gap - WorldClockMetrics.scrubLabelWidth
        scrubLabel.sizeToFit()
        let scrubLabelY =
            controlsY + ((btnH - scrubLabel.frame.height) / WorldClockMetrics.halfDivisor).rounded()
        scrubLabel.frame = NSRect(
            x: labelX,
            y: scrubLabelY,
            width: WorldClockMetrics.scrubLabelWidth,
            height: scrubLabel.frame.height
        )
        let fixedWidth =
            WorldClockMetrics.scrubLabelWidth
            + WorldClockMetrics.nowButtonWidth
            + WorldClockMetrics.formatButtonWidth
            + WorldClockMetrics.presetButtonWidth
            + WorldClockMetrics.copyButtonWidth
            + gap * WorldClockMetrics.controlGapCount
        let sliderW = max(WorldClockMetrics.minSliderWidth, innerWidth - fixedWidth)
        scrubSlider.frame = NSRect(
            x: pad,
            y: controlsY,
            width: sliderW,
            height: WorldClockMetrics.controlsHeight
        )
    }

    @objc private func handleScrub(_ sender: NSSlider) {
        onScrubMinutes?(sender.integerValue)
    }

    @objc private func handleResetScrub() { onResetScrub?() }
    @objc private func handleToggle24Hour() { onToggle24Hour?() }
    @objc private func handleCyclePreset() { onCyclePreset?() }
    @objc private func handleCopyTimes() { onCopyTimes?() }
    @objc private func handleClose() { onClose?() }
}

/// Live driver owning lazy `WorldClockOverlayPanel` and an active-only refresh `Timer`.
/// Creates the panel on first show and keeps it ordered out while hidden, so a strip the user dragged
/// comes back where they left it; holds `refreshTimer == nil` and zero CPU while hidden.
@MainActor
public final class LiveWorldClockDriver: WorldClockDriver {
    public private(set) var panel: WorldClockOverlayPanel?
    private var refreshTimer: Timer?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let startsTimer: Bool

    public var onScrubMinutes: (@MainActor (Int) -> Void)?
    public var onResetScrub: (@MainActor () -> Void)?
    public var onToggle24Hour: (@MainActor () -> Void)?
    public var onCyclePreset: (@MainActor () -> Void)?
    public var onCopyTimes: (@MainActor () -> Void)?
    public var onRefreshTick: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public var hasRefreshTimer: Bool {
        refreshTimer != nil
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        startsTimer: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.startsTimer = startsTimer
    }

    public func showOrUpdate(snapshot: WorldClockSnapshot) {
        if snapshot.isShown {
            ensurePanel().showOrUpdate(snapshot: snapshot)
            startRefreshTimerIfNeeded()
        } else {
            hide()
        }
    }

    public func hide() {
        stopRefreshTimer()
        panel?.hide()
    }

    public func tearDown() {
        stopRefreshTimer()
        panel?.tearDown()
        panel = nil
    }

    private func ensurePanel() -> WorldClockOverlayPanel {
        if let panel {
            return panel
        }
        let created = WorldClockOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onScrubMinutes = { [weak self] minutes in self?.onScrubMinutes?(minutes) }
        created.onResetScrub = { [weak self] in self?.onResetScrub?() }
        created.onToggle24Hour = { [weak self] in self?.onToggle24Hour?() }
        created.onCyclePreset = { [weak self] in self?.onCyclePreset?() }
        created.onCopyTimes = { [weak self] in self?.onCopyTimes?() }
        created.onClose = { [weak self] in self?.onClose?() }
        panel = created
        return created
    }

    private func startRefreshTimerIfNeeded() {
        guard startsTimer, refreshTimer == nil else { return }
        refreshTimer = Timer.scheduledTimer(
            withTimeInterval: WorldClockMetrics.refreshIntervalSeconds,
            repeats: true
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.onRefreshTick?()
            }
        }
    }

    private func stopRefreshTimer() {
        refreshTimer?.invalidate()
        refreshTimer = nil
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites without windows.
@MainActor
public final class RecordingWorldClockDriver: WorldClockDriver {
    public private(set) var isShown = false
    public private(set) var hasRefreshTimer = false
    public private(set) var updateCount = 0
    public private(set) var hideCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var lastSnapshot: WorldClockSnapshot?

    public var onScrubMinutes: (@MainActor (Int) -> Void)?
    public var onResetScrub: (@MainActor () -> Void)?
    public var onToggle24Hour: (@MainActor () -> Void)?
    public var onCyclePreset: (@MainActor () -> Void)?
    public var onCopyTimes: (@MainActor () -> Void)?
    public var onRefreshTick: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init() {}

    public func showOrUpdate(snapshot: WorldClockSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        isShown = snapshot.isShown
        hasRefreshTimer = snapshot.isShown
    }

    public func hide() {
        isShown = false
        hasRefreshTimer = false
        hideCount += 1
    }

    public func tearDown() {
        isShown = false
        hasRefreshTimer = false
        tearDownCount += 1
    }
}
