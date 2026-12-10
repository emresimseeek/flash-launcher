import AppKit
import Foundation

/// Full-screen translucent Space Black Matte calm break curtain covering one `NSScreen`.
/// Primary screen panel displays the animated champagne breathing ring, `MM:SS` countdown,
/// progress bar, `+30s`, and `Skip (Esc)` buttons; secondary screens display a calm veil.
@MainActor
public final class BreakCurtainPanel: NSPanel {
    public let isPrimaryScreen: Bool
    private let ordersOnScreen: Bool
    private let cardView: BreakCurtainCardView?
    private let secondaryHintView: BreakCurtainSecondaryView?
    public private(set) var surfaceFrame: NSRect
    public private(set) var isShown = false
    /// Counts the times the panel decided to order itself front, so tests can prove that the 20 Hz countdown
    /// ticks never reorder the window.
    public private(set) var orderFrontCount = 0
    /// Counts the times the primary panel decided to take key status back, so tests can prove a tick restores
    /// Esc-to-skip without ordering the window front again.
    public private(set) var keyReassertCount = 0

    public var onExtend: (@MainActor () -> Void)? {
        get { cardView?.onExtend }
        set { cardView?.onExtend = newValue }
    }

    public var onSkip: (@MainActor () -> Void)? {
        didSet { cardView?.onSkip = onSkip }
    }

    public init(contentRect: NSRect, isPrimaryScreen: Bool, ordersOnScreen: Bool = true) {
        self.isPrimaryScreen = isPrimaryScreen
        self.ordersOnScreen = ordersOnScreen
        self.surfaceFrame = contentRect
        let localBounds = NSRect(origin: .zero, size: contentRect.size)
        if isPrimaryScreen {
            let host = BreakCurtainCardView(frame: localBounds)
            self.cardView = host
            self.secondaryHintView = nil
        } else {
            self.cardView = nil
            self.secondaryHintView = BreakCurtainSecondaryView(frame: localBounds)
        }
        super.init(
            contentRect: contentRect,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        level = .screenSaver
        hidesOnDeactivate = false
        ignoresMouseEvents = !isPrimaryScreen
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        isOpaque = false
        backgroundColor = BreakCurtainMetrics.curtainColor
        hasShadow = false
        isReleasedWhenClosed = false
        isMovable = false
        animationBehavior = .none
        setAccessibilityIdentifier(
            isPrimaryScreen ? "flash.breakcurtain.primary" : "flash.breakcurtain.secondary"
        )
        setAccessibilityLabel("Calm Break Curtain")
        contentView = cardView ?? secondaryHintView
    }

    public override var canBecomeKey: Bool { isPrimaryScreen }
    public override var canBecomeMain: Bool { false }

    public override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
        frameRect
    }

    public override func cancelOperation(_ sender: Any?) {
        onSkip?()
    }

    public override func keyDown(with event: NSEvent) {
        if event.keyCode == BreakCurtainMetrics.escKeyCode {
            onSkip?()
            return
        }
        super.keyDown(with: event)
    }

    public func render(snapshot: BreakCurtainSnapshot, frame newFrame: NSRect) {
        surfaceFrame = newFrame
        if frame != newFrame {
            setFrame(newFrame, display: false)
        }
        cardView?.frame = NSRect(origin: .zero, size: newFrame.size)
        secondaryHintView?.frame = NSRect(origin: .zero, size: newFrame.size)
        refreshContent(snapshot: snapshot)
        if !isShown {
            orderFrontCount += 1
            if ordersOnScreen {
                if isPrimaryScreen {
                    makeKeyAndOrderFront(nil)
                } else {
                    orderFrontRegardless()
                }
            }
        }
        isShown = true
    }

    /// Redraws the countdown, ring and hint only; the frame and the window order change only through
    /// `render(snapshot:frame:)` on show and on a display change.
    public func refreshContent(snapshot: BreakCurtainSnapshot) {
        cardView?.render(snapshot: snapshot)
        secondaryHintView?.render(snapshot: snapshot)
    }

