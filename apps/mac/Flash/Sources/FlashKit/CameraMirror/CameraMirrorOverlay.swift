import AVFoundation
import AppKit
import Foundation

/// Draggable Space Black Matte always-on-top `NSPanel` for the Quick Camera Mirror Pre-Meeting HUD.
/// Dismissing with `Esc` immediately stops the camera capture session and destroys the panel.
@MainActor
public final class CameraMirrorOverlayPanel: NSPanel {
    private let contentViewBox: CameraMirrorContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    private var lastAppliedSize: CGSize = .zero
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var renderedStatusTitle: String { contentViewBox.renderedStatusTitle }
    public var isRingLightRendered: Bool { contentViewBox.isRingLightRendered }

    public var onToggleMirror: (@MainActor () -> Void)? {
        get { contentViewBox.onToggleMirror }
        set { contentViewBox.onToggleMirror = newValue }
    }

    public var onToggleShape: (@MainActor () -> Void)? {
        get { contentViewBox.onToggleShape }
        set { contentViewBox.onToggleShape = newValue }
    }

    public var onCycleSize: (@MainActor () -> Void)? {
        get { contentViewBox.onCycleSize }
        set { contentViewBox.onCycleSize = newValue }
    }

    public var onToggleRingLight: (@MainActor () -> Void)? {
        get { contentViewBox.onToggleRingLight }
        set { contentViewBox.onToggleRingLight = newValue }
    }

    public var onOpenCameraSettings: (@MainActor () -> Void)? {
        get { contentViewBox.onOpenCameraSettings }
        set { contentViewBox.onOpenCameraSettings = newValue }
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
        let initialSize = CameraMirrorSize.medium.frameSize
        let initialRect = NSRect(origin: .zero, size: initialSize)
        self.contentViewBox = CameraMirrorContentView(frame: initialRect)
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
        setAccessibilityIdentifier("flash.cameramirror.panel")
        setAccessibilityLabel("Quick Camera Mirror")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public override func cancelOperation(_ sender: Any?) {
        onClose?()
    }

    public override func keyDown(with event: NSEvent) {
        if event.keyCode == CameraMirrorMetrics.escapeKeyCode {
            onClose?()
            return
        }
        super.keyDown(with: event)
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if event.keyCode == CameraMirrorMetrics.escapeKeyCode {
            onClose?()
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    public func attachPreviewLayer(_ layer: AVCaptureVideoPreviewLayer) {
        contentViewBox.attachPreviewLayer(layer)
    }

    public func detachPreviewLayer() {
        contentViewBox.detachPreviewLayer()
    }

    public func showOrUpdate(snapshot: CameraMirrorSnapshot) {
        let targetSize = CameraMirrorModel.resolvedFrameSize(size: snapshot.size, shape: snapshot.shape)
        if !hasPositioned {
            let initial = CameraMirrorModel.topCenterFrame(
                in: screenFrameProvider(),
                size: snapshot.size,
                shape: snapshot.shape
            )
            setFrame(initial, display: false)
            hasPositioned = true
            lastAppliedSize = targetSize
        } else if lastAppliedSize != targetSize {
            let centerX = frame.midX
            let maxY = frame.maxY
            let resized = NSRect(
                x: (centerX - targetSize.width / CameraMirrorMetrics.halfDivisor).rounded(),
                y: (maxY - targetSize.height).rounded(),
                width: targetSize.width,
                height: targetSize.height
            )
            setFrame(resized, display: false)
            lastAppliedSize = targetSize
        }
        contentViewBox.render(snapshot: snapshot)
        if !isShown {
            isShown = true
            if ordersOnScreen {
                makeKeyAndOrderFront(nil)
            }
        } else if ordersOnScreen {
            orderFrontRegardless()
        }
    }

    public func hide() {
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
        }
    }

    public func tearDown() {
        detachPreviewLayer()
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
                width: CameraMirrorMetrics.fallbackScreenWidth,
                height: CameraMirrorMetrics.fallbackScreenHeight
            )
    }
}

/// Space Black Matte camera mirror canvas hosting the live preview layer, optional ring-light rim,
/// permission/error fallback, and compact bottom control toolbar.
@MainActor
private final class CameraMirrorContentView: NSView {
    private let previewHost = NSView()
    private weak var attachedPreviewLayer: AVCaptureVideoPreviewLayer?
    private let statusTitleLabel = NSTextField(labelWithString: "")
    private let statusSubtitleLabel = NSTextField(wrappingLabelWithString: "")
    private let settingsButton = NSButton()
    private let toolbarView = NSView()
    private let mirrorButton = NSButton()
    private let shapeButton = NSButton()
    private let sizeButton = NSButton()
    private let ringLightButton = NSButton()
    private let closeButton = NSButton()

