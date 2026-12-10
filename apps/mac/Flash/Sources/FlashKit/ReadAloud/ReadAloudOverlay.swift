import AppKit
import Foundation

/// Non-activating Space Black Matte floating HUD capsule shown while Read Aloud is active.
/// Provides Play/Pause, speed cycle (`0.85x..2.0x`), and Stop controls with zero timers and zero CPU while hidden.
/// The app builds one at launch and keeps it ordered out between readings; `defer: true` means the
/// WindowServer window only exists once the pill is first shown, so the idle cost is the view objects alone.
@MainActor
public final class ReadAloudOverlayPanel: NSPanel, ReadAloudHUD {
    private let pillView: ReadAloudPillView
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> CGRect

    public var onTogglePause: (@MainActor () -> Void)? {
        get { pillView.onTogglePause }
        set { pillView.onTogglePause = newValue }
    }

    public var onCycleRate: (@MainActor () -> Void)? {
        get { pillView.onCycleRate }
        set { pillView.onCycleRate = newValue }
    }

    public var onStop: (@MainActor () -> Void)? {
        get { pillView.onStop }
        set { pillView.onStop = newValue }
    }

    public init(screenFrameProvider: (@MainActor () -> CGRect)? = nil) {
        self.screenFrameProvider = screenFrameProvider ?? Self.defaultVisibleFrame
        let initialRect = CGRect(
            x: 0,
            y: 0,
            width: ReadAloudMetrics.pillWidth,
            height: ReadAloudMetrics.pillHeight
        )
        self.pillView = ReadAloudPillView(frame: CGRect(origin: .zero, size: initialRect.size))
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
        isMovable = false
        animationBehavior = .none
        setAccessibilityIdentifier("flash.readaloud.hud")
        setAccessibilityLabel("Read Aloud Controls")
        contentView = pillView
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    /// Computes a top-center docked frame inside `visibleFrame`.
    public static func topCenterFrame(in visibleFrame: CGRect) -> CGRect {
        let width = min(
            ReadAloudMetrics.pillWidth,
            max(visibleFrame.width - ReadAloudMetrics.screenMargin, ReadAloudMetrics.minStatusWidth)
        )
        let height = ReadAloudMetrics.pillHeight
        let x = (visibleFrame.minX + (visibleFrame.width - width) / ReadAloudMetrics.halfDivisor).rounded()
        let y = (visibleFrame.maxY - height - ReadAloudMetrics.screenMargin).rounded()
        return CGRect(x: x, y: y, width: width, height: height)
    }

    public func show(snapshot: ReadAloudSnapshot) {
        pillView.render(snapshot: snapshot)
        let targetFrame = Self.topCenterFrame(in: screenFrameProvider())
        setFrame(targetFrame, display: false)
        orderFrontRegardless()
        isShown = true
    }

    public func update(snapshot: ReadAloudSnapshot) {
        pillView.render(snapshot: snapshot)
    }

    public func hide() {
        guard isShown else { return }
        orderOut(nil)
        isShown = false
    }

    private static func defaultVisibleFrame() -> CGRect {
        let screen = NSScreen.main ?? NSScreen.screens.first
        return screen?.visibleFrame
            ?? CGRect(
                x: 0,
                y: 0,
                width: ReadAloudMetrics.fallbackScreenWidth,
                height: ReadAloudMetrics.fallbackScreenHeight
            )
    }
}

/// Space Black Matte rounded capsule with status LED, speaking summary, Play/Pause, speed cycle, and Stop buttons.
@MainActor
private final class ReadAloudPillView: NSView {
    private let statusDot = NSView()
    private let statusLabel = NSTextField(labelWithString: "")
    private let pauseButton = NSButton()
    private let rateButton = NSButton()
    private let stopButton = NSButton()