    /// Takes key status back after a click on a click-through secondary curtain or Cmd-Tab gave it to another
    /// app, so Esc keeps skipping. Unlike `makeKeyAndOrderFront(_:)`, `makeKey()` does not move the panel in the
    /// screen list, and a tick that finds the panel still key does nothing.
    public func reassertKeyIfNeeded() {
        guard Self.needsKeyReassert(isPrimaryScreen: isPrimaryScreen, isShown: isShown, isKey: isKeyWindow) else {
            return
        }
        keyReassertCount += 1
        if ordersOnScreen {
            makeKey()
        }
    }

    /// Only the shown primary panel can become key, and only a panel that lost key needs it back.
    static func needsKeyReassert(isPrimaryScreen: Bool, isShown: Bool, isKey: Bool) -> Bool {
        isPrimaryScreen && isShown && !isKey
    }

    public func tearDown() {
        isShown = false
        onExtend = nil
        onSkip = nil
        if ordersOnScreen {
            orderOut(nil)
            close()
        }
    }
}

/// Animated champagne breathing ring drawn with `NSBezierPath` inside the primary break card.
@MainActor
private final class BreathingRingView: NSView {
    private var expansion01: CGFloat = 0

    override var isOpaque: Bool { false }

    func setExpansion(_ value: Double) {
        let clamped = CGFloat(min(max(value, BreakCurtainMetrics.unitZero), BreakCurtainMetrics.unitFull))
        guard expansion01 != clamped else { return }
        expansion01 = clamped
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        let minR = BreakCurtainMetrics.ringMinRadius
        let maxR = BreakCurtainMetrics.ringMaxRadius
        let radius = minR + (maxR - minR) * expansion01
        let diameter = radius * BreakCurtainMetrics.ringDiameterMultiplier
        let ovalRect = NSRect(
            x: bounds.midX - radius,
            y: bounds.midY - radius,
            width: diameter,
            height: diameter
        )

        BreakCurtainMetrics.ringFillColor.setFill()
        NSBezierPath(ovalIn: ovalRect).fill()

        let haloPath = NSBezierPath(ovalIn: ovalRect)
        haloPath.lineWidth = BreakCurtainMetrics.ringHaloStrokeWidth
        BreakCurtainMetrics.ringHaloColor.setStroke()
        haloPath.stroke()

        let ringPath = NSBezierPath(ovalIn: ovalRect)
        ringPath.lineWidth = BreakCurtainMetrics.ringStrokeWidth
        BreakCurtainMetrics.ringStrokeColor.setStroke()
        ringPath.stroke()
    }
}

/// Primary screen curtain root hosting the centered Space Black Matte breathing card.
@MainActor
private final class BreakCurtainCardView: NSView {
    private let card = NSView()
    private let phaseLabel = NSTextField(labelWithString: "Inhale")
    private let ringView = BreathingRingView()
    private let timerLabel = NSTextField(labelWithString: "00:20")
    private let guidanceLabel = NSTextField(labelWithString: "")
    private let progressTrack = NSView()
    private let progressFill = NSView()
    private let extendButton = NSButton()
    private let skipButton = NSButton()
    private var currentProgress01: CGFloat = 0

