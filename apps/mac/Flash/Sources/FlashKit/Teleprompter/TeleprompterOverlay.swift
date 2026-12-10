import AppKit
import Foundation

/// Top-center webcam-aligned, draggable, non-activating Space Black Matte teleprompter `NSPanel`.
/// Displays readable script text with a subtle top reading eye-line band and compact control bar.
@MainActor
public final class TeleprompterOverlayPanel: NSPanel {
    private let contentViewBox: TeleprompterContentView
    private let ordersOnScreen: Bool
    private var hasPositioned = false
    public private(set) var isShown = false
    /// Counts the times the panel decided to order itself front, so tests can prove that the 60 Hz scroll
    /// ticks only re-render content and never cost a WindowServer reorder.
    public private(set) var orderFrontCount = 0
    public var screenFrameProvider: @MainActor () -> NSRect

    public var onTogglePlayPause: (@MainActor () -> Void)? {
        get { contentViewBox.onTogglePlayPause }
        set { contentViewBox.onTogglePlayPause = newValue }
    }

    public var onAdjustSpeed: (@MainActor (CGFloat) -> Void)? {
        get { contentViewBox.onAdjustSpeed }
        set { contentViewBox.onAdjustSpeed = newValue }
    }

    public var onAdjustFontSize: (@MainActor (CGFloat) -> Void)? {
        get { contentViewBox.onAdjustFontSize }
        set { contentViewBox.onAdjustFontSize = newValue }
    }

    public var onReset: (@MainActor () -> Void)? {
        get { contentViewBox.onReset }
        set { contentViewBox.onReset = newValue }
    }

    public var onPasteScript: (@MainActor () -> Void)? {
        get { contentViewBox.onPasteScript }
        set { contentViewBox.onPasteScript = newValue }
    }

    public var onClose: (@MainActor () -> Void)? {
        get { contentViewBox.onClose }
        set { contentViewBox.onClose = newValue }
    }

    public var onMetricsChanged: (@MainActor (_ contentHeightPt: CGFloat, _ viewportHeightPt: CGFloat) -> Void)? {
        get { contentViewBox.onMetricsChanged }
        set { contentViewBox.onMetricsChanged = newValue }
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
            width: TeleprompterMetrics.panelWidth,
            height: TeleprompterMetrics.panelHeight
        )
        self.contentViewBox = TeleprompterContentView(frame: NSRect(origin: .zero, size: initialRect.size))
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
        setAccessibilityIdentifier("flash.teleprompter.panel")
        setAccessibilityLabel("Floating Teleprompter")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public func showOrUpdate(snapshot: TeleprompterSnapshot) {
        contentViewBox.render(snapshot: snapshot)
        if !hasPositioned {
            setFrame(TeleprompterModel.topCenterCameraFrame(in: screenFrameProvider()), display: false)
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
                width: TeleprompterMetrics.fallbackScreenWidth,
                height: TeleprompterMetrics.fallbackScreenHeight
            )
    }
}

/// Non-interactive reading eye-line overlay band so clicks pass through to controls or drag.
@MainActor
private final class TeleprompterFocusBandView: NSView {
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

/// Space Black Matte teleprompter content view with smooth `NSScrollView`/`NSTextView` and controls.
@MainActor
private final class TeleprompterContentView: NSView {
    private let scrollView = NSScrollView()
    private let textView = NSTextView()
    private let focusBand = TeleprompterFocusBandView()
    private let focusMarker = TeleprompterFocusBandView()
    private let playButton = NSButton()
    private let slowerButton = NSButton()
    private let fasterButton = NSButton()
    private let smallerFontButton = NSButton()
    private let largerFontButton = NSButton()
    private let resetButton = NSButton()
    private let pasteButton = NSButton()
    private let closeButton = NSButton()
    private let metaLabel = NSTextField(labelWithString: "")

    private var lastRenderedScript: String?
    private var lastRenderedFontSize: CGFloat = 0
    private var lastReportedContentHeight: CGFloat?
    private var lastReportedViewportHeight: CGFloat?

    var onTogglePlayPause: (@MainActor () -> Void)?
    var onAdjustSpeed: (@MainActor (CGFloat) -> Void)?
    var onAdjustFontSize: (@MainActor (CGFloat) -> Void)?
    var onReset: (@MainActor () -> Void)?
    var onPasteScript: (@MainActor () -> Void)?
    var onClose: (@MainActor () -> Void)?
    var onMetricsChanged: (@MainActor (_ contentHeightPt: CGFloat, _ viewportHeightPt: CGFloat) -> Void)?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = TeleprompterMetrics.panelCornerRadius
        layer?.borderWidth = TeleprompterMetrics.borderWidth
        layer?.backgroundColor = TeleprompterMetrics.panelBackground(
            for: self,
            opacity: TeleprompterMetrics.defaultOpacity
        )
        layer?.borderColor = TeleprompterMetrics.panelBorder(for: self)

        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasVerticalScroller = false
        scrollView.hasHorizontalScroller = false

