import AppKit
import Observation
import SwiftUI

/// What the pill draws; the controller updates it, SwiftUI follows.
@MainActor
@Observable
public final class DictationPillModel {
    public var state = DictationPillState()
    /// The last few levels, newest last, so the bars scroll like a voice trace.
    public var levels: [Double] = Array(repeating: 0, count: DictationMetrics.barCount)
    @ObservationIgnored public var onStop: (@MainActor () -> Void)?
    @ObservationIgnored public var onCancel: (@MainActor () -> Void)?

    public init() {}

    public func push(level: Double) {
        let previous = levels.last ?? 0
        let smoothed = previous * DictationMetrics.levelSmoothing + level * (1 - DictationMetrics.levelSmoothing)
        levels.append(smoothed)
        if levels.count > DictationMetrics.barCount {
            levels.removeFirst(levels.count - DictationMetrics.barCount)
        }
    }

    public func resetLevels() {
        levels = Array(repeating: 0, count: DictationMetrics.barCount)
    }
}

/// A minimal floating Liquid Glass pill: live waveform, style badge, the words heard so far, and
/// Stop/Cancel. It is a non-activating panel that can never become key or main, so the app the
/// user dictates into keeps its focus and its cursor the whole time.
@MainActor
public final class DictationOverlayPanel: NSPanel {
    public let model: DictationPillModel
    private let ordersOnScreen: Bool
    private let screenFrame: @MainActor () -> NSRect
    public private(set) var isShown = false

    public init(model: DictationPillModel, ordersOnScreen: Bool = true, screenFrame: (@MainActor () -> NSRect)? = nil) {
        self.model = model
        self.ordersOnScreen = ordersOnScreen
        self.screenFrame = screenFrame ?? { NSScreen.main?.visibleFrame ?? .zero }
        let rect = NSRect(x: 0, y: 0, width: DictationMetrics.pillWidth, height: DictationMetrics.pillHeight)
        super.init(contentRect: rect, styleMask: [.nonactivatingPanel, .borderless], backing: .buffered, defer: true)
        isFloatingPanel = true
        becomesKeyOnlyIfNeeded = true
        level = .floating
        hidesOnDeactivate = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle, .stationary]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        isMovableByWindowBackground = true
        animationBehavior = .none
        setAccessibilityIdentifier("flash.dictation.pill")
        setAccessibilityLabel("Dictation")

        let container = NSView(frame: rect)
        let glass = GlassBackdropView(
            cornerRadius: DictationMetrics.pillCornerRadius, fill: { DictationMetrics.pillFill(for: $0) })
        glass.frame = container.bounds
        glass.autoresizingMask = [.width, .height]
        // The glass never takes the mouse, so the controls are its sibling above, not its child.
        let host = NSHostingView(rootView: DictationPillView(model: model))
        host.frame = container.bounds
        host.autoresizingMask = [.width, .height]
        container.addSubview(glass)
        container.addSubview(host)
        contentView = container
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    /// Centred near the bottom of the screen, above the Dock.
    public static func frame(in visible: NSRect) -> NSRect {
        NSRect(
            x: visible.midX - DictationMetrics.pillWidth / 2, y: visible.minY + DictationMetrics.pillBottomInset,
            width: DictationMetrics.pillWidth, height: DictationMetrics.pillHeight)
    }

    public func present() {
        setFrame(Self.frame(in: screenFrame()), display: false)
        guard !isShown else { return }
        isShown = true
        // `orderFrontRegardless` shows the pill without activating Flash or taking key status.
        if ordersOnScreen { orderFrontRegardless() }
    }

    public func dismiss() {
        isShown = false
        if ordersOnScreen { orderOut(nil) }
    }
}

struct DictationPillView: View {
    @Bindable var model: DictationPillModel

    var body: some View {
        HStack(spacing: DictationMetrics.pillGap) {
            waveform
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: DictationMetrics.pillGap) {
                    Text(statusTitle)
                        .font(FlashTextStyle.captionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                    Text(model.state.style.title)
                        .font(FlashTextStyle.onboardingBadge)
                        .foregroundStyle(FlashStyle.accentOnFill)
                        .padding(.horizontal, DictationMetrics.badgePadH)
                        .padding(.vertical, DictationMetrics.badgePadV)
                        .background(Capsule().fill(FlashStyle.accentFill))
                        .accessibilityIdentifier("flash.dictation.style")
                }
                Text(model.state.partial.isEmpty ? hint : model.state.partial)
                    .font(FlashTextStyle.caption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
                    .truncationMode(.head)
            }
            Spacer(minLength: 0)
            pillButton("stop.fill", label: "Stop", identifier: "flash.dictation.stop") { model.onStop?() }
            pillButton("xmark", label: "Cancel", identifier: "flash.dictation.cancel") { model.onCancel?() }
        }
        .padding(.horizontal, DictationMetrics.pillPadding)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var statusTitle: String {
        model.state.phase == .transcribing ? "Transcribing\u{2026}" : "Listening"
    }

    private var hint: String {
        model.state.target == .note ? "Speaking into a Flash Note" : "Speak, then press Stop"
    }

    private var waveform: some View {
        HStack(alignment: .center, spacing: DictationMetrics.barGap) {
            ForEach(Array(model.levels.enumerated()), id: \.offset) { index, level in
                RoundedRectangle(cornerRadius: DictationMetrics.barCornerRadius)
                    .fill(model.state.phase == .transcribing ? FlashStyle.textTertiary : FlashStyle.accentFill)
                    .frame(width: DictationMetrics.barWidth, height: barHeight(level, index: index))
            }
        }
        .frame(width: DictationMetrics.waveformWidth, height: DictationMetrics.barMaxHeight)
        .accessibilityHidden(true)
    }

    private func barHeight(_ level: Double, index: Int) -> CGFloat {
        let count = Double(model.levels.count)
        let fromMiddle = abs(Double(index) - (count - 1) / 2) / max(count / 2, 1)
        let shape = 1 - fromMiddle * (1 - DictationMetrics.barShapeFloor)
        let span = DictationMetrics.barMaxHeight - DictationMetrics.barMinHeight
        return DictationMetrics.barMinHeight + span * CGFloat(min(1, level * shape))
    }

    private func pillButton(
        _ symbol: String, label: String, identifier: String, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(FlashTextStyle.captionMedium)
                .foregroundStyle(FlashStyle.textPrimary)
                .frame(width: DictationMetrics.buttonSize, height: DictationMetrics.buttonSize)
                .background(Circle().fill(FlashStyle.fillControl))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityIdentifier(identifier)
    }
}