    var onExtend: (@MainActor () -> Void)?
    var onSkip: (@MainActor () -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true

        card.wantsLayer = true
        card.layer?.cornerRadius = BreakCurtainMetrics.cardCornerRadius
        card.layer?.borderWidth = BreakCurtainMetrics.borderWidth
        card.layer?.backgroundColor = BreakCurtainMetrics.cardBackground(for: self)
        card.layer?.borderColor = BreakCurtainMetrics.cardBorder(for: self)

        phaseLabel.font = BreakCurtainMetrics.phaseFont
        phaseLabel.textColor = BreakCurtainMetrics.primaryTextColor
        phaseLabel.alignment = .center

        timerLabel.font = BreakCurtainMetrics.timerFont
        timerLabel.textColor = BreakCurtainMetrics.primaryTextColor
        timerLabel.alignment = .center

        guidanceLabel.font = BreakCurtainMetrics.subtitleFont
        guidanceLabel.textColor = BreakCurtainMetrics.secondaryTextColor
        guidanceLabel.alignment = .center
        guidanceLabel.lineBreakMode = .byTruncatingTail

        progressTrack.wantsLayer = true
        progressTrack.layer?.cornerRadius = BreakCurtainMetrics.progressCornerRadius
        progressTrack.layer?.backgroundColor = BreakCurtainMetrics.trackBackground(for: self)

        progressFill.wantsLayer = true
        progressFill.layer?.cornerRadius = BreakCurtainMetrics.progressCornerRadius
        progressFill.layer?.backgroundColor = BreakCurtainMetrics.progressFillColor

        configureButton(extendButton, title: "+30s", action: #selector(handleExtend))
        configureButton(skipButton, title: "Skip (Esc)", action: #selector(handleSkip))

        addSubview(card)
        card.addSubview(phaseLabel)
        card.addSubview(ringView)
        card.addSubview(timerLabel)
        card.addSubview(guidanceLabel)
        card.addSubview(progressTrack)
        progressTrack.addSubview(progressFill)
        card.addSubview(extendButton)
        card.addSubview(skipButton)
        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: BreakCurtainSnapshot) {
        phaseLabel.stringValue = snapshot.breathing.phase.cueLabel
        ringView.setExpansion(snapshot.breathing.ringExpansion01)
        timerLabel.stringValue = snapshot.remainingFormatted
        guidanceLabel.stringValue = snapshot.preset.guidanceText
        currentProgress01 = CGFloat(
            min(max(snapshot.progress01, BreakCurtainMetrics.unitZero), BreakCurtainMetrics.unitFull)
        )
        layoutSubviews()
    }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private func configureButton(_ button: NSButton, title: String, action: Selector) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = BreakCurtainMetrics.buttonCornerRadius
        button.layer?.borderWidth = BreakCurtainMetrics.borderWidth
        button.layer?.borderColor = BreakCurtainMetrics.cardBorder(for: self)
        button.layer?.backgroundColor = BreakCurtainMetrics.surfaceBackground(for: self)
        button.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: BreakCurtainMetrics.controlFont,
                .foregroundColor: BreakCurtainMetrics.primaryTextColor,
            ]
        )
        button.target = self
        button.action = action
    }

    private func layoutSubviews() {
        let cardW = BreakCurtainMetrics.cardWidth
        let cardH = BreakCurtainMetrics.cardHeight
        let cardX = ((bounds.width - cardW) / BreakCurtainMetrics.halfDivisor).rounded()
        let cardY = ((bounds.height - cardH) / BreakCurtainMetrics.halfDivisor).rounded()
        card.frame = NSRect(x: cardX, y: cardY, width: cardW, height: cardH)

        let pad = BreakCurtainMetrics.padding
        let innerW = cardW - pad * BreakCurtainMetrics.halfDivisor

        phaseLabel.sizeToFit()
        let phaseY = cardH - pad - phaseLabel.frame.height
        phaseLabel.frame = NSRect(x: pad, y: phaseY, width: innerW, height: phaseLabel.frame.height)

        let ringSize = BreakCurtainMetrics.ringBoxSize
        let ringX = ((cardW - ringSize) / BreakCurtainMetrics.halfDivisor).rounded()
        let ringY = phaseY - BreakCurtainMetrics.smallGap - ringSize
        ringView.frame = NSRect(x: ringX, y: ringY, width: ringSize, height: ringSize)

        timerLabel.sizeToFit()
        let timerY = ringY - BreakCurtainMetrics.smallGap - timerLabel.frame.height
        timerLabel.frame = NSRect(x: pad, y: timerY, width: innerW, height: timerLabel.frame.height)

        guidanceLabel.sizeToFit()
        let guideY = timerY - BreakCurtainMetrics.smallGap - guidanceLabel.frame.height
        guidanceLabel.frame = NSRect(x: pad, y: guideY, width: innerW, height: guidanceLabel.frame.height)

        let trackW = min(BreakCurtainMetrics.progressWidth, innerW)
        let trackH = BreakCurtainMetrics.progressHeight
        let trackX = ((cardW - trackW) / BreakCurtainMetrics.halfDivisor).rounded()
        let trackY = guideY - BreakCurtainMetrics.rowGap - trackH
        progressTrack.frame = NSRect(x: trackX, y: trackY, width: trackW, height: trackH)
        progressFill.frame = NSRect(x: 0, y: 0, width: (trackW * currentProgress01).rounded(), height: trackH)

        let btnW = BreakCurtainMetrics.buttonWidth
        let btnH = BreakCurtainMetrics.buttonHeight
        let gap = BreakCurtainMetrics.buttonGap
        let totalButtonsW = btnW * BreakCurtainMetrics.halfDivisor + gap
        let btnStartX = ((cardW - totalButtonsW) / BreakCurtainMetrics.halfDivisor).rounded()
        let btnY = pad
        extendButton.frame = NSRect(x: btnStartX, y: btnY, width: btnW, height: btnH)
        skipButton.frame = NSRect(x: btnStartX + btnW + gap, y: btnY, width: btnW, height: btnH)
    }

    @objc private func handleExtend() { onExtend?() }
    @objc private func handleSkip() { onSkip?() }
}

