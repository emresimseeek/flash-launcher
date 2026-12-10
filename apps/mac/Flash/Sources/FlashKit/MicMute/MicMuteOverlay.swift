import AppKit
import Foundation

/// Click-through, non-activating Space Black Matte floating LED pill shown only while muted.
/// Consumes zero timers and zero CPU while hidden.
@MainActor
public final class MicMuteOverlayPanel: NSPanel, MicMuteIndicator {
    private let pillView: MicMutePillView
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> CGRect

    public init(screenFrameProvider: (@MainActor () -> CGRect)? = nil) {
        self.screenFrameProvider = screenFrameProvider ?? Self.defaultVisibleFrame
        let initialRect = CGRect(
            x: 0,
            y: 0,
            width: MicMuteMetrics.pillWidth,
            height: MicMuteMetrics.pillHeight
        )
        self.pillView = MicMutePillView(frame: CGRect(origin: .zero, size: initialRect.size))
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
        ignoresMouseEvents = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        isMovable = false
        animationBehavior = .none
        setAccessibilityIdentifier("flash.micmute.indicator")
        setAccessibilityLabel("Microphone Muted Indicator")
        contentView = pillView
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public func showMuted(label: String) {
        pillView.update(label: label)
        let visible = screenFrameProvider()
        let x = (visible.maxX - MicMuteMetrics.pillWidth - MicMuteMetrics.screenMargin).rounded()
        let y = (visible.maxY - MicMuteMetrics.pillHeight - MicMuteMetrics.screenMargin).rounded()
        setFrame(
            NSRect(x: x, y: y, width: MicMuteMetrics.pillWidth, height: MicMuteMetrics.pillHeight),
            display: false
        )
        orderFrontRegardless()
        isShown = true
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
                width: MicMuteMetrics.fallbackScreenWidth,
                height: MicMuteMetrics.fallbackScreenHeight
            )
    }
}

/// Space Black Matte rounded capsule with glowing alert LED dot and `MIC MUTED` text.
@MainActor
private final class MicMutePillView: NSView {
    private let ledDot = NSView()
    private let label = NSTextField(labelWithString: MicMuteMetrics.mutedBadgeText)

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = MicMuteMetrics.pillCornerRadius
        layer?.borderWidth = MicMuteMetrics.borderWidth
        layer?.backgroundColor = MicMuteMetrics.pillBackground(for: self)
        layer?.borderColor = MicMuteMetrics.pillBorder(for: self)

        ledDot.wantsLayer = true
        ledDot.layer?.cornerRadius = MicMuteMetrics.ledSize / MicMuteMetrics.halfDivisor
        ledDot.layer?.backgroundColor = MicMuteMetrics.mutedLedColor.cgColor
        ledDot.layer?.shadowColor = MicMuteMetrics.mutedLedColor.cgColor
        ledDot.layer?.shadowRadius = MicMuteMetrics.ledGlowRadius
        ledDot.layer?.shadowOpacity = MicMuteMetrics.ledGlowOpacity
        ledDot.layer?.shadowOffset = .zero

        label.font = MicMuteMetrics.badgeFont
        label.textColor = MicMuteMetrics.labelColor
        label.alignment = .left

        addSubview(ledDot)
        addSubview(label)
        layoutSubviews()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func update(label text: String) {
        label.stringValue = text
        layoutSubviews()
    }

    override func layout() {
        super.layout()
        layoutSubviews()
    }

    private func layoutSubviews() {
        label.sizeToFit()
        let totalWidth = MicMuteMetrics.ledSize + MicMuteMetrics.contentSpacing + label.frame.width
        let startX = max(
            MicMuteMetrics.horizontalPadding,
            ((bounds.width - totalWidth) / MicMuteMetrics.halfDivisor).rounded()
        )
        let ledY = ((bounds.height - MicMuteMetrics.ledSize) / MicMuteMetrics.halfDivisor).rounded()
        ledDot.frame = NSRect(x: startX, y: ledY, width: MicMuteMetrics.ledSize, height: MicMuteMetrics.ledSize)

        let labelX = startX + MicMuteMetrics.ledSize + MicMuteMetrics.contentSpacing
        let labelY = ((bounds.height - label.frame.height) / MicMuteMetrics.halfDivisor).rounded()
        label.frame = NSRect(x: labelX, y: labelY, width: label.frame.width, height: label.frame.height)
    }
}

/// Headless recording indicator used in logic tests and `--system-runner record` runs.
@MainActor
public final class RecordingMicMuteIndicator: MicMuteIndicator {
    public private(set) var isShown = false
    public private(set) var showCount = 0
    public private(set) var hideCount = 0
    public private(set) var lastLabel: String?

    public init() {}

    public func showMuted(label: String) {
        isShown = true
        showCount += 1
        lastLabel = label
    }

    public func hide() {
        guard isShown else { return }
        isShown = false
        hideCount += 1
        lastLabel = nil
    }
}
