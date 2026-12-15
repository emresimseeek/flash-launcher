import AppKit
import Carbon.HIToolbox
import Observation
import SwiftUI

/// Hosting view for the non-activating dictation pill: accepts first-click events without
/// activating Flash and prevents window-background dragging from swallowing SwiftUI button clicks.
final class FirstClickHostingView<Content: View>: NSHostingView<Content> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
}

/// Watches for the Escape key (`keyCode == 53`) only while dictation is active; faked in tests.
@MainActor
public protocol DictationEscapeMonitoring: AnyObject {
    func start(onEscape: @escaping @MainActor () -> Void)
    func stop()
}

/// Global + local `NSEvent` keyDown monitors for Escape (`kVK_Escape`, keyCode `53`).
/// Installed only while the dictation pill is active and removed immediately on `stop()` / `deinit`.
@MainActor
public final class SystemDictationEscapeMonitor: DictationEscapeMonitoring {
    private var globalMonitor: Any?
    private var localMonitor: Any?

    public init() {}

    isolated deinit {
        stop()
    }

    public func start(onEscape: @escaping @MainActor () -> Void) {
        stop()
        globalMonitor = NSEvent.addGlobalMonitorForEvents(matching: .keyDown) { event in
            guard Self.isPlainEscape(event) else { return }
            MainActor.assumeIsolated { onEscape() }
        }
        localMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            guard Self.isPlainEscape(event) else { return event }
            MainActor.assumeIsolated { onEscape() }
            return nil
        }
    }

    public func stop() {
        if let global = globalMonitor {
            globalMonitor = nil
            NSEvent.removeMonitor(global)
        }
        if let local = localMonitor {
            localMonitor = nil
            NSEvent.removeMonitor(local)
        }
    }

    static func isPlainEscape(_ event: NSEvent) -> Bool {
        guard event.type == .keyDown, event.keyCode == UInt16(kVK_Escape) else { return false }
        return event.modifierFlags.intersection([.command, .control, .option, .shift]).isEmpty
    }
}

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

/// A sleek floating Liquid Glass pill: animated audio-level waveform bars, active language badge,
/// live partial transcript preview, subtle Esc hint, and Done/Cancel controls. It is a
/// non-activating panel that can never become key or main, so the target app keeps its cursor.
@MainActor
public final class DictationOverlayPanel: NSPanel {
    public let model: DictationPillModel
    private let ordersOnScreen: Bool
    private let screenFrame: @MainActor () -> NSRect
    private let glass: GlassBackdropView
    private let container: NSView
    private let escapeMonitor: DictationEscapeMonitoring?
    private var hostingView: FirstClickHostingView<DictationPillView>?
    public private(set) var isShown = false

    public init(
        model: DictationPillModel, ordersOnScreen: Bool = true,
        escapeMonitor: DictationEscapeMonitoring? = nil,
        screenFrame: (@MainActor () -> NSRect)? = nil
    ) {
        self.model = model
        self.ordersOnScreen = ordersOnScreen
        self.escapeMonitor = escapeMonitor ?? (ordersOnScreen ? SystemDictationEscapeMonitor() : nil)
        self.screenFrame = screenFrame ?? { NSScreen.main?.visibleFrame ?? .zero }
        let rect = NSRect(x: 0, y: 0, width: DictationMetrics.pillWidth, height: DictationMetrics.pillHeight)
        let glass = GlassBackdropView(
            cornerRadius: DictationMetrics.pillCornerRadius, fill: { DictationMetrics.pillFill(for: $0) })
        self.glass = glass
        let container = NSView(frame: rect)
        self.container = container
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
        isMovableByWindowBackground = false
        animationBehavior = .none
        setAccessibilityIdentifier("flash.dictation.pill")
        setAccessibilityLabel("Dictation")

        glass.frame = container.bounds
        glass.autoresizingMask = [.width, .height]
        // The glass never takes the mouse, so the controls are its sibling above, not its child.
        // The SwiftUI hosting view is mounted lazily in `present()` and detached in `dismiss()`
        // so the hidden overlay pays zero idle CPU and never ticks its TimelineView while idle.
        container.addSubview(glass)
        contentView = container
    }