/// Minimal calm hint shown centered on secondary display curtains.
@MainActor
private final class BreakCurtainSecondaryView: NSView {
    private let hintLabel = NSTextField(labelWithString: "Calm Break \u{00B7} Press Esc to skip")

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        hintLabel.font = BreakCurtainMetrics.hintFont
        hintLabel.textColor = BreakCurtainMetrics.tertiaryTextColor
        hintLabel.alignment = .center
        addSubview(hintLabel)
        layoutHint()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: BreakCurtainSnapshot) {
        hintLabel.stringValue =
            "\(snapshot.breathing.phase.cueLabel) \u{00B7} \(snapshot.remainingFormatted) \u{00B7} Esc to skip"
        layoutHint()
    }

    override func layout() {
        super.layout()
        layoutHint()
    }

    private func layoutHint() {
        let w = BreakCurtainMetrics.secondaryHintWidth
        let h = BreakCurtainMetrics.secondaryHintHeight
        hintLabel.frame = NSRect(
            x: ((bounds.width - w) / BreakCurtainMetrics.halfDivisor).rounded(),
            y: ((bounds.height - h) / BreakCurtainMetrics.halfDivisor).rounded(),
            width: w,
            height: h
        )
    }
}

/// Multi-monitor calm break curtain driver creating one `BreakCurtainPanel` per attached display,
/// observing `NSApplication.didChangeScreenParametersNotification`, running an active-only tick timer,
/// and listening for local `Esc` presses. Holds zero panels, zero timers, and zero observers while off.
@MainActor
public final class MultiScreenBreakCurtainDriver: BreakCurtainDriver {
    public private(set) var windows: [BreakCurtainPanel] = []
    private let screenFramesProvider: @MainActor () -> [NSRect]
    private let notificationCenter: NotificationCenter
    private let ordersOnScreen: Bool
    private let startsTimer: Bool
    private let installsKeyMonitor: Bool
    private var tickTimer: Timer?
    private var localKeyMonitor: Any?
    private var screenObserver: NSObjectProtocol?
    private var lastSnapshot: BreakCurtainSnapshot?

    public var onTick: (@MainActor () -> Void)?
    public var onExtend: (@MainActor () -> Void)?
    public var onSkip: (@MainActor () -> Void)?

    public var isActive: Bool {
        lastSnapshot?.isActive == true && !windows.isEmpty
    }

    public var overlayCount: Int {
        windows.count
    }

    public var hasActiveTimer: Bool {
        tickTimer != nil
    }

    public var hasScreenObserver: Bool {
        screenObserver != nil
    }

    public var hasKeyMonitor: Bool {
        localKeyMonitor != nil
    }

    public init(
        screenFramesProvider: (@MainActor () -> [NSRect])? = nil,
        notificationCenter: NotificationCenter = .default,
        ordersOnScreen: Bool = true,
        startsTimer: Bool = true,
        installsKeyMonitor: Bool = true
    ) {
        self.screenFramesProvider = screenFramesProvider ?? { NSScreen.screens.map(\.frame) }
        self.notificationCenter = notificationCenter
        self.ordersOnScreen = ordersOnScreen
        self.startsTimer = startsTimer
        self.installsKeyMonitor = installsKeyMonitor
    }

