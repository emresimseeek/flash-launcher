import AppKit
import Foundation

/// Draggable, non-activating always-on-top Space Black Matte pill HUD for Countdown & Stopwatch.
/// Keeps zero timers while idle, paused, completed, or hidden.
@MainActor
public final class FloatingTimerOverlayPanel: NSPanel {
    private let pillView: FloatingTimerPillView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public var onTogglePlayPause: (@MainActor () -> Void)? {
        get { pillView.onTogglePlayPause }
        set { pillView.onTogglePlayPause = newValue }
    }

    public var onExtend1m: (@MainActor () -> Void)? {
        get { pillView.onExtend1m }
        set { pillView.onExtend1m = newValue }
    }

    public var onExtend5m: (@MainActor () -> Void)? {
        get { pillView.onExtend5m }
        set { pillView.onExtend5m = newValue }
    }

    public var onReset: (@MainActor () -> Void)? {
        get { pillView.onReset }
        set { pillView.onReset = newValue }
    }

    public var onModeOrLap: (@MainActor () -> Void)? {
        get { pillView.onModeOrLap }
        set { pillView.onModeOrLap = newValue }
    }

    public var onHide: (@MainActor () -> Void)? {
        get { pillView.onHide }
        set { pillView.onHide = newValue }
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
            width: FloatingTimerMetrics.pillWidth,
            height: FloatingTimerMetrics.pillHeight
        )
        self.pillView = FloatingTimerPillView(frame: NSRect(origin: .zero, size: initialRect.size))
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
        setAccessibilityIdentifier("flash.floatingtimer.hud")
        setAccessibilityLabel("Floating Timer and Stopwatch HUD")
        contentView = pillView
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    /// Computes a top-right docked frame inside `visibleFrame`.
    public static func topRightFrame(in visibleFrame: NSRect) -> NSRect {
        let width = min(
            FloatingTimerMetrics.pillWidth,
            max(visibleFrame.width - FloatingTimerMetrics.screenMargin, FloatingTimerMetrics.minDockWidth)
        )
        let height = FloatingTimerMetrics.pillHeight
        let x = (visibleFrame.maxX - width - FloatingTimerMetrics.screenMargin).rounded()
        let y = (visibleFrame.maxY - height - FloatingTimerMetrics.screenMargin).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    public func show(snapshot: FloatingTimerSnapshot) {
        pillView.render(snapshot: snapshot)
        if !hasPositioned {
            let targetFrame = Self.topRightFrame(in: screenFrameProvider())
            setFrame(targetFrame, display: false)
            hasPositioned = true
        }
        if ordersOnScreen {
            orderFrontRegardless()
        }
        isShown = true
    }

    public func update(snapshot: FloatingTimerSnapshot) {
        pillView.render(snapshot: snapshot)
    }

    public func hide() {
        guard isShown else { return }
        if ordersOnScreen {
            orderOut(nil)
        }
        isShown = false
    }

    private static func defaultVisibleFrame() -> NSRect {
        let screen = NSScreen.main ?? NSScreen.screens.first
        return screen?.visibleFrame
            ?? NSRect(
                x: 0,
                y: 0,
                width: FloatingTimerMetrics.fallbackScreenWidth,
                height: FloatingTimerMetrics.fallbackScreenHeight
            )
    }
}

/// Space Black Matte draggable pill content with monospaced-digit readout, controls, and champagne progress bar.
@MainActor
private final class FloatingTimerPillView: NSView {
    private let clockLabel = NSTextField(labelWithString: "25:00")
    private let subtitleLabel = NSTextField(labelWithString: "Focus 25m")
    private let playPauseButton = NSButton()
    private let extend1mButton = NSButton()
    private let extend5mButton = NSButton()
    private let modeOrLapButton = NSButton()
    private let resetButton = NSButton()
    private let hideButton = NSButton()
    private let progressTrack = NSView()
    private let progressFill = NSView()
    private var currentProgress: CGFloat = 0