    isolated deinit {
        escapeMonitor?.stop()
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    /// Whether the SwiftUI pill view is currently mounted inside the panel.
    public var hasMountedContent: Bool { hostingView != nil }

    /// Whether the mounted SwiftUI host accepts first-click events without activating Flash.
    public var hostingViewAcceptsFirstMouse: Bool { hostingView?.acceptsFirstMouse(for: nil) ?? false }

    /// Centred near the bottom of the screen, above the Dock.
    public static func frame(in visible: NSRect) -> NSRect {
        NSRect(
            x: visible.midX - DictationMetrics.pillWidth / 2, y: visible.minY + DictationMetrics.pillBottomInset,
            width: DictationMetrics.pillWidth, height: DictationMetrics.pillHeight)
    }

    public func present() {
        glass.applyColors()
        if hostingView == nil {
            let host = FirstClickHostingView(rootView: DictationPillView(model: model))
            host.frame = container.bounds
            host.autoresizingMask = [.width, .height]
            container.addSubview(host)
            hostingView = host
        }
        setFrame(Self.frame(in: screenFrame()), display: false)
        guard !isShown else { return }
        isShown = true
        escapeMonitor?.start { [weak self] in
            self?.model.onCancel?()
        }
        // `orderFrontRegardless` shows the pill without activating Flash or taking key status.
        if ordersOnScreen { orderFrontRegardless() }
    }

    public func dismiss() {
        escapeMonitor?.stop()
        isShown = false
        if ordersOnScreen { orderOut(nil) }
        hostingView?.removeFromSuperview()
        hostingView = nil
    }
}

struct DictationPillView: View {
    @Bindable var model: DictationPillModel
    @State private var hoveredDone = false
    @State private var hoveredCancel = false

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        let shape = Capsule(style: .continuous)
        HStack(spacing: DictationMetrics.pillGap) {
            waveform
            VStack(alignment: .leading, spacing: DictationMetrics.badgePadV) {
                HStack(spacing: DictationMetrics.pillCompactGap) {
                    statusDot
                    Text(statusTitle)
                        .font(FlashTextStyle.captionMedium)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    languageBadge
                    styleBadge
                }
                Text(model.state.partial.isEmpty ? hint : model.state.partial)
                    .font(FlashTextStyle.caption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
                    .truncationMode(.head)
            }
            Spacer(minLength: 0)
            HStack(spacing: DictationMetrics.pillCompactGap) {
                Text("Esc")
                    .font(DictationMetrics.keycapFont)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .padding(.horizontal, DictationMetrics.badgePadH)
                    .padding(.vertical, DictationMetrics.badgePadV)
                    .background(
                        RoundedRectangle(cornerRadius: DictationMetrics.badgeRadius, style: .continuous)
                            .fill(DictationMetrics.quietBadgeFill(dark: isDark))
                    )
                doneButton
                cancelButton
            }
        }
        .padding(.horizontal, DictationMetrics.pillPadding)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .overlay(shape.strokeBorder(DictationMetrics.pillBorder(dark: isDark), lineWidth: PageMetrics.dividerWidth))
    }

    private var statusTitle: String {
        model.state.phase == .transcribing ? "Transcribing\u{2026}" : "Listening"
    }

    private var hint: String {
        model.state.target == .note ? "Speaking into Flash Notes" : "Speak now \u{00B7} Esc to cancel"
    }

    private var statusDot: some View {
        TimelineView(.animation(minimumInterval: nil, paused: model.state.phase != .listening)) { timeline in
            let t = timeline.date.timeIntervalSinceReferenceDate
            let wave = (sin(t * (.pi * 2 / DictationMetrics.pulsePeriod)) + 1) / 2
            let opacity =
                model.state.phase == .transcribing
                ? DictationMetrics.pulseOpacityHigh
                : DictationMetrics.pulseOpacityLow
                    + wave * (DictationMetrics.pulseOpacityHigh - DictationMetrics.pulseOpacityLow)
            Circle()
                .fill(model.state.phase == .transcribing ? FlashStyle.accentText : FlashStyle.statusDanger)
                .frame(width: DictationMetrics.statusDotSize, height: DictationMetrics.statusDotSize)
                .opacity(opacity)
        }
        .accessibilityHidden(true)
    }

