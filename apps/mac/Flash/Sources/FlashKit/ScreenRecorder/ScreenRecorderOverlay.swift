import AppKit
import Foundation

/// Centered Space Black Matte `NSPanel` for the Quick Animated GIF Screen Recorder HUD.
/// Created lazily on show and destroyed on hide so hidden state keeps zero panels and zero timers.
@MainActor
public final class ScreenRecorderOverlayPanel: NSPanel {
    private let contentViewBox: ScreenRecorderContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedBadgeText: String {
        contentViewBox.renderedBadgeText
    }

    public var onSelectRegion: (@MainActor (ScreenRecorderRegion) -> Void)? {
        get { contentViewBox.onSelectRegion }
        set { contentViewBox.onSelectRegion = newValue }
    }

    public var onSelectFPS: (@MainActor (ScreenRecorderFPS) -> Void)? {
        get { contentViewBox.onSelectFPS }
        set { contentViewBox.onSelectFPS = newValue }
    }

    public var onSelectDuration: (@MainActor (ScreenRecorderDuration) -> Void)? {
        get { contentViewBox.onSelectDuration }
        set { contentViewBox.onSelectDuration = newValue }
    }

    public var onToggleCountdown: (@MainActor () -> Void)? {
        get { contentViewBox.onToggleCountdown }
        set { contentViewBox.onToggleCountdown = newValue }
    }

    public var onStartOrStop: (@MainActor () -> Void)? {
        get { contentViewBox.onStartOrStop }
        set { contentViewBox.onStartOrStop = newValue }
    }

    public var onOpenPermissions: (@MainActor () -> Void)? {
        get { contentViewBox.onOpenPermissions }
        set { contentViewBox.onOpenPermissions = newValue }
    }

    public var onRevealSaved: (@MainActor () -> Void)? {
        get { contentViewBox.onRevealSaved }
        set { contentViewBox.onRevealSaved = newValue }
    }