        textView.isEditable = false
        textView.isSelectable = false
        textView.drawsBackground = false
        textView.isVerticallyResizable = true
        textView.isHorizontallyResizable = false
        textView.textContainerInset = NSSize(
            width: TeleprompterMetrics.textInsetX,
            height: TeleprompterMetrics.textInsetY
        )
        textView.textColor = TeleprompterMetrics.primaryTextColor
        textView.font = TeleprompterMetrics.scriptFont(size: TeleprompterMetrics.defaultFontSizePt)
        textView.textContainer?.widthTracksTextView = true
        scrollView.documentView = textView

        focusBand.wantsLayer = true
        focusBand.layer?.backgroundColor = TeleprompterMetrics.focusBandBackground
        focusMarker.wantsLayer = true
        focusMarker.layer?.backgroundColor = TeleprompterMetrics.focusMarkerColor
        focusMarker.layer?.cornerRadius = TeleprompterMetrics.focusMarkerCornerRadius

        configureTextButton(playButton, title: "Play", action: #selector(handleTogglePlayPause))
        configureTextButton(slowerButton, title: "-", action: #selector(handleSlower))
        configureTextButton(fasterButton, title: "+", action: #selector(handleFaster))
        configureTextButton(smallerFontButton, title: "A-", action: #selector(handleSmallerFont))
        configureTextButton(largerFontButton, title: "A+", action: #selector(handleLargerFont))
        configureTextButton(resetButton, title: "Reset", action: #selector(handleReset))
        configureTextButton(pasteButton, title: "Paste Script", action: #selector(handlePaste))

        configureButton(closeButton, action: #selector(handleClose))
        closeButton.imagePosition = .imageOnly
        closeButton.image = NSImage(
            systemSymbolName: "xmark",
            accessibilityDescription: "Hide Teleprompter"
        )?.withSymbolConfiguration(TeleprompterMetrics.buttonSymbolConfig)
        closeButton.contentTintColor = TeleprompterMetrics.secondaryTextColor

        metaLabel.font = TeleprompterMetrics.metaFont
        metaLabel.textColor = TeleprompterMetrics.secondaryTextColor
        metaLabel.alignment = .right
        metaLabel.lineBreakMode = .byTruncatingTail

        addSubview(scrollView)
        addSubview(focusBand)
        focusBand.addSubview(focusMarker)
        addSubview(playButton)
        addSubview(slowerButton)
        addSubview(fasterButton)
        addSubview(smallerFontButton)
        addSubview(largerFontButton)
        addSubview(resetButton)
        addSubview(pasteButton)
        addSubview(metaLabel)
        addSubview(closeButton)
        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: TeleprompterSnapshot) {
        layer?.backgroundColor = TeleprompterMetrics.panelBackground(for: self, opacity: snapshot.opacity)

        let displayScript =
            snapshot.script.isEmpty
            ? "Paste your talking points or click Paste Script to begin."
            : snapshot.script
        let textChanged = lastRenderedScript != displayScript || lastRenderedFontSize != snapshot.fontSizePt
        if textChanged {
            textView.font = TeleprompterMetrics.scriptFont(size: snapshot.fontSizePt)
            textView.textColor =
                snapshot.script.isEmpty
                ? TeleprompterMetrics.tertiaryTextColor
                : TeleprompterMetrics.primaryTextColor
            textView.string = displayScript
            lastRenderedScript = displayScript
            lastRenderedFontSize = snapshot.fontSizePt
            updateTextMetrics()
        }

        scrollView.contentView.scroll(to: NSPoint(x: 0, y: snapshot.scrollOffsetPt))
        scrollView.reflectScrolledClipView(scrollView.contentView)

        playButton.attributedTitle = styledControlTitle(snapshot.isPlaying ? "Pause" : "Play")
        let speedInt = Int(snapshot.speedPtPerSec.rounded())
        metaLabel.stringValue = "\(speedInt) pt/s \u{00B7} \(snapshot.estimatedRemainingFormatted)"
    }

    override func layout() {
        super.layout()
        layoutSubviews()
        updateTextMetrics()
    }

    private func configureButton(_ button: NSButton, action: Selector) {
        button.isBordered = false
        button.bezelStyle = .regularSquare
        button.wantsLayer = true
        button.layer?.cornerRadius = TeleprompterMetrics.buttonCornerRadius
        button.layer?.backgroundColor = TeleprompterMetrics.surfaceBackground(for: self)
        button.target = self
        button.action = action
    }

    private func configureTextButton(_ button: NSButton, title: String, action: Selector) {
        configureButton(button, action: action)
        button.attributedTitle = styledControlTitle(title)
    }

    private func styledControlTitle(_ title: String) -> NSAttributedString {
        NSAttributedString(
            string: title,
            attributes: [
                .font: TeleprompterMetrics.controlFont,
                .foregroundColor: TeleprompterMetrics.primaryTextColor,
            ]
        )
    }

    private func layoutSubviews() {
        let pad = TeleprompterMetrics.padding
        let gap = TeleprompterMetrics.controlGap
        let barY = pad
        let btnH = TeleprompterMetrics.buttonHeight
        let innerWidth = bounds.width - pad * TeleprompterMetrics.halfDivisor

        var x = pad
        playButton.frame = NSRect(x: x, y: barY, width: TeleprompterMetrics.playButtonWidth, height: btnH)
        x += TeleprompterMetrics.playButtonWidth + gap
        slowerButton.frame = NSRect(x: x, y: barY, width: TeleprompterMetrics.smallButtonWidth, height: btnH)
        x += TeleprompterMetrics.smallButtonWidth + gap
        fasterButton.frame = NSRect(x: x, y: barY, width: TeleprompterMetrics.smallButtonWidth, height: btnH)
        x += TeleprompterMetrics.smallButtonWidth + gap
        smallerFontButton.frame = NSRect(x: x, y: barY, width: TeleprompterMetrics.smallButtonWidth, height: btnH)
        x += TeleprompterMetrics.smallButtonWidth + gap
        largerFontButton.frame = NSRect(x: x, y: barY, width: TeleprompterMetrics.smallButtonWidth, height: btnH)
        x += TeleprompterMetrics.smallButtonWidth + gap
        resetButton.frame = NSRect(x: x, y: barY, width: TeleprompterMetrics.resetButtonWidth, height: btnH)
        x += TeleprompterMetrics.resetButtonWidth + gap
        pasteButton.frame = NSRect(x: x, y: barY, width: TeleprompterMetrics.pasteButtonWidth, height: btnH)
        x += TeleprompterMetrics.pasteButtonWidth + gap

        let closeX = bounds.width - pad - TeleprompterMetrics.iconButtonWidth
        closeButton.frame = NSRect(x: closeX, y: barY, width: TeleprompterMetrics.iconButtonWidth, height: btnH)

        metaLabel.sizeToFit()
        let metaWidth = max(0, closeX - gap - x)
        let metaY = barY + ((btnH - metaLabel.frame.height) / TeleprompterMetrics.halfDivisor).rounded()
        metaLabel.frame = NSRect(x: x, y: metaY, width: metaWidth, height: metaLabel.frame.height)

        let scrollBottom = barY + TeleprompterMetrics.controlBarHeight
        let scrollHeight = max(TeleprompterMetrics.focusBandHeight, bounds.height - pad - scrollBottom)
        scrollView.frame = NSRect(x: pad, y: scrollBottom, width: innerWidth, height: scrollHeight)
        textView.frame = NSRect(x: 0, y: 0, width: innerWidth, height: max(scrollHeight, textView.frame.height))

        let bandY = max(
            scrollBottom,
            bounds.height - pad - TeleprompterMetrics.focusLineOffsetFromTop - TeleprompterMetrics.focusBandHeight
        )
        focusBand.frame = NSRect(
            x: pad,
            y: bandY,
            width: innerWidth,
            height: TeleprompterMetrics.focusBandHeight
        )
        focusMarker.frame = NSRect(
            x: 0,
            y: 0,
            width: TeleprompterMetrics.focusMarkerWidth,
            height: TeleprompterMetrics.focusBandHeight
        )
    }

    private func updateTextMetrics() {
        guard let layoutManager = textView.layoutManager, let textContainer = textView.textContainer else {
            return
        }
        let width = scrollView.contentSize.width
        textContainer.containerSize = NSSize(width: width, height: CGFloat.greatestFiniteMagnitude)
        layoutManager.ensureLayout(for: textContainer)
        let usedHeight =
            layoutManager.usedRect(for: textContainer).height
            + textView.textContainerInset.height * TeleprompterMetrics.halfDivisor
        let viewportHeight = scrollView.contentSize.height
        let finalContentHeight = max(viewportHeight, usedHeight.rounded(.up))
        textView.frame = NSRect(x: 0, y: 0, width: width, height: finalContentHeight)
        if finalContentHeight != lastReportedContentHeight || viewportHeight != lastReportedViewportHeight {
            lastReportedContentHeight = finalContentHeight
            lastReportedViewportHeight = viewportHeight
            onMetricsChanged?(finalContentHeight, viewportHeight)
        }
    }

    @objc private func handleTogglePlayPause() { onTogglePlayPause?() }
    @objc private func handleSlower() { onAdjustSpeed?(-TeleprompterMetrics.speedStepPtPerSec) }
    @objc private func handleFaster() { onAdjustSpeed?(TeleprompterMetrics.speedStepPtPerSec) }
    @objc private func handleSmallerFont() { onAdjustFontSize?(-TeleprompterMetrics.fontSizeStepPt) }
    @objc private func handleLargerFont() { onAdjustFontSize?(TeleprompterMetrics.fontSizeStepPt) }
    @objc private func handleReset() { onReset?() }
    @objc private func handlePaste() { onPasteScript?() }
    @objc private func handleClose() { onClose?() }
}

/// Live driver owning the lazy `TeleprompterOverlayPanel` and an active-only 60 Hz scroll timer.
/// Creates the panel on first show and keeps it ordered out while hidden, so a panel the user dragged
/// comes back where they left it; holds zero active timers and zero CPU while hidden or paused.
@MainActor
public final class LiveTeleprompterDriver: TeleprompterDriver {
    public private(set) var panel: TeleprompterOverlayPanel?
    private var scrollTimer: Timer?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let startsTimer: Bool

    public var onTick: (@MainActor () -> Void)?
    public var onTogglePlayPause: (@MainActor () -> Void)?
    public var onAdjustSpeed: (@MainActor (CGFloat) -> Void)?
    public var onAdjustFontSize: (@MainActor (CGFloat) -> Void)?
    public var onReset: (@MainActor () -> Void)?
    public var onPasteScript: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?
    public var onMetricsChanged: (@MainActor (_ contentHeightPt: CGFloat, _ viewportHeightPt: CGFloat) -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public var isScrollingTimerRunning: Bool {
        scrollTimer != nil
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

    public func showOrUpdate(snapshot: TeleprompterSnapshot) {
        guard snapshot.isShown else {
            hide()
            return
        }
        let target = ensurePanel()
        target.showOrUpdate(snapshot: snapshot)
        if snapshot.isPlaying {
            startTimerIfNeeded()
        } else {
            stopTimer()
        }
    }

    public func hide() {
        stopTimer()
        panel?.hide()
    }

    public func tearDown() {
        stopTimer()
        panel?.tearDown()
        panel = nil
    }

    private func ensurePanel() -> TeleprompterOverlayPanel {
        if let panel {
            return panel
        }
        let created = TeleprompterOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onTogglePlayPause = { [weak self] in self?.onTogglePlayPause?() }
        created.onAdjustSpeed = { [weak self] delta in self?.onAdjustSpeed?(delta) }
        created.onAdjustFontSize = { [weak self] delta in self?.onAdjustFontSize?(delta) }
        created.onReset = { [weak self] in self?.onReset?() }
        created.onPasteScript = { [weak self] in self?.onPasteScript?() }
        created.onClose = { [weak self] in self?.onClose?() }
        created.onMetricsChanged = { [weak self] contentH, viewportH in
            self?.onMetricsChanged?(contentH, viewportH)
        }
        panel = created
        return created
    }

    private func startTimerIfNeeded() {
        guard startsTimer, scrollTimer == nil else { return }
        scrollTimer = Timer.scheduledTimer(
            withTimeInterval: TeleprompterMetrics.tickIntervalSeconds,
            repeats: true
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.onTick?()
            }
        }
    }

    private func stopTimer() {
        scrollTimer?.invalidate()
        scrollTimer = nil
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites.
@MainActor
public final class RecordingTeleprompterDriver: TeleprompterDriver {
    public private(set) var isShown = false
    public private(set) var isScrollingTimerRunning = false
    public private(set) var updateCount = 0
    public private(set) var hideCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var lastSnapshot: TeleprompterSnapshot?

    public var onTick: (@MainActor () -> Void)?
    public var onTogglePlayPause: (@MainActor () -> Void)?
    public var onAdjustSpeed: (@MainActor (CGFloat) -> Void)?
    public var onAdjustFontSize: (@MainActor (CGFloat) -> Void)?
    public var onReset: (@MainActor () -> Void)?
    public var onPasteScript: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?
    public var onMetricsChanged: (@MainActor (_ contentHeightPt: CGFloat, _ viewportHeightPt: CGFloat) -> Void)?

    public init() {}

    public func showOrUpdate(snapshot: TeleprompterSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        isShown = snapshot.isShown
        isScrollingTimerRunning = snapshot.isShown && snapshot.isPlaying
    }

    public func hide() {
        isShown = false
        isScrollingTimerRunning = false
        hideCount += 1
    }

    public func tearDown() {
        isShown = false
        isScrollingTimerRunning = false
        tearDownCount += 1
    }
}