    var onTogglePause: (@MainActor () -> Void)?
    var onCycleRate: (@MainActor () -> Void)?
    var onStop: (@MainActor () -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = ReadAloudMetrics.pillCornerRadius
        layer?.borderWidth = ReadAloudMetrics.borderWidth
        layer?.backgroundColor = ReadAloudMetrics.pillBackground(for: self)
        layer?.borderColor = ReadAloudMetrics.pillBorder(for: self)

        statusDot.wantsLayer = true
        statusDot.layer?.cornerRadius = ReadAloudMetrics.dotSize / ReadAloudMetrics.halfDivisor
        statusDot.layer?.shadowRadius = ReadAloudMetrics.dotGlowRadius
        statusDot.layer?.shadowOpacity = ReadAloudMetrics.dotGlowOpacity
        statusDot.layer?.shadowOffset = .zero

        statusLabel.font = ReadAloudMetrics.statusFont
        statusLabel.textColor = ReadAloudMetrics.primaryTextColor
        statusLabel.lineBreakMode = .byTruncatingTail
        statusLabel.alignment = .left

        configureControlButton(pauseButton, action: #selector(handleTogglePause))
        pauseButton.imagePosition = .imageOnly
        pauseButton.setAccessibilityIdentifier("flash.readaloud.pause")

        configureControlButton(rateButton, action: #selector(handleCycleRate))
        rateButton.font = ReadAloudMetrics.rateBadgeFont
        rateButton.contentTintColor = ReadAloudMetrics.primaryTextColor
        rateButton.setAccessibilityIdentifier("flash.readaloud.rate")
        rateButton.setAccessibilityLabel("Cycle Reading Speed")

        configureControlButton(stopButton, action: #selector(handleStop))
        stopButton.imagePosition = .imageOnly
        stopButton.image = symbolImage(named: "stop.fill", description: "Stop Read Aloud")
        stopButton.contentTintColor = ReadAloudMetrics.stopTintColor
        stopButton.setAccessibilityIdentifier("flash.readaloud.stop")
        stopButton.setAccessibilityLabel("Stop Read Aloud")

        addSubview(statusDot)
        addSubview(statusLabel)
        addSubview(pauseButton)
        addSubview(rateButton)
        addSubview(stopButton)
        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: ReadAloudSnapshot) {
        let dotColor = snapshot.isPaused ? ReadAloudMetrics.pausedDotColor : ReadAloudMetrics.speakingDotColor
        statusDot.layer?.backgroundColor = dotColor.cgColor
        statusDot.layer?.shadowColor = dotColor.cgColor

        statusLabel.stringValue = snapshot.statusText

        let pauseSymbol = snapshot.isPaused ? "play.fill" : "pause.fill"
        let pauseAccessibility = snapshot.isPaused ? "Resume Read Aloud" : "Pause Read Aloud"
        pauseButton.image = symbolImage(named: pauseSymbol, description: pauseAccessibility)
        pauseButton.contentTintColor = ReadAloudMetrics.primaryTextColor
        pauseButton.setAccessibilityLabel(pauseAccessibility)

        rateButton.attributedTitle = NSAttributedString(
            string: snapshot.rateLabel,
            attributes: [
                .font: ReadAloudMetrics.rateBadgeFont,
                .foregroundColor: ReadAloudMetrics.primaryTextColor,
            ]
        )
        layoutSubviews()
    }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private func configureControlButton(_ button: NSButton, action: Selector) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = ReadAloudMetrics.controlCornerRadius
        button.layer?.backgroundColor = ReadAloudMetrics.controlBackground(for: self)
        button.target = self
        button.action = action
    }

    private func symbolImage(named name: String, description: String) -> NSImage? {
        NSImage(systemSymbolName: name, accessibilityDescription: description)?
            .withSymbolConfiguration(ReadAloudMetrics.buttonSymbolConfig)
    }

    private func layoutSubviews() {
        let midY = bounds.height / ReadAloudMetrics.halfDivisor
        let dotY = (midY - ReadAloudMetrics.dotSize / ReadAloudMetrics.halfDivisor).rounded()
        statusDot.frame = NSRect(
            x: ReadAloudMetrics.horizontalPadding,
            y: dotY,
            width: ReadAloudMetrics.dotSize,
            height: ReadAloudMetrics.dotSize
        )

        let controlY = (midY - ReadAloudMetrics.controlHeight / ReadAloudMetrics.halfDivisor).rounded()
        let stopX = bounds.width - ReadAloudMetrics.horizontalPadding - ReadAloudMetrics.iconButtonWidth
        stopButton.frame = NSRect(
            x: stopX,
            y: controlY,
            width: ReadAloudMetrics.iconButtonWidth,
            height: ReadAloudMetrics.controlHeight
        )

        let rateX = stopX - ReadAloudMetrics.itemSpacing - ReadAloudMetrics.rateButtonWidth
        rateButton.frame = NSRect(
            x: rateX,
            y: controlY,
            width: ReadAloudMetrics.rateButtonWidth,
            height: ReadAloudMetrics.controlHeight
        )

        let pauseX = rateX - ReadAloudMetrics.itemSpacing - ReadAloudMetrics.iconButtonWidth
        pauseButton.frame = NSRect(
            x: pauseX,
            y: controlY,
            width: ReadAloudMetrics.iconButtonWidth,
            height: ReadAloudMetrics.controlHeight
        )

        let labelX = statusDot.frame.maxX + ReadAloudMetrics.itemSpacing
        let labelWidth = max(ReadAloudMetrics.minStatusWidth, pauseX - ReadAloudMetrics.itemSpacing - labelX)
        statusLabel.sizeToFit()
        let labelHeight = statusLabel.frame.height
        let labelY = (midY - labelHeight / ReadAloudMetrics.halfDivisor).rounded()
        statusLabel.frame = NSRect(x: labelX, y: labelY, width: labelWidth, height: labelHeight)
    }

    @objc private func handleTogglePause() {
        onTogglePause?()
    }

    @objc private func handleCycleRate() {
        onCycleRate?()
    }

    @objc private func handleStop() {
        onStop?()
    }
}

/// Headless recording HUD used in logic tests and `--system-runner record`.
@MainActor
public final class RecordingReadAloudHUD: ReadAloudHUD {
    public private(set) var isShown = false
    public private(set) var showCount = 0
    public private(set) var updateCount = 0
    public private(set) var hideCount = 0
    public private(set) var lastSnapshot: ReadAloudSnapshot?

    public var onTogglePause: (@MainActor () -> Void)?
    public var onCycleRate: (@MainActor () -> Void)?
    public var onStop: (@MainActor () -> Void)?

    public init() {}

    public func show(snapshot: ReadAloudSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func update(snapshot: ReadAloudSnapshot) {
        updateCount += 1
        lastSnapshot = snapshot
    }

    public func hide() {
        guard isShown else { return }
        isShown = false
        hideCount += 1
    }
}
