import AppKit
import Foundation

/// Centered Space Black Matte `NSPanel` for the External & Per-Display Monitor Brightness HUD.
/// Created lazily on show and destroyed on hide so hidden state keeps zero HUD panels and zero timers.
@MainActor
public final class MonitorBrightnessOverlayPanel: NSPanel {
    private let contentViewBox: MonitorBrightnessContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedRowCount: Int {
        contentViewBox.renderedRowCount
    }

    internal var rowIdentities: [ObjectIdentifier] {
        contentViewBox.rowIdentities
    }

    public var onSelectIndex: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onSelectIndex }
        set { contentViewBox.onSelectIndex = newValue }
    }

    public var onSetBrightness: (@MainActor (UInt32, Int) -> Void)? {
        get { contentViewBox.onSetBrightness }
        set { contentViewBox.onSetBrightness = newValue }
    }

    public var onStepBrightness: (@MainActor (Int) -> Void)?
    public var onMoveSelection: (@MainActor (Bool) -> Void)?

    public var onApplyPreset: (@MainActor (MonitorBrightnessPreset) -> Void)? {
        get { contentViewBox.onApplyPreset }
        set { contentViewBox.onApplyPreset = newValue }
    }

    public var onToggleSync: (@MainActor () -> Void)? {
        get { contentViewBox.onToggleSync }
        set { contentViewBox.onToggleSync = newValue }
    }

    public var onResetAll: (@MainActor () -> Void)? {
        get { contentViewBox.onResetAll }
        set { contentViewBox.onResetAll = newValue }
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
            width: MonitorBrightnessMetrics.panelWidth,
            height: MonitorBrightnessMetrics.panelHeight
        )
        self.contentViewBox = MonitorBrightnessContentView(frame: initialRect)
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
        setAccessibilityIdentifier("flash.monitorbrightness.panel")
        setAccessibilityLabel("Monitor Brightness")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: MonitorBrightnessSnapshot) {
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
        switch event.keyCode {
        case MonitorBrightnessMetrics.escapeKeyCode:
            onClose?()
            return true
        case MonitorBrightnessMetrics.downArrowKeyCode:
            onMoveSelection?(true)
            return true
        case MonitorBrightnessMetrics.upArrowKeyCode:
            onMoveSelection?(false)
            return true
        case MonitorBrightnessMetrics.leftArrowKeyCode:
            let step =
                flags.contains(.shift)
                ? MonitorBrightnessMetrics.fineStepPercent
                : MonitorBrightnessMetrics.stepPercent
            onStepBrightness?(-step)
            return true
        case MonitorBrightnessMetrics.rightArrowKeyCode:
            let step =
                flags.contains(.shift)
                ? MonitorBrightnessMetrics.fineStepPercent
                : MonitorBrightnessMetrics.stepPercent
            onStepBrightness?(step)
            return true
        case MonitorBrightnessMetrics.syncKeyCode where flags.isEmpty:
            onToggleSync?()
            return true
        case MonitorBrightnessMetrics.resetKeyCode where flags.isEmpty:
            onResetAll?()
            return true
        default:
            return false
        }
    }

    public static func centeredFrame(in screenFrame: NSRect) -> NSRect {
        let width = MonitorBrightnessMetrics.panelWidth
        let height = MonitorBrightnessMetrics.panelHeight
        let x = screenFrame.minX + ((screenFrame.width - width) / MonitorBrightnessMetrics.halfDivisor).rounded()
        let y = screenFrame.minY + ((screenFrame.height - height) / MonitorBrightnessMetrics.halfDivisor).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    private static func defaultVisibleFrame() -> NSRect {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            return screen.visibleFrame
        }
        return NSRect(
            x: 0,
            y: 0,
            width: MonitorBrightnessMetrics.fallbackScreenWidth,
            height: MonitorBrightnessMetrics.fallbackScreenHeight
        )
    }
}