    private var currentShape: CameraMirrorShape = .roundedRect
    private var currentRingLight = false

    var onToggleMirror: (@MainActor () -> Void)?
    var onToggleShape: (@MainActor () -> Void)?
    var onCycleSize: (@MainActor () -> Void)?
    var onToggleRingLight: (@MainActor () -> Void)?
    var onOpenCameraSettings: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?

    var renderedStatusTitle: String { statusTitleLabel.stringValue }
    var isRingLightRendered: Bool { currentRingLight }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.masksToBounds = true
        layer?.backgroundColor = CameraMirrorMetrics.panelBackground(for: self)
        layer?.borderWidth = CameraMirrorMetrics.borderWidth
        layer?.borderColor = CameraMirrorMetrics.panelBorder(for: self)

        previewHost.wantsLayer = true
        previewHost.layer?.masksToBounds = true
        addSubview(previewHost)

        statusTitleLabel.font = CameraMirrorMetrics.titleFont
        statusTitleLabel.textColor = CameraMirrorMetrics.primaryTextColor
        statusTitleLabel.alignment = .center

        statusSubtitleLabel.font = CameraMirrorMetrics.statusFont
        statusSubtitleLabel.textColor = CameraMirrorMetrics.secondaryTextColor
        statusSubtitleLabel.alignment = .center

        configureToolbarButton(settingsButton, symbol: nil, action: #selector(handleOpenSettings))
        settingsButton.attributedTitle = NSAttributedString(
            string: "Open Camera Settings",
            attributes: [
                .font: CameraMirrorMetrics.controlFont,
                .foregroundColor: CameraMirrorMetrics.accentTextColor,
            ]
        )

        toolbarView.wantsLayer = true
        toolbarView.layer?.cornerRadius = CameraMirrorMetrics.toolbarCornerRadius
        toolbarView.layer?.backgroundColor = CameraMirrorMetrics.toolbarBackground(for: self)
        toolbarView.layer?.borderWidth = CameraMirrorMetrics.borderWidth
        toolbarView.layer?.borderColor = CameraMirrorMetrics.panelBorder(for: self)

        configureToolbarButton(
            mirrorButton,
            symbol: "arrow.left.and.right.righttriangle.left.righttriangle.right",
            action: #selector(handleToggleMirror),
            accessibility: "Toggle Mirror"
        )
        configureToolbarButton(
            shapeButton,
            symbol: "circle",
            action: #selector(handleToggleShape),
            accessibility: "Toggle Shape"
        )
        configureToolbarButton(
            sizeButton,
            symbol: "arrow.up.left.and.arrow.down.right",
            action: #selector(handleCycleSize),
            accessibility: "Cycle Size"
        )
        configureToolbarButton(
            ringLightButton,
            symbol: "sun.max.fill",
            action: #selector(handleToggleRingLight),
            accessibility: "Toggle Ring Light"
        )
        configureToolbarButton(
            closeButton,
            symbol: "xmark",
            action: #selector(handleClose),
            accessibility: "Close Camera Mirror"
        )

        toolbarView.addSubview(mirrorButton)
        toolbarView.addSubview(shapeButton)
        toolbarView.addSubview(sizeButton)
        toolbarView.addSubview(ringLightButton)
        toolbarView.addSubview(closeButton)

        addSubview(statusTitleLabel)
        addSubview(statusSubtitleLabel)
        addSubview(settingsButton)
        addSubview(toolbarView)

        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func attachPreviewLayer(_ layer: AVCaptureVideoPreviewLayer) {
        if attachedPreviewLayer === layer { return }
        detachPreviewLayer()
        layer.frame = previewHost.bounds
        previewHost.layer?.addSublayer(layer)
        attachedPreviewLayer = layer
    }

    func detachPreviewLayer() {
        attachedPreviewLayer?.removeFromSuperlayer()
        attachedPreviewLayer = nil
    }

    func render(snapshot: CameraMirrorSnapshot) {
        currentShape = snapshot.shape
        currentRingLight = snapshot.isRingLightOn

        layer?.cornerRadius = CameraMirrorModel.cornerRadius(for: bounds.size, shape: snapshot.shape)
        layer?.borderWidth =
            snapshot.isRingLightOn ? CameraMirrorMetrics.ringLightBorderWidth : CameraMirrorMetrics.borderWidth
        layer?.borderColor =
            snapshot.isRingLightOn
            ? CameraMirrorMetrics.ringLightBorderColor
            : CameraMirrorMetrics.panelBorder(for: self)

        let showStatus = snapshot.state != .running
        statusTitleLabel.isHidden = !showStatus
        statusSubtitleLabel.isHidden = !showStatus
        statusTitleLabel.stringValue = snapshot.statusTitle
        statusSubtitleLabel.stringValue = snapshot.statusSubtitle
        settingsButton.isHidden = !snapshot.showsSettingsButton

        applyToggleTint(mirrorButton, active: snapshot.isMirrored)
        applyToggleTint(shapeButton, active: snapshot.shape == .circle)
        applyToggleTint(ringLightButton, active: snapshot.isRingLightOn)

        layoutSubviews()
    }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private func configureToolbarButton(
        _ button: NSButton,
        symbol: String?,
        action: Selector,
        accessibility: String? = nil
    ) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = CameraMirrorMetrics.buttonCornerRadius
        button.layer?.backgroundColor = CameraMirrorMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
        if let symbol {
            button.imagePosition = .imageOnly
            button.image = NSImage(
                systemSymbolName: symbol,
                accessibilityDescription: accessibility
            )?.withSymbolConfiguration(CameraMirrorMetrics.buttonSymbolConfig)
            button.contentTintColor = CameraMirrorMetrics.primaryTextColor
        }
    }

