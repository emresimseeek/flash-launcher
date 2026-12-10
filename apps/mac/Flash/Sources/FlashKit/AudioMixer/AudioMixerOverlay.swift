import AppKit
import Foundation

/// Centered Space Black Matte `NSPanel` for the Audio Device Mixer & Routing HUD.
/// Created lazily on show and destroyed on hide so hidden state keeps zero panels and zero timers.
@MainActor
public final class AudioMixerOverlayPanel: NSPanel {
    private let contentViewBox: AudioMixerContentView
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

    public var onSwitchTab: (@MainActor (AudioMixerTab) -> Void)? {
        get { contentViewBox.onSwitchTab }
        set { contentViewBox.onSwitchTab = newValue }
    }

    public var onSelectIndex: (@MainActor (Int) -> Void)? {
        get { contentViewBox.onSelectIndex }
        set { contentViewBox.onSelectIndex = newValue }
    }

    public var onSetDefault: (@MainActor (UInt32) -> Void)? {
        get { contentViewBox.onSetDefault }
        set { contentViewBox.onSetDefault = newValue }
    }

    public var onSetVolume: (@MainActor (UInt32, Int) -> Void)? {
        get { contentViewBox.onSetVolume }
        set { contentViewBox.onSetVolume = newValue }
    }

    public var onToggleMute: (@MainActor (UInt32) -> Void)? {
        get { contentViewBox.onToggleMute }
        set { contentViewBox.onToggleMute = newValue }
    }

    public var onApplyPreset: (@MainActor (AudioMixerVolumePreset) -> Void)? {
        get { contentViewBox.onApplyPreset }
        set { contentViewBox.onApplyPreset = newValue }
    }

    public var onStepVolume: (@MainActor (Int) -> Void)?
    public var onMoveSelection: (@MainActor (Bool) -> Void)?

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
            width: AudioMixerMetrics.panelWidth,
            height: AudioMixerMetrics.panelHeight
        )
        self.contentViewBox = AudioMixerContentView(frame: initialRect)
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
        setAccessibilityIdentifier("flash.audiomixer.panel")
        setAccessibilityLabel("Audio Device Mixer")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: AudioMixerSnapshot) {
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
        case AudioMixerMetrics.escapeKeyCode:
            onClose?()
            return true
        case AudioMixerMetrics.tabKeyCode:
            let nextTab = contentViewBox.activeTab.toggled
            onSwitchTab?(nextTab)
            return true
        case AudioMixerMetrics.downArrowKeyCode:
            onMoveSelection?(true)
            return true
        case AudioMixerMetrics.upArrowKeyCode:
            onMoveSelection?(false)
            return true
        case AudioMixerMetrics.leftArrowKeyCode:
            let step =
                flags.contains(.shift)
                ? AudioMixerMetrics.volumeFineStepPercent
                : AudioMixerMetrics.volumeStepPercent
            onStepVolume?(-step)
            return true
        case AudioMixerMetrics.rightArrowKeyCode:
            let step =
                flags.contains(.shift)
                ? AudioMixerMetrics.volumeFineStepPercent
                : AudioMixerMetrics.volumeStepPercent
            onStepVolume?(step)
            return true
        case AudioMixerMetrics.returnKeyCode, AudioMixerMetrics.enterKeyCode:
            if let id = contentViewBox.selectedDeviceID {
                onSetDefault?(id)
            }
            return true
        case AudioMixerMetrics.muteKeyCode where flags.isEmpty:
            if let id = contentViewBox.selectedDeviceID {
                onToggleMute?(id)
            }
            return true
        default:
            return false
        }
    }

    public static func centeredFrame(in screenFrame: NSRect) -> NSRect {
        let width = AudioMixerMetrics.panelWidth
        let height = AudioMixerMetrics.panelHeight
        let x = screenFrame.minX + ((screenFrame.width - width) / AudioMixerMetrics.halfDivisor).rounded()
        let y = screenFrame.minY + ((screenFrame.height - height) / AudioMixerMetrics.halfDivisor).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    private static func defaultVisibleFrame() -> NSRect {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            return screen.visibleFrame
        }
        return NSRect(
            x: 0,
            y: 0,
            width: AudioMixerMetrics.fallbackScreenWidth,
            height: AudioMixerMetrics.fallbackScreenHeight
        )
    }
}