@MainActor
private final class MonitorBrightnessContentView: NSView {
    private let headerLabel = NSTextField(labelWithString: "Monitor Brightness")
    private let syncButton = NSButton()
    private let resetButton = NSButton()
    private let closeButton = NSButton()
    private var presetButtons: [(MonitorBrightnessPreset, NSButton)] = []
    private let scrollView = NSScrollView()
    private let rowsContainer = FlippedBrightnessListView()
    private let emptyLabel = NSTextField(labelWithString: "No displays detected")
    private let footerLabel = NSTextField(labelWithString: "")
    private var rowViews: [MonitorBrightnessRowView] = []
    private var isSynced = false

    var onSelectIndex: (@MainActor (Int) -> Void)?
    var onSetBrightness: (@MainActor (UInt32, Int) -> Void)?
    var onApplyPreset: (@MainActor (MonitorBrightnessPreset) -> Void)?
    var onToggleSync: (@MainActor () -> Void)?
    var onResetAll: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedRowCount: Int {
        rowViews.count
    }

    var rowIdentities: [ObjectIdentifier] {
        rowViews.map { ObjectIdentifier($0) }
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = MonitorBrightnessMetrics.panelCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = MonitorBrightnessMetrics.borderWidth

        configureHeader()
        configurePresets()
        configureList()
        configureFooter()
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    func render(snapshot: MonitorBrightnessSnapshot) {
        isSynced = snapshot.isSynced
        syncButton.title = snapshot.isSynced ? "Sync All: On" : "Sync All: Off"
        updateSyncButtonStyle()
        syncRows(snapshot: snapshot)

        if let status = snapshot.statusMessage, !status.isEmpty {
            footerLabel.stringValue = status
        } else {
            footerLabel.stringValue =
                "\u{2191}\u{2193} Display \u{00B7} \u{2190}\u{2192} Brightness \u{00B7} S Sync \u{00B7} R Reset 100% \u{00B7} Esc Close"
        }

        needsLayout = true
        layoutSubtreeIfNeeded()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    override func layout() {
        super.layout()
        let pad = MonitorBrightnessMetrics.panelPadding
        let gap = MonitorBrightnessMetrics.itemGap
        let contentW = max(0, bounds.width - pad * MonitorBrightnessMetrics.halfDivisor)

        let headerY = bounds.height - pad - MonitorBrightnessMetrics.headerHeight
        let half = MonitorBrightnessMetrics.halfDivisor
        var rightEdge = bounds.width - pad

        let closeSide = MonitorBrightnessMetrics.closeButtonSize
        rightEdge -= closeSide
        closeButton.frame = NSRect(
            x: rightEdge,
            y: headerY + ((MonitorBrightnessMetrics.headerHeight - closeSide) / half).rounded(),
            width: closeSide,
            height: closeSide
        )
        rightEdge -= gap

        let btnH = MonitorBrightnessMetrics.actionButtonHeight
        let btnY = headerY + ((MonitorBrightnessMetrics.headerHeight - btnH) / half).rounded()
        rightEdge -= MonitorBrightnessMetrics.resetButtonWidth
        resetButton.frame = NSRect(
            x: rightEdge,
            y: btnY,
            width: MonitorBrightnessMetrics.resetButtonWidth,
            height: btnH
        )
        rightEdge -= gap

        rightEdge -= MonitorBrightnessMetrics.syncButtonWidth
        syncButton.frame = NSRect(x: rightEdge, y: btnY, width: MonitorBrightnessMetrics.syncButtonWidth, height: btnH)

        headerLabel.frame = NSRect(
            x: pad,
            y: headerY,
            width: max(0, rightEdge - pad - gap),
            height: MonitorBrightnessMetrics.headerHeight
        )

        let presetY = headerY - MonitorBrightnessMetrics.sectionGap - MonitorBrightnessMetrics.presetBarHeight
        layoutPresets(x: pad, y: presetY, availableWidth: contentW)

        footerLabel.frame = NSRect(x: pad, y: pad, width: contentW, height: MonitorBrightnessMetrics.footerHeight)

        let listBottom = pad + MonitorBrightnessMetrics.footerHeight + MonitorBrightnessMetrics.sectionGap
        let listTop = presetY - MonitorBrightnessMetrics.sectionGap
        let listHeight = max(0, listTop - listBottom)
        scrollView.frame = NSRect(x: pad, y: listBottom, width: contentW, height: listHeight)
        let emptyY = listBottom + ((listHeight - MonitorBrightnessMetrics.titleHeight) / half).rounded()
        emptyLabel.frame = NSRect(x: pad, y: emptyY, width: contentW, height: MonitorBrightnessMetrics.titleHeight)

        layoutRows(in: contentW)
    }

    private func configureHeader() {
        headerLabel.font = MonitorBrightnessMetrics.headerFont
        headerLabel.textColor = MonitorBrightnessMetrics.primaryTextColor
        addSubview(headerLabel)

        syncButton.isBordered = false
        syncButton.wantsLayer = true
        syncButton.layer?.cornerRadius = MonitorBrightnessMetrics.actionButtonCornerRadius
        syncButton.font = MonitorBrightnessMetrics.buttonFont
        syncButton.title = "Sync All: Off"
        syncButton.target = self
        syncButton.action = #selector(handleSyncClick)
        addSubview(syncButton)

        resetButton.isBordered = false
        resetButton.wantsLayer = true
        resetButton.layer?.cornerRadius = MonitorBrightnessMetrics.actionButtonCornerRadius
        resetButton.font = MonitorBrightnessMetrics.buttonFont
        resetButton.title = "Reset 100%"
        resetButton.target = self
        resetButton.action = #selector(handleResetClick)
        addSubview(resetButton)

        closeButton.isBordered = false
        closeButton.wantsLayer = true
        closeButton.layer?.cornerRadius = MonitorBrightnessMetrics.actionButtonCornerRadius
        closeButton.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close")?
            .withSymbolConfiguration(MonitorBrightnessMetrics.closeSymbolConfig)
        closeButton.contentTintColor = MonitorBrightnessMetrics.secondaryTextColor
        closeButton.target = self
        closeButton.action = #selector(handleCloseClick)
        addSubview(closeButton)
    }

    private func configurePresets() {
        for preset in MonitorBrightnessPreset.allCases {
            let button = NSButton()
            button.isBordered = false
            button.wantsLayer = true
            button.layer?.cornerRadius = MonitorBrightnessMetrics.actionButtonCornerRadius
            button.font = MonitorBrightnessMetrics.buttonFont
            button.title = preset.title
            button.tag = preset.rawValue
            button.target = self
            button.action = #selector(handlePresetClick(_:))
            addSubview(button)
            presetButtons.append((preset, button))
        }
    }

    private func configureList() {
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = false
        scrollView.autohidesScrollers = true
        scrollView.documentView = rowsContainer
        addSubview(scrollView)

        emptyLabel.font = MonitorBrightnessMetrics.emptyStateFont
        emptyLabel.textColor = MonitorBrightnessMetrics.secondaryTextColor
        emptyLabel.alignment = .center
        emptyLabel.isHidden = true
        addSubview(emptyLabel)
    }

    private func configureFooter() {
        footerLabel.font = MonitorBrightnessMetrics.footerFont
        footerLabel.textColor = MonitorBrightnessMetrics.tertiaryTextColor
        footerLabel.lineBreakMode = .byTruncatingTail
        addSubview(footerLabel)
    }

    private func applyColors() {
        layer?.backgroundColor = MonitorBrightnessMetrics.panelBackground(for: self)
        layer?.borderColor = MonitorBrightnessMetrics.panelBorder(for: self)
        let btnBg = MonitorBrightnessMetrics.buttonBackground(for: self)
        closeButton.layer?.backgroundColor = btnBg
        resetButton.layer?.backgroundColor = btnBg
        resetButton.contentTintColor = MonitorBrightnessMetrics.primaryTextColor
        updateSyncButtonStyle()
        for (_, button) in presetButtons {
            button.layer?.backgroundColor = btnBg
            button.contentTintColor = MonitorBrightnessMetrics.primaryTextColor
        }
    }

    private func updateSyncButtonStyle() {
        if isSynced {
            syncButton.layer?.backgroundColor = MonitorBrightnessMetrics.syncActiveBackground
            syncButton.contentTintColor = MonitorBrightnessMetrics.accentTextColor
        } else {
            syncButton.layer?.backgroundColor = MonitorBrightnessMetrics.buttonBackground(for: self)
            syncButton.contentTintColor = MonitorBrightnessMetrics.secondaryTextColor
        }
    }

    private func layoutPresets(x startX: CGFloat, y: CGFloat, availableWidth: CGFloat) {
        let count = presetButtons.count
        guard count > 0 else { return }
        let gap = MonitorBrightnessMetrics.itemGap
        let totalGaps = CGFloat(max(0, count - 1)) * gap
        let btnW = min(
            MonitorBrightnessMetrics.presetButtonWidth,
            max(0, ((availableWidth - totalGaps) / CGFloat(count)).rounded(.down))
        )
        let btnH = MonitorBrightnessMetrics.actionButtonHeight
        let half = MonitorBrightnessMetrics.halfDivisor
        let btnY = y + ((MonitorBrightnessMetrics.presetBarHeight - btnH) / half).rounded()
        var x = startX
        for (_, button) in presetButtons {
            button.frame = NSRect(x: x, y: btnY, width: btnW, height: btnH)
            x += btnW + gap
        }
    }

    private func syncRows(snapshot: MonitorBrightnessSnapshot) {
        if snapshot.displays.isEmpty {
            for view in rowViews {
                view.removeFromSuperview()
            }
            rowViews.removeAll(keepingCapacity: true)
            scrollView.isHidden = true
            emptyLabel.isHidden = false
            return
        }

        scrollView.isHidden = false
        emptyLabel.isHidden = true

        // Update existing row views in place when display identities match so an active NSSlider
        // drag is never destroyed on the first continuous slider tick.
        if rowViews.count == snapshot.displays.count,
            zip(rowViews, snapshot.displays).allSatisfy({ $0.displayID == $1.displayID })
        {
            for (idx, display) in snapshot.displays.enumerated() {
                let row = rowViews[idx]
                row.onSelect = { [weak self] in self?.onSelectIndex?(idx) }
                row.onSetBrightness = { [weak self] pct in self?.onSetBrightness?(display.displayID, pct) }
                row.update(display: display, isSelected: idx == snapshot.selectedIndex)
            }
            return
        }

        for view in rowViews {
            view.removeFromSuperview()
        }
        rowViews.removeAll(keepingCapacity: true)

        for (idx, display) in snapshot.displays.enumerated() {
            let row = MonitorBrightnessRowView(display: display, isSelected: idx == snapshot.selectedIndex)
            row.onSelect = { [weak self] in self?.onSelectIndex?(idx) }
            row.onSetBrightness = { [weak self] pct in self?.onSetBrightness?(display.displayID, pct) }
            rowsContainer.addSubview(row)
            rowViews.append(row)
        }
    }

    private func layoutRows(in width: CGFloat) {
        guard !rowViews.isEmpty else {
            rowsContainer.frame = .zero
            return
        }
        let totalHeight =
            CGFloat(rowViews.count) * MonitorBrightnessMetrics.rowHeight
            + CGFloat(max(0, rowViews.count - 1)) * MonitorBrightnessMetrics.rowGap
        rowsContainer.frame = NSRect(x: 0, y: 0, width: width, height: totalHeight)
        for (idx, row) in rowViews.enumerated() {
            let y = CGFloat(idx) * (MonitorBrightnessMetrics.rowHeight + MonitorBrightnessMetrics.rowGap)
            row.frame = NSRect(x: 0, y: y, width: width, height: MonitorBrightnessMetrics.rowHeight)
        }
    }

    @objc private func handleSyncClick() { onToggleSync?() }
    @objc private func handleResetClick() { onResetAll?() }
    @objc private func handleCloseClick() { onClose?() }

    @objc private func handlePresetClick(_ sender: NSButton) {
        guard let preset = MonitorBrightnessPreset(rawValue: sender.tag) else { return }
        onApplyPreset?(preset)
    }
}

@MainActor
private final class FlippedBrightnessListView: NSView {
    override var isFlipped: Bool { true }
}

@MainActor
private final class MonitorBrightnessRowView: NSView {
    private var display: MonitorDisplayItem
    private var isSelected: Bool
    private let iconView = NSImageView()
    private let nameLabel = NSTextField(labelWithString: "")
    private let resolutionLabel = NSTextField(labelWithString: "")
    private let mainPill = NSTextField(labelWithString: "Main")
    private let kindPill = NSTextField(labelWithString: "")
    private let modePill = NSTextField(labelWithString: "")
    private let slider = NSSlider()
    private let percentLabel = NSTextField(labelWithString: "")

    var displayID: UInt32 { display.displayID }
    var onSelect: (@MainActor () -> Void)?
    var onSetBrightness: (@MainActor (Int) -> Void)?

    init(display: MonitorDisplayItem, isSelected: Bool) {
        self.display = display
        self.isSelected = isSelected
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = MonitorBrightnessMetrics.rowCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth =
            isSelected ? MonitorBrightnessMetrics.selectedBorderWidth : MonitorBrightnessMetrics.borderWidth

        configureHeader()
        configureSlider()
        applyColors()
    }

    func update(display: MonitorDisplayItem, isSelected: Bool) {
        let mainChanged = self.display.isMain != display.isMain
        self.display = display
        self.isSelected = isSelected
        layer?.borderWidth =
            isSelected ? MonitorBrightnessMetrics.selectedBorderWidth : MonitorBrightnessMetrics.borderWidth
        let symbol = display.isBuiltIn ? "laptopcomputer" : "display"
        iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: "Display")?
            .withSymbolConfiguration(MonitorBrightnessMetrics.iconSymbolConfig)
        iconView.contentTintColor =
            display.isMain ? MonitorBrightnessMetrics.accentTextColor : MonitorBrightnessMetrics.secondaryTextColor
        nameLabel.stringValue = display.displayName
        resolutionLabel.stringValue = "Display \(display.displayIndex) \u{00B7} \(display.resolutionLabel)"
        mainPill.isHidden = !display.isMain
        kindPill.stringValue = display.isBuiltIn ? "Built-in" : "External"
        modePill.stringValue = display.controlMode.badgeTitle
        if Int(slider.doubleValue.rounded()) != display.brightnessPercent {
            slider.doubleValue = Double(display.brightnessPercent)
        }
        percentLabel.stringValue = "\(display.brightnessPercent)%"
        applyColors()
        if mainChanged {
            needsLayout = true
        }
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
        onSelect?()
    }

    override func layout() {
        super.layout()
        let padX = MonitorBrightnessMetrics.rowPadX
        let padY = MonitorBrightnessMetrics.rowPadY
        let gap = MonitorBrightnessMetrics.itemGap

        let iconSide = MonitorBrightnessMetrics.iconSize
        iconView.frame = NSRect(x: padX, y: padY, width: iconSide, height: iconSide)

        var rightEdge = bounds.width - padX
        let pillH = MonitorBrightnessMetrics.pillHeight

        rightEdge -= MonitorBrightnessMetrics.modePillWidth
        modePill.frame = NSRect(x: rightEdge, y: padY, width: MonitorBrightnessMetrics.modePillWidth, height: pillH)
        rightEdge -= gap

        rightEdge -= MonitorBrightnessMetrics.kindPillWidth
        kindPill.frame = NSRect(x: rightEdge, y: padY, width: MonitorBrightnessMetrics.kindPillWidth, height: pillH)
        rightEdge -= gap

        if display.isMain {
            rightEdge -= MonitorBrightnessMetrics.mainPillWidth
            mainPill.frame = NSRect(x: rightEdge, y: padY, width: MonitorBrightnessMetrics.mainPillWidth, height: pillH)
            rightEdge -= gap
        }

        let titleX = padX + iconSide + gap
        let titleW = max(0, rightEdge - titleX - gap)
        nameLabel.frame = NSRect(x: titleX, y: padY, width: titleW, height: MonitorBrightnessMetrics.titleHeight)

        let resY = padY + MonitorBrightnessMetrics.titleHeight + MonitorBrightnessMetrics.smallGap
        resolutionLabel.frame = NSRect(
            x: titleX,
            y: resY,
            width: titleW,
            height: MonitorBrightnessMetrics.subtitleHeight
        )

        let bottomY = bounds.height - padY - MonitorBrightnessMetrics.sliderHeight
        let pctW = MonitorBrightnessMetrics.percentLabelWidth
        let pctX = bounds.width - padX - pctW
        percentLabel.frame = NSRect(
            x: pctX,
            y: bottomY,
            width: pctW,
            height: MonitorBrightnessMetrics.titleHeight
        )
        let sliderW = max(0, pctX - titleX - gap)
        slider.frame = NSRect(x: titleX, y: bottomY, width: sliderW, height: MonitorBrightnessMetrics.sliderHeight)
    }

    private func configureHeader() {
        let symbol = display.isBuiltIn ? "laptopcomputer" : "display"
        iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: "Display")?
            .withSymbolConfiguration(MonitorBrightnessMetrics.iconSymbolConfig)
        iconView.contentTintColor =
            display.isMain ? MonitorBrightnessMetrics.accentTextColor : MonitorBrightnessMetrics.secondaryTextColor
        addSubview(iconView)

        nameLabel.font = MonitorBrightnessMetrics.rowTitleFont
        nameLabel.textColor = MonitorBrightnessMetrics.primaryTextColor
        nameLabel.lineBreakMode = .byTruncatingTail
        nameLabel.stringValue = display.displayName
        addSubview(nameLabel)

        resolutionLabel.font = MonitorBrightnessMetrics.subtitleFont
        resolutionLabel.textColor = MonitorBrightnessMetrics.secondaryTextColor
        resolutionLabel.stringValue = "Display \(display.displayIndex) \u{00B7} \(display.resolutionLabel)"
        addSubview(resolutionLabel)

        for pill in [mainPill, kindPill, modePill] {
            pill.wantsLayer = true
            pill.layer?.cornerRadius = MonitorBrightnessMetrics.pillCornerRadius
            pill.layer?.masksToBounds = true
            pill.font = MonitorBrightnessMetrics.pillFont
            pill.alignment = .center
            addSubview(pill)
        }
        mainPill.isHidden = !display.isMain
        kindPill.stringValue = display.isBuiltIn ? "Built-in" : "External"
        modePill.stringValue = display.controlMode.badgeTitle
    }