    var onTogglePlayPause: (@MainActor () -> Void)?
    var onExtend1m: (@MainActor () -> Void)?
    var onExtend5m: (@MainActor () -> Void)?
    var onReset: (@MainActor () -> Void)?
    var onModeOrLap: (@MainActor () -> Void)?
    var onHide: (@MainActor () -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = FloatingTimerMetrics.pillCornerRadius
        layer?.borderWidth = FloatingTimerMetrics.borderWidth
        layer?.backgroundColor = FloatingTimerMetrics.pillBackground(for: self)
        layer?.borderColor = FloatingTimerMetrics.pillBorder(for: self)

        clockLabel.font = FloatingTimerMetrics.clockFont
        clockLabel.textColor = FloatingTimerMetrics.primaryTextColor
        clockLabel.alignment = .left

        subtitleLabel.font = FloatingTimerMetrics.subtitleFont
        subtitleLabel.textColor = FloatingTimerMetrics.secondaryTextColor
        subtitleLabel.lineBreakMode = .byTruncatingTail
        subtitleLabel.alignment = .left

        configureControlButton(playPauseButton, action: #selector(handleTogglePlayPause))
        playPauseButton.imagePosition = .imageOnly
        playPauseButton.setAccessibilityIdentifier("flash.floatingtimer.playpause")

        configureTextButton(extend1mButton, title: "+1m", action: #selector(handleExtend1m))
        extend1mButton.setAccessibilityIdentifier("flash.floatingtimer.extend1m")
        extend1mButton.setAccessibilityLabel("Add 1 Minute")

        configureTextButton(extend5mButton, title: "+5m", action: #selector(handleExtend5m))
        extend5mButton.setAccessibilityIdentifier("flash.floatingtimer.extend5m")
        extend5mButton.setAccessibilityLabel("Add 5 Minutes")

        configureTextButton(modeOrLapButton, title: "SW", action: #selector(handleModeOrLap))
        modeOrLapButton.setAccessibilityIdentifier("flash.floatingtimer.mode")

        configureControlButton(resetButton, action: #selector(handleReset))
        resetButton.imagePosition = .imageOnly
        resetButton.image = symbolImage(named: "arrow.counterclockwise", description: "Reset Timer")
        resetButton.contentTintColor = FloatingTimerMetrics.primaryTextColor
        resetButton.setAccessibilityIdentifier("flash.floatingtimer.reset")
        resetButton.setAccessibilityLabel("Reset Timer")

        configureControlButton(hideButton, action: #selector(handleHide))
        hideButton.imagePosition = .imageOnly
        hideButton.image = symbolImage(named: "xmark", description: "Hide Timer HUD")
        hideButton.contentTintColor = FloatingTimerMetrics.secondaryTextColor
        hideButton.setAccessibilityIdentifier("flash.floatingtimer.hide")
        hideButton.setAccessibilityLabel("Hide Timer HUD")

        progressTrack.wantsLayer = true
        progressTrack.layer?.cornerRadius = FloatingTimerMetrics.progressBarCornerRadius
        progressTrack.layer?.backgroundColor = FloatingTimerMetrics.progressTrackColor(for: self)

        progressFill.wantsLayer = true
        progressFill.layer?.cornerRadius = FloatingTimerMetrics.progressBarCornerRadius
        progressFill.layer?.backgroundColor = FloatingTimerMetrics.champagneProgressColor.cgColor

        addSubview(clockLabel)
        addSubview(subtitleLabel)
        addSubview(playPauseButton)
        addSubview(extend1mButton)
        addSubview(extend5mButton)
        addSubview(modeOrLapButton)
        addSubview(resetButton)
        addSubview(hideButton)
        addSubview(progressTrack)
        progressTrack.addSubview(progressFill)
        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: FloatingTimerSnapshot) {
        clockLabel.stringValue = snapshot.readout
        switch snapshot.mode {
        case .countdown:
            subtitleLabel.stringValue = snapshot.state == .completed ? "Done" : snapshot.label
        case .stopwatch:
            if snapshot.lapCount == 0 {
                subtitleLabel.stringValue = "Stopwatch"
            } else {
                subtitleLabel.stringValue = snapshot.lapCount == 1 ? "1 lap" : "\(snapshot.lapCount) laps"
            }
        }

        let playSymbol = snapshot.isRunning ? "pause.fill" : "play.fill"
        let playLabel = snapshot.isRunning ? "Pause Timer" : "Start Timer"
        playPauseButton.image = symbolImage(named: playSymbol, description: playLabel)
        playPauseButton.contentTintColor = FloatingTimerMetrics.primaryTextColor
        playPauseButton.setAccessibilityLabel(playLabel)

        let isCountdown = snapshot.mode == .countdown
        extend1mButton.isHidden = !isCountdown
        extend5mButton.isHidden = !isCountdown

        let modeTitle = isCountdown ? "SW" : (snapshot.isRunning ? "Lap" : "CD")
        modeOrLapButton.attributedTitle = styledButtonTitle(modeTitle)
        modeOrLapButton.setAccessibilityLabel(isCountdown ? "Switch to Stopwatch" : "Record Lap or Switch Mode")

        currentProgress = CGFloat(snapshot.progress01)
        let barColor =
            snapshot.state == .completed
            ? FloatingTimerMetrics.completedAccentColor.cgColor
            : FloatingTimerMetrics.champagneProgressColor.cgColor
        progressFill.layer?.backgroundColor = barColor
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
        button.layer?.cornerRadius = FloatingTimerMetrics.controlCornerRadius
        button.layer?.backgroundColor = FloatingTimerMetrics.controlBackground(for: self)
        button.target = self
        button.action = action
    }

    private func configureTextButton(_ button: NSButton, title: String, action: Selector) {
        configureControlButton(button, action: action)
        button.attributedTitle = styledButtonTitle(title)
    }

    private func styledButtonTitle(_ title: String) -> NSAttributedString {
        NSAttributedString(
            string: title,
            attributes: [
                .font: FloatingTimerMetrics.controlFont,
                .foregroundColor: FloatingTimerMetrics.primaryTextColor,
            ]
        )
    }

    private func symbolImage(named name: String, description: String) -> NSImage? {
        NSImage(systemSymbolName: name, accessibilityDescription: description)?
            .withSymbolConfiguration(FloatingTimerMetrics.buttonSymbolConfig)
    }

    private func layoutSubviews() {
        let trackWidth = max(
            FloatingTimerMetrics.minClockWidth,
            bounds.width - FloatingTimerMetrics.horizontalPadding * FloatingTimerMetrics.halfDivisor
        )
        progressTrack.frame = NSRect(
            x: FloatingTimerMetrics.horizontalPadding,
            y: FloatingTimerMetrics.progressBarBottomInset,
            width: trackWidth,
            height: FloatingTimerMetrics.progressBarHeight
        )
        progressFill.frame = NSRect(
            x: 0,
            y: 0,
            width: (trackWidth * currentProgress).rounded(),
            height: FloatingTimerMetrics.progressBarHeight
        )

        let contentTop = progressTrack.frame.maxY + FloatingTimerMetrics.progressBarBottomInset
        let contentHeight = bounds.height - contentTop
        let controlOffset = (contentHeight - FloatingTimerMetrics.controlHeight) / FloatingTimerMetrics.halfDivisor
        let controlY = (contentTop + controlOffset).rounded()

        var cursorX = bounds.width - FloatingTimerMetrics.horizontalPadding
        cursorX -= FloatingTimerMetrics.iconButtonWidth
        hideButton.frame = NSRect(
            x: cursorX,
            y: controlY,
            width: FloatingTimerMetrics.iconButtonWidth,
            height: FloatingTimerMetrics.controlHeight
        )

        cursorX -= FloatingTimerMetrics.itemSpacing + FloatingTimerMetrics.iconButtonWidth
        resetButton.frame = NSRect(
            x: cursorX,
            y: controlY,
            width: FloatingTimerMetrics.iconButtonWidth,
            height: FloatingTimerMetrics.controlHeight
        )

        cursorX -= FloatingTimerMetrics.itemSpacing + FloatingTimerMetrics.modeButtonWidth
        modeOrLapButton.frame = NSRect(
            x: cursorX,
            y: controlY,
            width: FloatingTimerMetrics.modeButtonWidth,
            height: FloatingTimerMetrics.controlHeight
        )

        if !extend5mButton.isHidden {
            cursorX -= FloatingTimerMetrics.itemSpacing + FloatingTimerMetrics.extendButtonWidth
            extend5mButton.frame = NSRect(
                x: cursorX,
                y: controlY,
                width: FloatingTimerMetrics.extendButtonWidth,
                height: FloatingTimerMetrics.controlHeight
            )
            cursorX -= FloatingTimerMetrics.itemSpacing + FloatingTimerMetrics.extendButtonWidth
            extend1mButton.frame = NSRect(
                x: cursorX,
                y: controlY,
                width: FloatingTimerMetrics.extendButtonWidth,
                height: FloatingTimerMetrics.controlHeight
            )
        }

        cursorX -= FloatingTimerMetrics.itemSpacing + FloatingTimerMetrics.iconButtonWidth
        playPauseButton.frame = NSRect(
            x: cursorX,
            y: controlY,
            width: FloatingTimerMetrics.iconButtonWidth,
            height: FloatingTimerMetrics.controlHeight
        )

        let textX = FloatingTimerMetrics.horizontalPadding
        let textWidth = max(FloatingTimerMetrics.minClockWidth, cursorX - FloatingTimerMetrics.itemSpacing - textX)
        clockLabel.sizeToFit()
        subtitleLabel.sizeToFit()
        let totalTextHeight = clockLabel.frame.height + FloatingTimerMetrics.subtitleGap + subtitleLabel.frame.height
        let textBottom = (contentTop + (contentHeight - totalTextHeight) / FloatingTimerMetrics.halfDivisor).rounded()
        subtitleLabel.frame = NSRect(x: textX, y: textBottom, width: textWidth, height: subtitleLabel.frame.height)
        clockLabel.frame = NSRect(
            x: textX,
            y: subtitleLabel.frame.maxY + FloatingTimerMetrics.subtitleGap,
            width: textWidth,
            height: clockLabel.frame.height
        )
    }

    @objc private func handleTogglePlayPause() { onTogglePlayPause?() }
    @objc private func handleExtend1m() { onExtend1m?() }
    @objc private func handleExtend5m() { onExtend5m?() }
    @objc private func handleReset() { onReset?() }
    @objc private func handleModeOrLap() { onModeOrLap?() }
    @objc private func handleHide() { onHide?() }
}

/// Live driver owning the lazy draggable `FloatingTimerOverlayPanel` and the active-only 100ms `Timer`.
@MainActor
public final class LiveFloatingTimerDriver: FloatingTimerDriver {
    public private(set) var panel: FloatingTimerOverlayPanel?
    private var tickTimer: Timer?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool

    public var onTogglePlayPause: (@MainActor () -> Void)?
    public var onExtend1m: (@MainActor () -> Void)?
    public var onExtend5m: (@MainActor () -> Void)?
    public var onReset: (@MainActor () -> Void)?
    public var onModeOrLap: (@MainActor () -> Void)?
    public var onHide: (@MainActor () -> Void)?
    public var onTick: (@MainActor () -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public var isTicking: Bool {
        tickTimer != nil
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
    }

    public func show(snapshot: FloatingTimerSnapshot) {
        let target = ensurePanel()
        target.show(snapshot: snapshot)
    }

    public func update(snapshot: FloatingTimerSnapshot) {
        panel?.update(snapshot: snapshot)
    }

    public func hide() {
        setTicking(false)
        panel?.hide()
    }

    public func setTicking(_ active: Bool) {
        if active {
            guard tickTimer == nil else { return }
            let timer = Timer.scheduledTimer(
                withTimeInterval: FloatingTimerMetrics.tickInterval,
                repeats: true
            ) { [weak self] _ in
                if Thread.isMainThread {
                    MainActor.assumeIsolated {
                        self?.onTick?()
                    }
                } else {
                    Task { @MainActor [weak self] in
                        self?.onTick?()
                    }
                }
            }
            timer.tolerance = FloatingTimerMetrics.tickTolerance
            tickTimer = timer
        } else {
            tickTimer?.invalidate()
            tickTimer = nil
        }
    }

    private func ensurePanel() -> FloatingTimerOverlayPanel {
        if let panel {
            return panel
        }
        let created = FloatingTimerOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onTogglePlayPause = { [weak self] in self?.onTogglePlayPause?() }
        created.onExtend1m = { [weak self] in self?.onExtend1m?() }
        created.onExtend5m = { [weak self] in self?.onExtend5m?() }
        created.onReset = { [weak self] in self?.onReset?() }
        created.onModeOrLap = { [weak self] in self?.onModeOrLap?() }
        created.onHide = { [weak self] in self?.onHide?() }
        panel = created
        return created
    }
}

/// Headless recording driver used in `--system-runner record` and logic tests with zero timers or windows.
@MainActor
public final class RecordingFloatingTimerDriver: FloatingTimerDriver {
    public private(set) var isShown = false
    public private(set) var isTicking = false
    public private(set) var showCount = 0
    public private(set) var updateCount = 0
    public private(set) var hideCount = 0
    public private(set) var tickingHistory: [Bool] = []
    public private(set) var lastSnapshot: FloatingTimerSnapshot?

    public var onTogglePlayPause: (@MainActor () -> Void)?
    public var onExtend1m: (@MainActor () -> Void)?
    public var onExtend5m: (@MainActor () -> Void)?
    public var onReset: (@MainActor () -> Void)?
    public var onModeOrLap: (@MainActor () -> Void)?
    public var onHide: (@MainActor () -> Void)?
    public var onTick: (@MainActor () -> Void)?

    public init() {}

    public func show(snapshot: FloatingTimerSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func update(snapshot: FloatingTimerSnapshot) {
        updateCount += 1
        lastSnapshot = snapshot
    }

    public func hide() {
        isShown = false
        isTicking = false
        hideCount += 1
    }

    public func setTicking(_ active: Bool) {
        isTicking = active
        tickingHistory.append(active)
    }
}
