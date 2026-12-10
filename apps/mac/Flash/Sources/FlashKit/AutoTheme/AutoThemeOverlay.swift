import AppKit
import Foundation

/// Draggable, non-activating Space Black Matte floating `NSPanel` for Auto Day/Night Theme
/// & Wallpaper Switcher HUD.
@MainActor
public final class AutoThemeOverlayPanel: NSPanel {
    private let contentViewBox: AutoThemeContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedScheduleText: String {
        contentViewBox.renderedScheduleText
    }

    public var renderedBadgeText: String {
        contentViewBox.renderedBadgeText
    }

    public var onSelectMode: (@MainActor (AutoThemeScheduleMode) -> Void)? {
        get { contentViewBox.onSelectMode }
        set { contentViewBox.onSelectMode = newValue }
    }

    public var onCycleCity: (@MainActor () -> Void)? {
        get { contentViewBox.onCycleCity }
        set { contentViewBox.onCycleCity = newValue }
    }

    public var onPickWallpaper: (@MainActor (AutoThemeAppearance) -> Void)? {
        get { contentViewBox.onPickWallpaper }
        set { contentViewBox.onPickWallpaper = newValue }
    }

    public var onClearWallpaper: (@MainActor (AutoThemeAppearance) -> Void)? {
        get { contentViewBox.onClearWallpaper }
        set { contentViewBox.onClearWallpaper = newValue }
    }

    public var onApplyNow: (@MainActor (AutoThemeAppearance) -> Void)? {
        get { contentViewBox.onApplyNow }
        set { contentViewBox.onApplyNow = newValue }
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
            width: AutoThemeMetrics.panelWidth,
            height: AutoThemeMetrics.panelHeight
        )
        self.contentViewBox = AutoThemeContentView(frame: NSRect(origin: .zero, size: initialRect.size))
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
        setAccessibilityIdentifier("flash.autotheme.panel")
        setAccessibilityLabel("Auto Day/Night Theme Switcher")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: AutoThemeSnapshot) {
        contentViewBox.render(snapshot: snapshot)
        if !hasPositioned {
            setFrame(AutoThemeModel.topRightFrame(in: screenFrameProvider()), display: false)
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
                width: AutoThemeMetrics.fallbackScreenWidth,
                height: AutoThemeMetrics.fallbackScreenHeight
            )
    }
}

/// Space Black Matte control view hosting day/night indicator, solar timeline, mode/city pickers,
/// wallpaper slots, and manual apply buttons.
@MainActor
private final class AutoThemeContentView: NSView {
    private let titleLabel = NSTextField(labelWithString: "Auto Theme")
    private let statusBadge = NSView()
    private let statusBadgeLabel = NSTextField(labelWithString: "Daytime")
    private let closeButton = NSButton()
    private let scheduleLabel = NSTextField(labelWithString: "")
    private let nextLabel = NSTextField(labelWithString: "")
    private let timelineTrack = NSView()
    private let timelineDaySpan = NSView()
    private var modeButtons: [(mode: AutoThemeScheduleMode, button: NSButton)] = []
    private let cityButton = NSButton()
    private let lightWallpaperButton = NSButton()
    private let lightClearButton = NSButton()
    private let darkWallpaperButton = NSButton()
    private let darkClearButton = NSButton()
    private let applyLightButton = NSButton()
    private let applyDarkButton = NSButton()

    private var lightStartFraction: CGFloat = 0
    private var darkStartFraction: CGFloat = 0