    private func configureSlider() {
        slider.minValue = MonitorBrightnessMetrics.sliderMinValue
        slider.maxValue = MonitorBrightnessMetrics.sliderMaxValue
        slider.doubleValue = Double(display.brightnessPercent)
        slider.isContinuous = true
        slider.target = self
        slider.action = #selector(handleSliderChanged)
        addSubview(slider)

        percentLabel.font = MonitorBrightnessMetrics.percentFont
        percentLabel.textColor = MonitorBrightnessMetrics.primaryTextColor
        percentLabel.alignment = .right
        percentLabel.stringValue = "\(display.brightnessPercent)%"
        addSubview(percentLabel)
    }

    private func applyColors() {
        layer?.backgroundColor = MonitorBrightnessMetrics.rowBackground(selected: isSelected, for: self)
        layer?.borderColor = MonitorBrightnessMetrics.rowBorder(selected: isSelected, for: self)
        mainPill.layer?.backgroundColor = MonitorBrightnessMetrics.mainPillBackground
        mainPill.textColor = MonitorBrightnessMetrics.accentTextColor
        kindPill.layer?.backgroundColor = MonitorBrightnessMetrics.buttonBackground(for: self)
        kindPill.textColor = MonitorBrightnessMetrics.secondaryTextColor

        if display.controlMode == .hardware {
            modePill.layer?.backgroundColor = MonitorBrightnessMetrics.hardwarePillBackground
            modePill.textColor = MonitorBrightnessMetrics.hardwareTextColor
        } else {
            modePill.layer?.backgroundColor = MonitorBrightnessMetrics.dimmerPillBackground
            modePill.textColor = MonitorBrightnessMetrics.dimmerTextColor
        }
    }

    @objc private func handleSliderChanged() {
        onSetBrightness?(Int(slider.doubleValue.rounded()))
    }
}