    private func applyToggleTint(_ button: NSButton, active: Bool) {
        button.layer?.backgroundColor =
            active
            ? CameraMirrorMetrics.selectedBackground(for: self)
            : CameraMirrorMetrics.surfaceBackground(for: self)
        button.contentTintColor = active ? CameraMirrorMetrics.accentTextColor : CameraMirrorMetrics.primaryTextColor
    }

    private func layoutSubviews() {
        layer?.cornerRadius = CameraMirrorModel.cornerRadius(for: bounds.size, shape: currentShape)
        previewHost.frame = bounds
        attachedPreviewLayer?.frame = previewHost.bounds

        // Centered status placeholder when camera is not running.
        let inset = CameraMirrorMetrics.statusInset
        let statusW = max(0, bounds.width - inset * CameraMirrorMetrics.halfDivisor)
        let midY = bounds.midY
        statusTitleLabel.frame = NSRect(
            x: inset,
            y: midY + CameraMirrorMetrics.statusGap,
            width: statusW,
            height: CameraMirrorMetrics.statusTitleHeight
        )
        statusSubtitleLabel.frame = NSRect(
            x: inset,
            y: midY - CameraMirrorMetrics.statusSubtitleHeight,
            width: statusW,
            height: CameraMirrorMetrics.statusSubtitleHeight
        )
        let btnW = min(CameraMirrorMetrics.statusButtonWidth, statusW)
        settingsButton.frame = NSRect(
            x: ((bounds.width - btnW) / CameraMirrorMetrics.halfDivisor).rounded(),
            y: statusSubtitleLabel.frame.minY - CameraMirrorMetrics.statusGap - CameraMirrorMetrics.statusButtonHeight,
            width: btnW,
            height: CameraMirrorMetrics.statusButtonHeight
        )

        // Compact floating bottom toolbar pill.
        let btnS = CameraMirrorMetrics.buttonSize
        let gap = CameraMirrorMetrics.buttonGap
        let toolbarW =
            CameraMirrorMetrics.toolbarPadX * CameraMirrorMetrics.halfDivisor
            + btnS * CameraMirrorMetrics.buttonCount
            + gap * CameraMirrorMetrics.buttonGapCount
        let toolbarX = ((bounds.width - toolbarW) / CameraMirrorMetrics.halfDivisor).rounded()
        let toolbarY = CameraMirrorMetrics.toolbarMarginBottom
        toolbarView.frame = NSRect(
            x: toolbarX,
            y: toolbarY,
            width: toolbarW,
            height: CameraMirrorMetrics.toolbarHeight
        )
        let buttons = [mirrorButton, shapeButton, sizeButton, ringLightButton, closeButton]
        for (index, button) in buttons.enumerated() {
            let x = CameraMirrorMetrics.toolbarPadX + CGFloat(index) * (btnS + gap)
            button.frame = NSRect(x: x, y: CameraMirrorMetrics.toolbarPadY, width: btnS, height: btnS)
        }
    }

    @objc private func handleToggleMirror() { onToggleMirror?() }
    @objc private func handleToggleShape() { onToggleShape?() }
    @objc private func handleCycleSize() { onCycleSize?() }
    @objc private func handleToggleRingLight() { onToggleRingLight?() }
    @objc private func handleOpenSettings() { onOpenCameraSettings?() }
    @objc private func handleClose() { onClose?() }
}