    public var onCopySavedPath: (@MainActor () -> Void)? {
        get { contentViewBox.onCopySavedPath }
        set { contentViewBox.onCopySavedPath = newValue }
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
            width: ScreenRecorderMetrics.panelWidth,
            height: ScreenRecorderMetrics.panelHeight
        )
        self.contentViewBox = ScreenRecorderContentView(frame: initialRect)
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
        sharingType = .none
        isMovable = true
        isMovableByWindowBackground = true
        animationBehavior = .none
        setAccessibilityIdentifier("flash.screenrecorder.panel")
        setAccessibilityLabel("Quick GIF Screen Recorder")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: ScreenRecorderSnapshot) {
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
        if event.keyCode == ScreenRecorderMetrics.escapeKeyCode {
            onClose?()
            return
        }
        super.keyDown(with: event)
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.keyCode == ScreenRecorderMetrics.escapeKeyCode {
            onClose?()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    public static func centeredFrame(in screenFrame: NSRect) -> NSRect {
        let width = ScreenRecorderMetrics.panelWidth
        let height = ScreenRecorderMetrics.panelHeight
        let x = screenFrame.minX + ((screenFrame.width - width) / ScreenRecorderMetrics.halfDivisor).rounded()
        let y = screenFrame.minY + ((screenFrame.height - height) / ScreenRecorderMetrics.halfDivisor).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    private static func defaultVisibleFrame() -> NSRect {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            return screen.visibleFrame
        }
        return NSRect(
            x: 0,
            y: 0,
            width: ScreenRecorderMetrics.fallbackScreenWidth,
            height: ScreenRecorderMetrics.fallbackScreenHeight
        )
    }
}

@MainActor
private final class ScreenRecorderContentView: NSView {
    private let headerLabel = NSTextField(labelWithString: "Quick GIF Screen Recorder")
    private let statePill = NSTextField(labelWithString: "Ready")
    private let closeButton = NSButton()
    private let regionLabel = NSTextField(labelWithString: "Capture Region")
    private var regionButtons: [(ScreenRecorderRegion, NSButton)] = []
    private let fpsLabel = NSTextField(labelWithString: "Frame Rate")
    private var fpsButtons: [(ScreenRecorderFPS, NSButton)] = []
    private let durationLabel = NSTextField(labelWithString: "Max Duration (300 frames max)")
    private var durationButtons: [(ScreenRecorderDuration, NSButton)] = []
    private let countdownButton = NSButton()
    private let primaryButton = NSButton()
    private let permissionButton = NSButton()
    private let revealButton = NSButton()
    private let copyPathButton = NSButton()
    private let footerLabel = NSTextField(labelWithString: "")
    private var latestSnapshot: ScreenRecorderSnapshot?

    var onSelectRegion: (@MainActor (ScreenRecorderRegion) -> Void)?
    var onSelectFPS: (@MainActor (ScreenRecorderFPS) -> Void)?
    var onSelectDuration: (@MainActor (ScreenRecorderDuration) -> Void)?
    var onToggleCountdown: (@MainActor () -> Void)?
    var onStartOrStop: (@MainActor () -> Void)?
    var onOpenPermissions: (@MainActor () -> Void)?
    var onRevealSaved: (@MainActor () -> Void)?
    var onCopySavedPath: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedBadgeText: String {
        statePill.stringValue
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = ScreenRecorderMetrics.panelCornerRadius
        layer?.masksToBounds = true
        layer?.borderWidth = ScreenRecorderMetrics.borderWidth

        configureHeader()
        configureOptionRows()
        configureActionButtons()
        configureFooter()
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) is not implemented")
    }

    func render(snapshot: ScreenRecorderSnapshot) {
        latestSnapshot = snapshot

        switch snapshot.state {
        case .recording:
            statePill.stringValue = "REC \(snapshot.formattedElapsed)"
        case .countdown:
            statePill.stringValue = "In \(snapshot.countdownRemaining)s"
        default:
            statePill.stringValue = snapshot.state.badgeTitle
        }

        let isBusy = snapshot.state == .recording || snapshot.state == .countdown || snapshot.state == .encoding
        for (_, button) in regionButtons { button.isEnabled = !isBusy }
        for (_, button) in fpsButtons { button.isEnabled = !isBusy }
        for (_, button) in durationButtons { button.isEnabled = !isBusy }
        countdownButton.isEnabled = !isBusy
        countdownButton.title = snapshot.countdownEnabled ? "3s Countdown: On" : "3s Countdown: Off"

        switch snapshot.state {
        case .recording:
            primaryButton.title = "Stop Recording (\(snapshot.capturedFrameCount)/\(snapshot.effectiveMaxFrames))"
            primaryButton.isEnabled = true
        case .countdown:
            primaryButton.title = "Cancel Countdown"
            primaryButton.isEnabled = true
        case .encoding:
            primaryButton.title = "Encoding GIF..."
            primaryButton.isEnabled = false
        default:
            primaryButton.title = "Start Recording"
            primaryButton.isEnabled = true
        }

        let needsPermission = snapshot.state == .permissionRequired
        permissionButton.isHidden = !needsPermission
        revealButton.isHidden = needsPermission
        copyPathButton.isHidden = needsPermission
        revealButton.isEnabled = snapshot.hasSavedOutput
        copyPathButton.isEnabled = snapshot.hasSavedOutput

        if let status = snapshot.statusMessage, !status.isEmpty {
            footerLabel.stringValue = status
        } else {
            footerLabel.stringValue = "Native GIF89a (\u{2264} 960 px, 300 frames max) \u{00B7} Esc Cancel / Close"
        }

        applySelectionStyles(snapshot: snapshot)
        needsLayout = true
        layoutSubtreeIfNeeded()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
        if let latestSnapshot {
            applySelectionStyles(snapshot: latestSnapshot)
        }
    }

    override func layout() {
        super.layout()
        let pad = ScreenRecorderMetrics.panelPadding
        let gap = ScreenRecorderMetrics.itemGap
        let secGap = ScreenRecorderMetrics.sectionGap
        let half = ScreenRecorderMetrics.halfDivisor
        let contentW = max(0, bounds.width - pad * half)

        let headerY = bounds.height - pad - ScreenRecorderMetrics.headerHeight
        let closeSide = ScreenRecorderMetrics.closeButtonSize
        closeButton.frame = NSRect(
            x: bounds.width - pad - closeSide,
            y: headerY + ((ScreenRecorderMetrics.headerHeight - closeSide) / half).rounded(),
            width: closeSide,
            height: closeSide
        )
        let pillW = ScreenRecorderMetrics.statePillWidth
        let pillH = ScreenRecorderMetrics.pillHeight
        statePill.frame = NSRect(
            x: closeButton.frame.minX - gap - pillW,
            y: headerY + ((ScreenRecorderMetrics.headerHeight - pillH) / half).rounded(),
            width: pillW,
            height: pillH
        )
        headerLabel.frame = NSRect(
            x: pad,
            y: headerY,
            width: max(0, statePill.frame.minX - pad - gap),
            height: ScreenRecorderMetrics.headerHeight
        )

        var cursorY = layoutSection(
            label: regionLabel,
            buttons: regionButtons.map(\.1),
            topY: headerY - secGap,
            x: pad,
            width: contentW
        )
        cursorY = layoutSection(
            label: fpsLabel,
            buttons: fpsButtons.map(\.1),
            topY: cursorY - secGap,
            x: pad,
            width: contentW
        )
        cursorY = layoutSection(
            label: durationLabel,
            buttons: durationButtons.map(\.1),
            topY: cursorY - secGap,
            x: pad,
            width: contentW
        )

        let primaryY = cursorY - secGap - ScreenRecorderMetrics.primaryRowHeight
        let halfW = ((contentW - gap) / half).rounded(.down)
        countdownButton.frame = NSRect(
            x: pad, y: primaryY, width: halfW, height: ScreenRecorderMetrics.primaryRowHeight
        )
        primaryButton.frame = NSRect(
            x: pad + halfW + gap,
            y: primaryY,
            width: max(0, contentW - halfW - gap),
            height: ScreenRecorderMetrics.primaryRowHeight
        )

        let actionY = primaryY - secGap - ScreenRecorderMetrics.actionRowHeight
        permissionButton.frame = NSRect(
            x: pad, y: actionY, width: contentW, height: ScreenRecorderMetrics.actionRowHeight
        )
        revealButton.frame = NSRect(
            x: pad, y: actionY, width: halfW, height: ScreenRecorderMetrics.actionRowHeight
        )
        copyPathButton.frame = NSRect(
            x: pad + halfW + gap,
            y: actionY,
            width: max(0, contentW - halfW - gap),
            height: ScreenRecorderMetrics.actionRowHeight
        )

        footerLabel.frame = NSRect(x: pad, y: pad, width: contentW, height: ScreenRecorderMetrics.footerHeight)
    }

    private func layoutSection(
        label: NSTextField,
        buttons: [NSButton],
        topY: CGFloat,
        x startX: CGFloat,
        width: CGFloat
    ) -> CGFloat {
        let labelY = topY - ScreenRecorderMetrics.sectionLabelHeight
        label.frame = NSRect(x: startX, y: labelY, width: width, height: ScreenRecorderMetrics.sectionLabelHeight)
        let rowY = labelY - ScreenRecorderMetrics.smallGap - ScreenRecorderMetrics.optionRowHeight
        let count = buttons.count
        guard count > 0 else { return rowY }
        let gap = ScreenRecorderMetrics.itemGap
        let totalGaps = CGFloat(max(0, count - 1)) * gap
        let btnW = max(0, ((width - totalGaps) / CGFloat(count)).rounded(.down))
        var x = startX
        for button in buttons {
            button.frame = NSRect(x: x, y: rowY, width: btnW, height: ScreenRecorderMetrics.optionRowHeight)
            x += btnW + gap
        }
        return rowY
    }

    private func configureHeader() {
        headerLabel.font = ScreenRecorderMetrics.headerFont
        headerLabel.textColor = ScreenRecorderMetrics.primaryTextColor
        addSubview(headerLabel)

        statePill.wantsLayer = true
        statePill.layer?.cornerRadius = ScreenRecorderMetrics.pillCornerRadius
        statePill.layer?.masksToBounds = true
        statePill.font = ScreenRecorderMetrics.pillFont
        statePill.alignment = .center
        addSubview(statePill)

        closeButton.isBordered = false
        closeButton.wantsLayer = true
        closeButton.layer?.cornerRadius = ScreenRecorderMetrics.optionButtonCornerRadius
        closeButton.image = NSImage(systemSymbolName: "xmark", accessibilityDescription: "Close")?
            .withSymbolConfiguration(ScreenRecorderMetrics.closeSymbolConfig)
        closeButton.contentTintColor = ScreenRecorderMetrics.secondaryTextColor
        closeButton.target = self
        closeButton.action = #selector(handleClose)
        addSubview(closeButton)
    }

    private func configureOptionRows() {
        for label in [regionLabel, fpsLabel, durationLabel] {
            label.font = ScreenRecorderMetrics.sectionFont
            label.textColor = ScreenRecorderMetrics.secondaryTextColor
            addSubview(label)
        }
        for (idx, region) in ScreenRecorderRegion.allCases.enumerated() {
            let btn = makeButton(title: region.title, tag: idx, action: #selector(handleRegionClick(_:)))
            regionButtons.append((region, btn))
        }
        for fps in ScreenRecorderFPS.allCases {
            let btn = makeButton(title: fps.title, tag: fps.rawValue, action: #selector(handleFPSClick(_:)))
            fpsButtons.append((fps, btn))
        }
        for duration in ScreenRecorderDuration.allCases {
            let btn = makeButton(
                title: duration.title, tag: duration.rawValue, action: #selector(handleDurationClick(_:))
            )
            durationButtons.append((duration, btn))
        }
    }

    private func configureActionButtons() {
        configureAction(countdownButton, title: "3s Countdown: On", action: #selector(handleToggleCountdown))
        configureAction(primaryButton, title: "Start Recording", action: #selector(handleStartOrStop))
        primaryButton.font = ScreenRecorderMetrics.primaryButtonFont
        configureAction(
            permissionButton,
            title: "Open Screen Recording Settings...",
            action: #selector(handleOpenPermissions)
        )
        permissionButton.isHidden = true
        configureAction(revealButton, title: "Reveal GIF", action: #selector(handleRevealSaved))
        configureAction(copyPathButton, title: "Copy File Path", action: #selector(handleCopySavedPath))
    }

    private func configureFooter() {
        footerLabel.font = ScreenRecorderMetrics.footerFont
        footerLabel.textColor = ScreenRecorderMetrics.tertiaryTextColor
        footerLabel.lineBreakMode = .byTruncatingTail
        addSubview(footerLabel)
    }

    private func makeButton(title: String, tag: Int, action: Selector) -> NSButton {
        let button = NSButton()
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = ScreenRecorderMetrics.optionButtonCornerRadius
        button.font = ScreenRecorderMetrics.optionFont
        button.title = title
        button.tag = tag
        button.target = self
        button.action = action
        addSubview(button)
        return button
    }

    private func configureAction(_ button: NSButton, title: String, action: Selector) {
        button.isBordered = false
        button.wantsLayer = true
        button.layer?.cornerRadius = ScreenRecorderMetrics.primaryButtonCornerRadius
        button.font = ScreenRecorderMetrics.optionFont
        button.title = title
        button.target = self
        button.action = action
        addSubview(button)
    }

    private func applyColors() {
        layer?.backgroundColor = ScreenRecorderMetrics.panelBackground(for: self)
        layer?.borderColor = ScreenRecorderMetrics.panelBorder(for: self)
        let btnBg = ScreenRecorderMetrics.buttonBackground(for: self)
        closeButton.layer?.backgroundColor = btnBg
        revealButton.layer?.backgroundColor = btnBg
        revealButton.contentTintColor = ScreenRecorderMetrics.primaryTextColor
        copyPathButton.layer?.backgroundColor = btnBg
        copyPathButton.contentTintColor = ScreenRecorderMetrics.primaryTextColor
        permissionButton.layer?.backgroundColor = ScreenRecorderMetrics.warningBackground
        permissionButton.contentTintColor = ScreenRecorderMetrics.warningTextColor
    }

    private func applySelectionStyles(snapshot: ScreenRecorderSnapshot) {
        let idleBg = ScreenRecorderMetrics.buttonBackground(for: self)
        let activeBg = ScreenRecorderMetrics.selectedBackground

        switch snapshot.state {
        case .recording:
            statePill.layer?.backgroundColor = ScreenRecorderMetrics.recordingBackground
            statePill.textColor = ScreenRecorderMetrics.recordingTextColor
            primaryButton.layer?.backgroundColor = ScreenRecorderMetrics.recordingBackground
            primaryButton.contentTintColor = ScreenRecorderMetrics.recordingTextColor
        case .countdown, .permissionRequired, .error:
            statePill.layer?.backgroundColor = ScreenRecorderMetrics.warningBackground
            statePill.textColor = ScreenRecorderMetrics.warningTextColor
            primaryButton.layer?.backgroundColor = activeBg
            primaryButton.contentTintColor = ScreenRecorderMetrics.accentTextColor
        case .saved:
            statePill.layer?.backgroundColor = ScreenRecorderMetrics.savedBackground
            statePill.textColor = ScreenRecorderMetrics.savedTextColor
            primaryButton.layer?.backgroundColor = activeBg
            primaryButton.contentTintColor = ScreenRecorderMetrics.accentTextColor
        case .idle, .encoding:
            statePill.layer?.backgroundColor = idleBg
            statePill.textColor = ScreenRecorderMetrics.secondaryTextColor
            primaryButton.layer?.backgroundColor = activeBg
            primaryButton.contentTintColor = ScreenRecorderMetrics.accentTextColor
        }

        countdownButton.layer?.backgroundColor = snapshot.countdownEnabled ? activeBg : idleBg
        countdownButton.contentTintColor =
            snapshot.countdownEnabled ? ScreenRecorderMetrics.accentTextColor : ScreenRecorderMetrics.secondaryTextColor

        for (region, button) in regionButtons {
            let selected = region == snapshot.region
            button.layer?.backgroundColor = selected ? activeBg : idleBg
            button.contentTintColor =
                selected ? ScreenRecorderMetrics.accentTextColor : ScreenRecorderMetrics.secondaryTextColor
        }
        for (fps, button) in fpsButtons {
            let selected = fps == snapshot.fps
            button.layer?.backgroundColor = selected ? activeBg : idleBg
            button.contentTintColor =
                selected ? ScreenRecorderMetrics.accentTextColor : ScreenRecorderMetrics.secondaryTextColor
        }
        for (duration, button) in durationButtons {
            let selected = duration == snapshot.maxDuration
            button.layer?.backgroundColor = selected ? activeBg : idleBg
            button.contentTintColor =
                selected ? ScreenRecorderMetrics.accentTextColor : ScreenRecorderMetrics.secondaryTextColor
        }
    }

    @objc private func handleRegionClick(_ sender: NSButton) {
        let cases = ScreenRecorderRegion.allCases
        guard cases.indices.contains(sender.tag) else { return }
        onSelectRegion?(cases[sender.tag])
    }

    @objc private func handleFPSClick(_ sender: NSButton) {
        guard let fps = ScreenRecorderFPS(rawValue: sender.tag) else { return }
        onSelectFPS?(fps)
    }

    @objc private func handleDurationClick(_ sender: NSButton) {
        guard let duration = ScreenRecorderDuration(rawValue: sender.tag) else { return }
        onSelectDuration?(duration)
    }

    @objc private func handleToggleCountdown() { onToggleCountdown?() }
    @objc private func handleStartOrStop() { onStartOrStop?() }
    @objc private func handleOpenPermissions() { onOpenPermissions?() }
    @objc private func handleRevealSaved() { onRevealSaved?() }
    @objc private func handleCopySavedPath() { onCopySavedPath?() }
    @objc private func handleClose() { onClose?() }
}