    private var languageBadge: some View {
        Text(model.state.languageBadge)
            .font(DictationMetrics.badgeFont)
            .foregroundStyle(FlashStyle.textPrimary)
            .padding(.horizontal, DictationMetrics.badgePadH)
            .padding(.vertical, DictationMetrics.badgePadV)
            .background(Capsule().fill(DictationMetrics.quietBadgeFill(dark: isDark)))
            .accessibilityIdentifier("flash.dictation.language")
    }

    private var styleBadge: some View {
        Text(model.state.style.title)
            .font(FlashTextStyle.onboardingBadge)
            .foregroundStyle(FlashStyle.accentText)
            .padding(.horizontal, DictationMetrics.badgePadH)
            .padding(.vertical, DictationMetrics.badgePadV)
            .background(Capsule().fill(DictationMetrics.accentTintFill(dark: isDark)))
            .accessibilityIdentifier("flash.dictation.style")
    }

    @ViewBuilder
    private var waveform: some View {
        if model.state.phase == .transcribing {
            TimelineView(.animation) { timeline in
                let t = timeline.date.timeIntervalSinceReferenceDate
                HStack(alignment: .center, spacing: DictationMetrics.barGap) {
                    ForEach(0..<DictationMetrics.barCount, id: \.self) { index in
                        let wave =
                            (sin(
                                t * DictationMetrics.transcribingWaveSpeed
                                    + Double(index) * DictationMetrics.transcribingWavePhaseStep) + 1) / 2
                        let level = DictationMetrics.transcribingWaveMin + wave * DictationMetrics.transcribingWaveSpan
                        RoundedRectangle(cornerRadius: DictationMetrics.barCornerRadius)
                            .fill(FlashStyle.accentText)
                            .frame(width: DictationMetrics.barWidth, height: barHeight(level, index: index))
                    }
                }
            }
            .frame(width: DictationMetrics.waveformWidth, height: DictationMetrics.barMaxHeight)
            .accessibilityHidden(true)
        } else {
            HStack(alignment: .center, spacing: DictationMetrics.barGap) {
                ForEach(Array(model.levels.enumerated()), id: \.offset) { index, level in
                    RoundedRectangle(cornerRadius: DictationMetrics.barCornerRadius)
                        .fill(FlashStyle.accentFill)
                        .frame(width: DictationMetrics.barWidth, height: barHeight(level, index: index))
                }
            }
            .animation(DictationMetrics.barAnimation, value: model.levels)
            .frame(width: DictationMetrics.waveformWidth, height: DictationMetrics.barMaxHeight)
            .accessibilityHidden(true)
        }
    }

    private func barHeight(_ level: Double, index: Int) -> CGFloat {
        let count = Double(DictationMetrics.barCount)
        let fromMiddle = abs(Double(index) - (count - 1) / 2) / max(count / 2, 1)
        let shape = 1 - fromMiddle * (1 - DictationMetrics.barShapeFloor)
        let span = DictationMetrics.barMaxHeight - DictationMetrics.barMinHeight
        return DictationMetrics.barMinHeight + span * CGFloat(min(1, level * shape))
    }

    private var doneButton: some View {
        Button {
            model.onStop?()
        } label: {
            Image(systemName: "checkmark")
                .font(FlashTextStyle.captionMedium)
                .foregroundStyle(FlashStyle.accentText)
                .frame(width: DictationMetrics.buttonSize, height: DictationMetrics.buttonSize)
                .background(Circle().fill(DictationMetrics.doneButtonFill(hovered: hoveredDone, dark: isDark)))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .onHover { hoveredDone = $0 }
        .accessibilityLabel("Stop")
        .accessibilityIdentifier("flash.dictation.stop")
    }

    private var cancelButton: some View {
        Button {
            model.onCancel?()
        } label: {
            Image(systemName: "xmark")
                .font(FlashTextStyle.captionMedium)
                .foregroundStyle(FlashStyle.textSecondary)
                .frame(width: DictationMetrics.buttonSize, height: DictationMetrics.buttonSize)
                .background(Circle().fill(DictationMetrics.cancelButtonFill(hovered: hoveredCancel, dark: isDark)))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .onHover { hoveredCancel = $0 }
        .accessibilityLabel("Cancel")
        .accessibilityIdentifier("flash.dictation.cancel")
    }
}