    public func showOrUpdate(snapshot: BreakCurtainSnapshot) {
        guard snapshot.isActive else {
            tearDown()
            return
        }
        lastSnapshot = snapshot
        installScreenObserverIfNeeded()
        installKeyMonitorIfNeeded()
        startTickTimerIfNeeded()
        // Displays change only through the screen-parameters observer, so ticks, extends and preset switches
        // skip the screen query and the reorder.
        if windows.isEmpty {
            reconcileWindows(snapshot: snapshot)
        } else {
            for window in windows {
                window.refreshContent(snapshot: snapshot)
            }
            // The secondary curtains are click-through, so a click there or Cmd-Tab hands key to another app;
            // taking it back here keeps the "Esc to skip" promise without ordering the panel front again.
            windows.first?.reassertKeyIfNeeded()
        }
    }

    public func tearDown() {
        lastSnapshot = nil
        tickTimer?.invalidate()
        tickTimer = nil
        if let localKeyMonitor {
            NSEvent.removeMonitor(localKeyMonitor)
            self.localKeyMonitor = nil
        }
        if let screenObserver {
            notificationCenter.removeObserver(screenObserver)
            self.screenObserver = nil
        }
        for window in windows {
            window.tearDown()
        }
        windows.removeAll()
    }

    /// Re-synchronizes curtain panels against attached screen frames when active.
    public func syncScreens() {
        guard let snapshot = lastSnapshot, snapshot.isActive else { return }
        reconcileWindows(snapshot: snapshot)
    }

    private func reconcileWindows(snapshot: BreakCurtainSnapshot) {
        let frames = screenFramesProvider()
        while windows.count > frames.count {
            let extra = windows.removeLast()
            extra.tearDown()
        }
        while windows.count < frames.count {
            let idx = windows.count
            let panel = BreakCurtainPanel(
                contentRect: frames[idx],
                isPrimaryScreen: idx == 0,
                ordersOnScreen: ordersOnScreen
            )
            panel.onExtend = { [weak self] in self?.onExtend?() }
            panel.onSkip = { [weak self] in self?.onSkip?() }
            windows.append(panel)
        }
        for (window, rect) in zip(windows, frames) {
            window.render(snapshot: snapshot, frame: rect)
        }
    }

    private func startTickTimerIfNeeded() {
        guard startsTimer, tickTimer == nil else { return }
        tickTimer = Timer.scheduledTimer(
            withTimeInterval: BreakCurtainMetrics.tickIntervalSeconds,
            repeats: true
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.onTick?()
            }
        }
    }

    private func installKeyMonitorIfNeeded() {
        guard installsKeyMonitor, localKeyMonitor == nil else { return }
        localKeyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard event.keyCode == BreakCurtainMetrics.escKeyCode else {
                return event
            }
            MainActor.assumeIsolated {
                self?.onSkip?()
            }
            return nil
        }
    }

    private func installScreenObserverIfNeeded() {
        guard screenObserver == nil else { return }
        screenObserver = notificationCenter.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: nil
        ) { [weak self] _ in
            if Thread.isMainThread {
                MainActor.assumeIsolated {
                    self?.syncScreens()
                }
            } else {
                Task { @MainActor [weak self] in
                    self?.syncScreens()
                }
            }
        }
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites.
@MainActor
public final class RecordingBreakCurtainDriver: BreakCurtainDriver {
    public private(set) var isActive = false
    public private(set) var overlayCount = 0
    public private(set) var updateCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var lastSnapshot: BreakCurtainSnapshot?
    public var simulatedScreenCount = 1

    public var onTick: (@MainActor () -> Void)?
    public var onExtend: (@MainActor () -> Void)?
    public var onSkip: (@MainActor () -> Void)?

    public init() {}

    public func showOrUpdate(snapshot: BreakCurtainSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        if snapshot.isActive {
            isActive = true
            overlayCount = simulatedScreenCount
        } else {
            isActive = false
            overlayCount = 0
        }
    }

    public func tearDown() {
        isActive = false
        overlayCount = 0
        tearDownCount += 1
    }
}