    var onSelectMode: (@MainActor (AutoThemeScheduleMode) -> Void)?
    var onCycleCity: (@MainActor () -> Void)?
    var onPickWallpaper: (@MainActor (AutoThemeAppearance) -> Void)?
    var onClearWallpaper: (@MainActor (AutoThemeAppearance) -> Void)?
    var onApplyNow: (@MainActor (AutoThemeAppearance) -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedScheduleText: String { scheduleLabel.stringValue }
    var renderedBadgeText: String { statusBadgeLabel.stringValue }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = AutoThemeMetrics.panelCornerRadius
        layer?.borderWidth = AutoThemeMetrics.borderWidth
        layer?.backgroundColor = AutoThemeMetrics.panelBackground(for: self)
        layer?.borderColor = AutoThemeMetrics.panelBorder(for: self)

        titleLabel.font = AutoThemeMetrics.titleFont
        titleLabel.textColor = AutoThemeMetrics.primaryTextColor

        statusBadge.wantsLayer = true
        statusBadge.layer?.cornerRadius = AutoThemeMetrics.badgeCornerRadius
        statusBadgeLabel.font = AutoThemeMetrics.badgeFont
        statusBadgeLabel.alignment = .center
        statusBadge.addSubview(statusBadgeLabel)

        configureButton(closeButton, action: #selector(handleClose))
        closeButton.imagePosition = .imageOnly
        closeButton.image = NSImage(
            systemSymbolName: "xmark",
            accessibilityDescription: "Hide Auto Theme"
        )?.withSymbolConfiguration(AutoThemeMetrics.buttonSymbolConfig)
        closeButton.contentTintColor = AutoThemeMetrics.secondaryTextColor

        scheduleLabel.font = AutoThemeMetrics.timeFont
        scheduleLabel.textColor = AutoThemeMetrics.primaryTextColor

        nextLabel.font = AutoThemeMetrics.timeFont
        nextLabel.textColor = AutoThemeMetrics.secondaryTextColor
        nextLabel.alignment = .right

        timelineTrack.wantsLayer = true
        timelineTrack.layer?.cornerRadius = AutoThemeMetrics.timelineCornerRadius
        timelineTrack.layer?.backgroundColor = AutoThemeMetrics.nightBadgeBackground

        timelineDaySpan.wantsLayer = true
        timelineDaySpan.layer?.cornerRadius = AutoThemeMetrics.timelineCornerRadius
        timelineDaySpan.layer?.backgroundColor = AutoThemeMetrics.dayBadgeBackground
        timelineTrack.addSubview(timelineDaySpan)

        addSubview(titleLabel)
        addSubview(statusBadge)
        addSubview(closeButton)
        addSubview(scheduleLabel)
        addSubview(nextLabel)
        addSubview(timelineTrack)

        for (index, mode) in AutoThemeScheduleMode.allCases.enumerated() {
            let btn = NSButton()
            configureButton(btn, action: #selector(handleMode(_:)))
            btn.tag = index
            applyButtonStyle(btn, title: mode.title, selected: false)
            addSubview(btn)
            modeButtons.append((mode: mode, button: btn))
        }

        configureButton(cityButton, action: #selector(handleCycleCity))
        configureButton(lightWallpaperButton, action: #selector(handlePickLight))
        configureButton(lightClearButton, action: #selector(handleClearLight))
        applyButtonStyle(lightClearButton, title: "Clear", selected: false)
        configureButton(darkWallpaperButton, action: #selector(handlePickDark))
        configureButton(darkClearButton, action: #selector(handleClearDark))
        applyButtonStyle(darkClearButton, title: "Clear", selected: false)
        configureButton(applyLightButton, action: #selector(handleApplyLight))
        applyButtonStyle(applyLightButton, title: "Apply Light Now", selected: false)
        configureButton(applyDarkButton, action: #selector(handleApplyDark))
        applyButtonStyle(applyDarkButton, title: "Apply Dark Now", selected: false)

        addSubview(cityButton)
        addSubview(lightWallpaperButton)
        addSubview(lightClearButton)
        addSubview(darkWallpaperButton)
        addSubview(darkClearButton)
        addSubview(applyLightButton)
        addSubview(applyDarkButton)

        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: AutoThemeSnapshot) {
        let isDay = snapshot.activeAppearance == .light
        statusBadge.layer?.backgroundColor =
            isDay ? AutoThemeMetrics.dayBadgeBackground : AutoThemeMetrics.nightBadgeBackground
        statusBadgeLabel.stringValue = snapshot.activeAppearance.badgeTitle
        statusBadgeLabel.textColor = isDay ? AutoThemeMetrics.dayTextColor : AutoThemeMetrics.nightTextColor

        scheduleLabel.stringValue = snapshot.scheduleText
        nextLabel.stringValue = snapshot.nextTransitionText

        let total = CGFloat(AutoThemeMetrics.minutesPerDay)
        lightStartFraction = CGFloat(snapshot.lightStartMinute) / total
        darkStartFraction = CGFloat(snapshot.darkStartMinute) / total

        for entry in modeButtons {
            let selected = snapshot.config.mode == entry.mode
            applyButtonStyle(entry.button, title: entry.mode.title, selected: selected)
        }
        applyButtonStyle(
            cityButton,
            title: "Solar City: \(snapshot.config.cityPreset.title) (Next)",
            selected: snapshot.config.mode == .solar
        )
        applyButtonStyle(
            lightWallpaperButton,
            title: snapshot.hasLightWallpaper ? "Light Wallpaper: Set (Change)" : "Light Wallpaper: Choose...",
            selected: snapshot.hasLightWallpaper
        )
        lightClearButton.isEnabled = snapshot.hasLightWallpaper
        applyButtonStyle(
            darkWallpaperButton,
            title: snapshot.hasDarkWallpaper ? "Dark Wallpaper: Set (Change)" : "Dark Wallpaper: Choose...",
            selected: snapshot.hasDarkWallpaper
        )
        darkClearButton.isEnabled = snapshot.hasDarkWallpaper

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
        button.layer?.cornerRadius = AutoThemeMetrics.buttonCornerRadius
        button.layer?.backgroundColor = AutoThemeMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
    }

    private func applyButtonStyle(_ button: NSButton, title: String, selected: Bool) {
        button.layer?.backgroundColor =
            selected
            ? AutoThemeMetrics.selectedBackground(for: self)
            : AutoThemeMetrics.surfaceBackground(for: self)
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: selected ? AutoThemeMetrics.selectedControlFont : AutoThemeMetrics.controlFont,
                .foregroundColor: selected ? AutoThemeMetrics.dayTextColor : AutoThemeMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutSubviews() {
        let pad = AutoThemeMetrics.padding
        let gap = AutoThemeMetrics.itemGap
        let rowGap = AutoThemeMetrics.rowGap
        let innerWidth = max(0, bounds.width - pad * AutoThemeMetrics.halfDivisor)

        // Header row: Title + Day/Night badge + Close.
        let headerY = bounds.height - pad - AutoThemeMetrics.headerHeight
        let closeX = bounds.width - pad - AutoThemeMetrics.iconButtonWidth
        closeButton.frame = NSRect(
            x: closeX,
            y: headerY,
            width: AutoThemeMetrics.iconButtonWidth,
            height: AutoThemeMetrics.headerHeight
        )
        titleLabel.sizeToFit()
        let titleY =
            headerY
            + ((AutoThemeMetrics.headerHeight - titleLabel.frame.height) / AutoThemeMetrics.halfDivisor).rounded()
        titleLabel.frame = NSRect(
            x: pad,
            y: titleY,
            width: titleLabel.frame.width,
            height: titleLabel.frame.height
        )
        let badgeY =
            headerY
            + ((AutoThemeMetrics.headerHeight - AutoThemeMetrics.badgeHeight) / AutoThemeMetrics.halfDivisor).rounded()
        statusBadge.frame = NSRect(
            x: titleLabel.frame.maxX + gap,
            y: badgeY,
            width: AutoThemeMetrics.badgeWidth,
            height: AutoThemeMetrics.badgeHeight
        )
        statusBadgeLabel.sizeToFit()
        let badgeLabelY =
            ((AutoThemeMetrics.badgeHeight - statusBadgeLabel.frame.height) / AutoThemeMetrics.halfDivisor).rounded()
        statusBadgeLabel.frame = NSRect(
            x: 0,
            y: badgeLabelY,
            width: AutoThemeMetrics.badgeWidth,
            height: statusBadgeLabel.frame.height
        )

        // Schedule times & next transition row.
        let infoY = headerY - rowGap - AutoThemeMetrics.statusRowHeight
        let halfW = ((innerWidth - gap) / AutoThemeMetrics.twoColumnCount).rounded(.down)
        scheduleLabel.frame = NSRect(x: pad, y: infoY, width: halfW + gap, height: AutoThemeMetrics.statusRowHeight)
        nextLabel.frame = NSRect(
            x: bounds.width - pad - halfW,
            y: infoY,
            width: halfW,
            height: AutoThemeMetrics.statusRowHeight
        )

        // 24h day/night timeline bar.
        let timelineY = infoY - gap - AutoThemeMetrics.timelineHeight
        timelineTrack.frame = NSRect(x: pad, y: timelineY, width: innerWidth, height: AutoThemeMetrics.timelineHeight)
        let startX = (innerWidth * lightStartFraction).rounded()
        let endX = (innerWidth * darkStartFraction).rounded()
        let spanX = min(startX, endX)
        let spanW = max(0, abs(endX - startX))
        timelineDaySpan.frame = NSRect(x: spanX, y: 0, width: spanW, height: AutoThemeMetrics.timelineHeight)

        // Mode buttons (Solar / Fixed / Off).
        let modeY = timelineY - rowGap - AutoThemeMetrics.buttonHeight
        let modeW =
            ((innerWidth - gap * AutoThemeMetrics.twoGapCount) / AutoThemeMetrics.threeColumnCount).rounded(.down)
        for (index, entry) in modeButtons.enumerated() {
            let x = pad + CGFloat(index) * (modeW + gap)
            entry.button.frame = NSRect(x: x, y: modeY, width: modeW, height: AutoThemeMetrics.buttonHeight)
        }

        // Solar city selector row.
        let cityY = modeY - rowGap - AutoThemeMetrics.buttonHeight
        cityButton.frame = NSRect(x: pad, y: cityY, width: innerWidth, height: AutoThemeMetrics.buttonHeight)

        // Light wallpaper picker row.
        let clearW = AutoThemeMetrics.clearButtonWidth
        let pickW = max(0, innerWidth - clearW - gap)
        let lightWallY = cityY - rowGap - AutoThemeMetrics.buttonHeight
        lightWallpaperButton.frame = NSRect(x: pad, y: lightWallY, width: pickW, height: AutoThemeMetrics.buttonHeight)
        lightClearButton.frame = NSRect(
            x: bounds.width - pad - clearW,
            y: lightWallY,
            width: clearW,
            height: AutoThemeMetrics.buttonHeight
        )

        // Dark wallpaper picker row.
        let darkWallY = lightWallY - gap - AutoThemeMetrics.buttonHeight
        darkWallpaperButton.frame = NSRect(x: pad, y: darkWallY, width: pickW, height: AutoThemeMetrics.buttonHeight)
        darkClearButton.frame = NSRect(
            x: bounds.width - pad - clearW,
            y: darkWallY,
            width: clearW,
            height: AutoThemeMetrics.buttonHeight
        )

        // Manual quick apply buttons at bottom.
        let applyY = pad
        let applyW = ((innerWidth - gap) / AutoThemeMetrics.twoColumnCount).rounded(.down)
        applyLightButton.frame = NSRect(x: pad, y: applyY, width: applyW, height: AutoThemeMetrics.buttonHeight)
        applyDarkButton.frame = NSRect(
            x: bounds.width - pad - applyW,
            y: applyY,
            width: applyW,
            height: AutoThemeMetrics.buttonHeight
        )
    }

    @objc private func handleMode(_ sender: NSButton) {
        let all = AutoThemeScheduleMode.allCases
        guard sender.tag >= 0, sender.tag < all.count else { return }
        onSelectMode?(all[sender.tag])
    }

    @objc private func handleCycleCity() { onCycleCity?() }
    @objc private func handlePickLight() { onPickWallpaper?(.light) }
    @objc private func handleClearLight() { onClearWallpaper?(.light) }
    @objc private func handlePickDark() { onPickWallpaper?(.dark) }
    @objc private func handleClearDark() { onClearWallpaper?(.dark) }
    @objc private func handleApplyLight() { onApplyNow?(.light) }
    @objc private func handleApplyDark() { onApplyNow?(.dark) }
    @objc private func handleClose() { onClose?() }
}