@MainActor
private final class AudioMixerContentView: NSView {
    private let headerLabel = NSTextField(labelWithString: "Audio Device Mixer")
    private let closeButton = NSButton()
    private let tabTrack = NSView()
    private let outputsTabButton = NSButton()
    private let inputsTabButton = NSButton()
    private let presetTitleLabel = NSTextField(labelWithString: "Quick Level:")
    private var presetButtons: [(AudioMixerVolumePreset, NSButton)] = []
    private let scrollView = NSScrollView()
    private let rowsContainer = FlippedMixerListView()
    private let emptyLabel = NSTextField(labelWithString: "No audio devices available")
    private let footerLabel = NSTextField(labelWithString: "")
    private var rowViews: [AudioMixerRowView] = []
    private var latestSnapshot: AudioMixerSnapshot?

    var onSwitchTab: (@MainActor (AudioMixerTab) -> Void)?
    var onSelectIndex: (@MainActor (Int) -> Void)?
    var onSetDefault: (@MainActor (UInt32) -> Void)?
    var onSetVolume: (@MainActor (UInt32, Int) -> Void)?
    var onToggleMute: (@MainActor (UInt32) -> Void)?
    var onApplyPreset: (@MainActor (AudioMixerVolumePreset) -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedRowCount: Int {
        rowViews.count
    }

    var rowIdentities: [ObjectIdentifier] {
        rowViews.map { ObjectIdentifier($0) }
    }

    var activeTab: AudioMixerTab {
        latestSnapshot?.activeTab ?? .outputs
    }

    var selectedDeviceID: UInt32? {
        latestSnapshot?.selectedDevice?.deviceID
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = AudioMixerMetrics.panelCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = AudioMixerMetrics.borderWidth

        configureHeader()
        configureTabBar()
        configurePresetBar()
        configureList()
        configureFooter()
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    func render(snapshot: AudioMixerSnapshot) {
        latestSnapshot = snapshot
        outputsTabButton.title = "Outputs (\(snapshot.outputs.count))"
        inputsTabButton.title = "Inputs (\(snapshot.inputs.count))"
        updateTabStyles(activeTab: snapshot.activeTab)
        updatePresetButtons(selectedDevice: snapshot.selectedDevice)
        syncRows(snapshot: snapshot)

        if let status = snapshot.statusMessage, !status.isEmpty {
            footerLabel.stringValue = status
        } else {
            footerLabel.stringValue =
                "Tab Switch \u{00B7} \u{2191}\u{2193} Select \u{00B7} \u{2190}\u{2192} Volume \u{00B7} M Mute \u{00B7} Enter Default \u{00B7} Esc Close"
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
        let pad = AudioMixerMetrics.panelPadding
        let contentW = max(0, bounds.width - pad * AudioMixerMetrics.halfDivisor)

        let headerY = bounds.height - pad - AudioMixerMetrics.headerHeight
        let closeSide = AudioMixerMetrics.closeButtonSize
        closeButton.frame = NSRect(
            x: bounds.width - pad - closeSide,
            y: headerY + ((AudioMixerMetrics.headerHeight - closeSide) / AudioMixerMetrics.halfDivisor).rounded(),
            width: closeSide,
            height: closeSide
        )
        headerLabel.frame = NSRect(
            x: pad,
            y: headerY,
            width: max(0, closeButton.frame.minX - pad - AudioMixerMetrics.itemGap),
            height: AudioMixerMetrics.headerHeight
        )

        let tabY = headerY - AudioMixerMetrics.sectionGap - AudioMixerMetrics.tabBarHeight
        tabTrack.frame = NSRect(x: pad, y: tabY, width: contentW, height: AudioMixerMetrics.tabBarHeight)
        layoutTabs()

        let presetY = tabY - AudioMixerMetrics.itemGap - AudioMixerMetrics.presetBarHeight
        layoutPresets(x: pad, y: presetY)

        footerLabel.frame = NSRect(x: pad, y: pad, width: contentW, height: AudioMixerMetrics.footerHeight)

        let listBottom = pad + AudioMixerMetrics.footerHeight + AudioMixerMetrics.sectionGap
        let listTop = presetY - AudioMixerMetrics.sectionGap
        let listHeight = max(0, listTop - listBottom)
        scrollView.frame = NSRect(x: pad, y: listBottom, width: contentW, height: listHeight)
        let emptyY =
            listBottom
            + ((listHeight - AudioMixerMetrics.titleHeight) / AudioMixerMetrics.halfDivisor).rounded()
        emptyLabel.frame = NSRect(x: pad, y: emptyY, width: contentW, height: AudioMixerMetrics.titleHeight)

        layoutRows(in: contentW)
    }

    private func configureHeader() {
        headerLabel.font = AudioMixerMetrics.headerFont
        headerLabel.textColor = AudioMixerMetrics.primaryTextColor
        addSubview(headerLabel)

        closeButton.isBordered = false
        closeButton.wantsLayer = true
        closeButton.layer?.cornerRadius = AudioMixerMetrics.actionButtonCornerRadius
        closeButton.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close")?
            .withSymbolConfiguration(AudioMixerMetrics.closeSymbolConfig)
        closeButton.contentTintColor = AudioMixerMetrics.secondaryTextColor
        closeButton.target = self
        closeButton.action = #selector(handleCloseClick)
        addSubview(closeButton)
    }

    private func configureTabBar() {
        tabTrack.wantsLayer = true
        tabTrack.layer?.cornerRadius = AudioMixerMetrics.tabCornerRadius
        addSubview(tabTrack)

        for (button, action) in [
            (outputsTabButton, #selector(handleOutputsTab)),
            (inputsTabButton, #selector(handleInputsTab)),
        ] {
            button.isBordered = false
            button.wantsLayer = true
            button.layer?.cornerRadius = AudioMixerMetrics.actionButtonCornerRadius
            button.font = AudioMixerMetrics.tabFont
            button.target = self
            button.action = action
            tabTrack.addSubview(button)
        }
    }

    private func configurePresetBar() {
        presetTitleLabel.font = AudioMixerMetrics.buttonFont
        presetTitleLabel.textColor = AudioMixerMetrics.secondaryTextColor
        addSubview(presetTitleLabel)

        for preset in AudioMixerVolumePreset.allCases {
            let button = NSButton()
            button.isBordered = false
            button.wantsLayer = true
            button.layer?.cornerRadius = AudioMixerMetrics.actionButtonCornerRadius
            button.font = AudioMixerMetrics.buttonFont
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

        emptyLabel.font = AudioMixerMetrics.emptyStateFont
        emptyLabel.textColor = AudioMixerMetrics.secondaryTextColor
        emptyLabel.alignment = .center
        emptyLabel.isHidden = true
        addSubview(emptyLabel)
    }

    private func configureFooter() {
        footerLabel.font = AudioMixerMetrics.footerFont
        footerLabel.textColor = AudioMixerMetrics.tertiaryTextColor
        footerLabel.lineBreakMode = .byTruncatingTail
        addSubview(footerLabel)
    }

    private func applyColors() {
        layer?.backgroundColor = AudioMixerMetrics.panelBackground(for: self)
        layer?.borderColor = AudioMixerMetrics.panelBorder(for: self)
        tabTrack.layer?.backgroundColor = AudioMixerMetrics.tabBarBackground(for: self)
        closeButton.layer?.backgroundColor = AudioMixerMetrics.buttonBackground(for: self)
        updateTabStyles(activeTab: activeTab)
        for (_, button) in presetButtons {
            button.layer?.backgroundColor = AudioMixerMetrics.buttonBackground(for: self)
            button.contentTintColor = AudioMixerMetrics.primaryTextColor
        }
    }

    private func updateTabStyles(activeTab: AudioMixerTab) {
        let outputsSelected = activeTab == .outputs
        outputsTabButton.layer?.backgroundColor =
            outputsSelected ? AudioMixerMetrics.tabSelectedBackground(for: self) : nil
        outputsTabButton.contentTintColor =
            outputsSelected ? AudioMixerMetrics.accentTextColor : AudioMixerMetrics.secondaryTextColor

        inputsTabButton.layer?.backgroundColor =
            !outputsSelected ? AudioMixerMetrics.tabSelectedBackground(for: self) : nil
        inputsTabButton.contentTintColor =
            !outputsSelected ? AudioMixerMetrics.accentTextColor : AudioMixerMetrics.secondaryTextColor
    }

    private func updatePresetButtons(selectedDevice: AudioMixerDevice?) {
        for (preset, button) in presetButtons {
            if let device = selectedDevice {
                if preset == .mute {
                    button.isEnabled = device.isMuteSettable || device.isVolumeSettable
                } else {
                    button.isEnabled = device.isVolumeSettable
                }
            } else {
                button.isEnabled = false
            }
        }
    }

    private func layoutTabs() {
        let inset = AudioMixerMetrics.tabInset
        let innerH = max(0, tabTrack.bounds.height - inset * AudioMixerMetrics.halfDivisor)
        let halfW =
            ((tabTrack.bounds.width - inset * AudioMixerMetrics.halfDivisor - AudioMixerMetrics.smallGap)
            / AudioMixerMetrics.halfDivisor).rounded(.down)
        outputsTabButton.frame = NSRect(x: inset, y: inset, width: halfW, height: innerH)
        inputsTabButton.frame = NSRect(
            x: inset + halfW + AudioMixerMetrics.smallGap,
            y: inset,
            width: halfW,
            height: innerH
        )
    }

    private func layoutPresets(x startX: CGFloat, y: CGFloat) {
        let labelH = AudioMixerMetrics.titleHeight
        let labelY = y + ((AudioMixerMetrics.presetBarHeight - labelH) / AudioMixerMetrics.halfDivisor).rounded()
        presetTitleLabel.frame = NSRect(
            x: startX,
            y: labelY,
            width: AudioMixerMetrics.presetLabelWidth,
            height: labelH
        )
        var x = startX + AudioMixerMetrics.presetLabelWidth + AudioMixerMetrics.itemGap
        let btnH = AudioMixerMetrics.actionButtonHeight
        let btnY = y + ((AudioMixerMetrics.presetBarHeight - btnH) / AudioMixerMetrics.halfDivisor).rounded()
        for (_, button) in presetButtons {
            button.frame = NSRect(x: x, y: btnY, width: AudioMixerMetrics.presetButtonWidth, height: btnH)
            x += AudioMixerMetrics.presetButtonWidth + AudioMixerMetrics.itemGap
        }
    }

    private func syncRows(snapshot: AudioMixerSnapshot) {
        let devices = snapshot.activeDevices
        if devices.isEmpty {
            for view in rowViews {
                view.removeFromSuperview()
            }
            rowViews.removeAll(keepingCapacity: true)
            scrollView.isHidden = true
            emptyLabel.isHidden = false
            emptyLabel.stringValue =
                snapshot.activeTab == .outputs ? "No output devices found" : "No input devices found"
            return
        }

        scrollView.isHidden = false
        emptyLabel.isHidden = true

        // Update existing row views in place when device identities match so an active NSSlider
        // drag is never destroyed on the first continuous slider tick.
        if rowViews.count == devices.count,
            zip(rowViews, devices).allSatisfy({ $0.deviceID == $1.deviceID })
        {
            for (idx, device) in devices.enumerated() {
                let row = rowViews[idx]
                row.onSelect = { [weak self] in self?.onSelectIndex?(idx) }
                row.onSetDefault = { [weak self] in self?.onSetDefault?(device.deviceID) }
                row.onSetVolume = { [weak self] pct in self?.onSetVolume?(device.deviceID, pct) }
                row.onToggleMute = { [weak self] in self?.onToggleMute?(device.deviceID) }
                row.update(device: device, isSelected: idx == snapshot.selectedIndex)
            }
            return
        }

        for view in rowViews {
            view.removeFromSuperview()
        }
        rowViews.removeAll(keepingCapacity: true)

        for (idx, device) in devices.enumerated() {
            let row = AudioMixerRowView(device: device, isSelected: idx == snapshot.selectedIndex)
            row.onSelect = { [weak self] in self?.onSelectIndex?(idx) }
            row.onSetDefault = { [weak self] in self?.onSetDefault?(device.deviceID) }
            row.onSetVolume = { [weak self] pct in self?.onSetVolume?(device.deviceID, pct) }
            row.onToggleMute = { [weak self] in self?.onToggleMute?(device.deviceID) }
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
            CGFloat(rowViews.count) * AudioMixerMetrics.rowHeight
            + CGFloat(max(0, rowViews.count - 1)) * AudioMixerMetrics.rowGap
        rowsContainer.frame = NSRect(x: 0, y: 0, width: width, height: totalHeight)
        for (idx, row) in rowViews.enumerated() {
            let y = CGFloat(idx) * (AudioMixerMetrics.rowHeight + AudioMixerMetrics.rowGap)
            row.frame = NSRect(x: 0, y: y, width: width, height: AudioMixerMetrics.rowHeight)
        }
    }

    @objc private func handleOutputsTab() { onSwitchTab?(.outputs) }
    @objc private func handleInputsTab() { onSwitchTab?(.inputs) }
    @objc private func handleCloseClick() { onClose?() }

    @objc private func handlePresetClick(_ sender: NSButton) {
        guard let preset = AudioMixerVolumePreset(rawValue: sender.tag) else { return }
        onApplyPreset?(preset)
    }
}

@MainActor
private final class FlippedMixerListView: NSView {
    override var isFlipped: Bool { true }
}

@MainActor
private final class AudioMixerRowView: NSView {
    private var device: AudioMixerDevice
    private var isSelected: Bool
    private let iconView = NSImageView()
    private let nameLabel = NSTextField(labelWithString: "")
    private let transportPill = NSTextField(labelWithString: "")
    private let defaultPill = NSTextField(labelWithString: "Default")
    private let useButton = NSButton()
    private let slider = NSSlider()
    private let readOnlyPill = NSTextField(labelWithString: "Fixed Level")
    private let volumeLabel = NSTextField(labelWithString: "")
    private let muteButton = NSButton()

    var deviceID: UInt32 { device.deviceID }
    var onSelect: (@MainActor () -> Void)?
    var onSetDefault: (@MainActor () -> Void)?
    var onSetVolume: (@MainActor (Int) -> Void)?
    var onToggleMute: (@MainActor () -> Void)?

    init(device: AudioMixerDevice, isSelected: Bool) {
        self.device = device
        self.isSelected = isSelected
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = AudioMixerMetrics.rowCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = isSelected ? AudioMixerMetrics.selectedBorderWidth : AudioMixerMetrics.borderWidth

        configureTopRow()
        configureBottomRow()
        applyColors()
    }

    func update(device: AudioMixerDevice, isSelected: Bool) {
        let defaultChanged = self.device.isDefault != device.isDefault
        self.device = device
        self.isSelected = isSelected
        layer?.borderWidth = isSelected ? AudioMixerMetrics.selectedBorderWidth : AudioMixerMetrics.borderWidth
        let symbol = device.transport.symbolName(isOutput: device.isOutput)
        iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: device.transport.badgeTitle)?
            .withSymbolConfiguration(AudioMixerMetrics.iconSymbolConfig)
        iconView.contentTintColor =
            device.isDefault ? AudioMixerMetrics.accentTextColor : AudioMixerMetrics.secondaryTextColor
        nameLabel.stringValue = device.name
        transportPill.stringValue = device.transport.badgeTitle
        defaultPill.isHidden = !device.isDefault
        useButton.isHidden = device.isDefault
        slider.isHidden = !device.isVolumeSettable
        readOnlyPill.isHidden = device.isVolumeSettable
        if Int(slider.doubleValue.rounded()) != device.volumePercent {
            slider.doubleValue = Double(device.volumePercent)
        }
        volumeLabel.textColor =
            device.isMuted ? AudioMixerMetrics.tertiaryTextColor : AudioMixerMetrics.secondaryTextColor
        volumeLabel.stringValue = device.isVolumeSettable ? "\(device.volumePercent)%" : "--"
        muteButton.title = device.isMuted ? "Muted" : "Mute"
        muteButton.isEnabled = device.isMuteSettable
        applyColors()
        if defaultChanged {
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
        let padX = AudioMixerMetrics.rowPadX
        let padY = AudioMixerMetrics.rowPadY
        let gap = AudioMixerMetrics.itemGap

        // Top line: icon + device name + transport pill + Default/Use badge.
        let iconSide = AudioMixerMetrics.iconSize
        iconView.frame = NSRect(x: padX, y: padY, width: iconSide, height: iconSide)

        var rightEdge = bounds.width - padX
        if device.isDefault {
            let defW = AudioMixerMetrics.defaultPillWidth
            rightEdge -= defW
            defaultPill.frame = NSRect(x: rightEdge, y: padY, width: defW, height: AudioMixerMetrics.pillHeight)
            rightEdge -= gap
        } else {
            let useW = AudioMixerMetrics.useButtonWidth
            rightEdge -= useW
            useButton.frame = NSRect(x: rightEdge, y: padY, width: useW, height: AudioMixerMetrics.actionButtonHeight)
            rightEdge -= gap
        }

        let transW = AudioMixerMetrics.transportPillWidth
        rightEdge -= transW
        transportPill.frame = NSRect(x: rightEdge, y: padY, width: transW, height: AudioMixerMetrics.pillHeight)

        let titleX = padX + iconSide + gap
        let titleW = max(0, rightEdge - titleX - gap)
        nameLabel.frame = NSRect(x: titleX, y: padY, width: titleW, height: AudioMixerMetrics.titleHeight)

        // Bottom line: slider (or Fixed Level pill) + volume percentage + Mute button.
        let bottomY = bounds.height - padY - AudioMixerMetrics.actionButtonHeight
        let muteW = AudioMixerMetrics.muteButtonWidth
        let muteX = bounds.width - padX - muteW
        muteButton.frame = NSRect(x: muteX, y: bottomY, width: muteW, height: AudioMixerMetrics.actionButtonHeight)

        let volW = AudioMixerMetrics.volumeLabelWidth
        let volX = muteX - gap - volW
        let btnH = AudioMixerMetrics.actionButtonHeight
        let half = AudioMixerMetrics.halfDivisor
        let volY = bottomY + ((btnH - AudioMixerMetrics.titleHeight) / half).rounded()
        volumeLabel.frame = NSRect(
            x: volX,
            y: volY,
            width: volW,
            height: AudioMixerMetrics.titleHeight
        )

        let controlW = max(0, volX - titleX - gap)
        let sliderY = bottomY + ((btnH - AudioMixerMetrics.sliderHeight) / half).rounded()
        slider.frame = NSRect(x: titleX, y: sliderY, width: controlW, height: AudioMixerMetrics.sliderHeight)

        let pillY = bottomY + ((btnH - AudioMixerMetrics.pillHeight) / half).rounded()
        readOnlyPill.frame = NSRect(
            x: titleX,
            y: pillY,
            width: AudioMixerMetrics.readOnlyPillWidth,
            height: AudioMixerMetrics.pillHeight
        )
    }

    private func configureTopRow() {
        let symbol = device.transport.symbolName(isOutput: device.isOutput)
        iconView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: device.transport.badgeTitle)?
            .withSymbolConfiguration(AudioMixerMetrics.iconSymbolConfig)
        iconView.contentTintColor =
            device.isDefault ? AudioMixerMetrics.accentTextColor : AudioMixerMetrics.secondaryTextColor
        addSubview(iconView)

        nameLabel.font = AudioMixerMetrics.rowTitleFont
        nameLabel.textColor = AudioMixerMetrics.primaryTextColor
        nameLabel.lineBreakMode = .byTruncatingTail
        nameLabel.stringValue = device.name
        addSubview(nameLabel)

        transportPill.wantsLayer = true
        transportPill.layer?.cornerRadius = AudioMixerMetrics.pillCornerRadius
        transportPill.layer?.masksToBounds = true
        transportPill.font = AudioMixerMetrics.pillFont
        transportPill.alignment = .center
        transportPill.stringValue = device.transport.badgeTitle
        addSubview(transportPill)

        defaultPill.wantsLayer = true
        defaultPill.layer?.cornerRadius = AudioMixerMetrics.pillCornerRadius
        defaultPill.layer?.masksToBounds = true
        defaultPill.font = AudioMixerMetrics.pillFont
        defaultPill.alignment = .center
        defaultPill.isHidden = !device.isDefault
        addSubview(defaultPill)

        useButton.isBordered = false
        useButton.wantsLayer = true
        useButton.layer?.cornerRadius = AudioMixerMetrics.actionButtonCornerRadius
        useButton.font = AudioMixerMetrics.buttonFont
        useButton.title = "Use"
        useButton.target = self
        useButton.action = #selector(handleUseClick)
        useButton.isHidden = device.isDefault
        addSubview(useButton)
    }

    private func configureBottomRow() {
        slider.minValue = AudioMixerMetrics.sliderMinValue
        slider.maxValue = AudioMixerMetrics.sliderMaxValue
        slider.doubleValue = Double(device.volumePercent)
        slider.isContinuous = true
        slider.target = self
        slider.action = #selector(handleSliderChanged)
        slider.isHidden = !device.isVolumeSettable
        addSubview(slider)

        readOnlyPill.wantsLayer = true
        readOnlyPill.layer?.cornerRadius = AudioMixerMetrics.pillCornerRadius
        readOnlyPill.layer?.masksToBounds = true
        readOnlyPill.font = AudioMixerMetrics.pillFont
        readOnlyPill.alignment = .center
        readOnlyPill.isHidden = device.isVolumeSettable
        addSubview(readOnlyPill)

        volumeLabel.font = AudioMixerMetrics.volumeFont
        volumeLabel.textColor =
            device.isMuted ? AudioMixerMetrics.tertiaryTextColor : AudioMixerMetrics.secondaryTextColor
        volumeLabel.alignment = .right
        volumeLabel.stringValue = device.isVolumeSettable ? "\(device.volumePercent)%" : "--"
        addSubview(volumeLabel)

        muteButton.isBordered = false
        muteButton.wantsLayer = true
        muteButton.layer?.cornerRadius = AudioMixerMetrics.actionButtonCornerRadius
        muteButton.font = AudioMixerMetrics.buttonFont
        muteButton.title = device.isMuted ? "Muted" : "Mute"
        muteButton.isEnabled = device.isMuteSettable
        muteButton.target = self
        muteButton.action = #selector(handleMuteClick)
        addSubview(muteButton)
    }

    private func applyColors() {
        layer?.backgroundColor = AudioMixerMetrics.rowBackground(selected: isSelected, for: self)
        layer?.borderColor = AudioMixerMetrics.rowBorder(selected: isSelected, for: self)
        transportPill.layer?.backgroundColor = AudioMixerMetrics.transportPillBackground
        transportPill.textColor = AudioMixerMetrics.transportTextColor
        defaultPill.layer?.backgroundColor = AudioMixerMetrics.defaultPillBackground
        defaultPill.textColor = AudioMixerMetrics.accentTextColor
        readOnlyPill.layer?.backgroundColor = AudioMixerMetrics.readOnlyPillBackground
        readOnlyPill.textColor = AudioMixerMetrics.warningTextColor
        useButton.layer?.backgroundColor = AudioMixerMetrics.buttonBackground(for: self)
        useButton.contentTintColor = AudioMixerMetrics.primaryTextColor

        if device.isMuted {
            muteButton.layer?.backgroundColor = AudioMixerMetrics.mutedBackground
            muteButton.contentTintColor = AudioMixerMetrics.dangerTextColor
        } else {
            muteButton.layer?.backgroundColor = AudioMixerMetrics.buttonBackground(for: self)
            muteButton.contentTintColor = AudioMixerMetrics.secondaryTextColor
        }
    }

    @objc private func handleUseClick() { onSetDefault?() }
    @objc private func handleMuteClick() { onToggleMute?() }

    @objc private func handleSliderChanged() {
        onSetVolume?(Int(slider.doubleValue.rounded()))
    }
}
