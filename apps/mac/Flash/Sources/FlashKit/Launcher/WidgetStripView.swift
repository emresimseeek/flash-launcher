import AppKit
import Observation
import SwiftUI

/// Observable state container driving `WidgetBentoSurfaceView` for zero-rebuild diff updates.
@MainActor
@Observable
final class WidgetStripStore {
    var snapshot: WidgetsSnapshotDTO?
    var liveCoordinator: WidgetLiveCoordinator?
    var isModifierHeld: Bool = false
    var currentPage: Int = 0
    var effectiveLayoutMode: String = "strip"
    var themeRevision: UInt64 = 0
    @ObservationIgnored var onEvent: (@MainActor (WidgetCardEvent) -> Void)?
}

/// Reusable 12-column responsive Bento widget grid/strip rendered in both the live Launcher
/// (`WidgetStripView`) and the Settings → Widgets Live Launcher Canvas Preview.
struct WidgetBentoSurfaceView: View {
    let cards: [WidgetCardDTO]
    let layoutMode: String
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let liveCoordinator: WidgetLiveCoordinator?
    let isInteractive: Bool
    let themeRevision: UInt64
    @Binding var currentPage: Int
    let onEvent: (WidgetCardEvent) -> Void

    private var isDark: Bool {
        _ = themeRevision
        return FlashThemeStore.shared.isDarkTheme
    }

    private var pages: [[[WidgetCardDTO]]] {
        WidgetBentoLayoutPartitioner.partition(cards: cards, layoutMode: layoutMode)
    }

    private var clampedPageIndex: Int {
        guard !pages.isEmpty else { return 0 }
        return min(max(currentPage, 0), pages.count - 1)
    }

    var body: some View {
        let activePages = pages
        VStack(alignment: .leading, spacing: WidgetMetrics.microGap) {
            if !activePages.isEmpty {
                let rows = activePages[clampedPageIndex]
                GeometryReader { geo in
                    VStack(alignment: .leading, spacing: WidgetMetrics.cardGap) {
                        ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                            rowView(row: row, availableWidth: geo.size.width)
                        }
                    }
                }
                .frame(height: rowsBlockHeight(rowCount: rows.count))

                if activePages.count > 1 {
                    paginationControls(pageCount: activePages.count)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .topLeading)
    }

    private func rowsBlockHeight(rowCount: Int) -> CGFloat {
        let count = CGFloat(max(rowCount, 1))
        return count * WidgetMetrics.cardHeight + max(count - 1, 0) * WidgetMetrics.cardGap
    }

    private func rowView(row: [WidgetCardDTO], availableWidth: CGFloat) -> some View {
        let widths = WidgetBentoLayoutPartitioner.cardWidths(
            for: row, availableWidth: availableWidth, gap: WidgetMetrics.cardGap)
        return HStack(spacing: WidgetMetrics.cardGap) {
            ForEach(Array(row.enumerated()), id: \.element.id) { index, card in
                cardView(for: card)
                    .frame(
                        width: widths.indices.contains(index) ? widths[index] : WidgetMetrics.cardMinWidth,
                        height: WidgetMetrics.cardHeight
                    )
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func cardView(for card: WidgetCardDTO) -> some View {
        switch card.kind {
        case "now_playing":
            NowPlayingWidgetCard(
                card: card,
                liveMedia: liveCoordinator?.media ?? WidgetLiveMedia(),
                shortcutDisplay: shortcutDisplay,
                isModifierHeld: isModifierHeld,
                isInteractive: isInteractive,
                onEvent: onEvent
            )
        case "next_event":
            CalendarWidgetCard(
                card: card,
                shortcutDisplay: shortcutDisplay,
                isModifierHeld: isModifierHeld,
                isInteractive: isInteractive,
                onEvent: onEvent
            )
        case "weather":
            WeatherWidgetCard(
                card: card,
                liveWeather: liveCoordinator?.weather,
                isLoading: liveCoordinator?.weatherIsLoading ?? false,
                shortcutDisplay: shortcutDisplay,
                isModifierHeld: isModifierHeld,
                isInteractive: isInteractive,
                onEvent: onEvent
            )
        case "system_monitor":
            SystemMonitorWidgetCard(
                card: card,
                liveSystem: liveCoordinator?.system ?? WidgetLiveSystem(),
                shortcutDisplay: shortcutDisplay,
                isModifierHeld: isModifierHeld,
                isInteractive: isInteractive,
                onEvent: onEvent
            )
        case "focus_timer":
            FocusTimerWidgetCard(
                card: card,
                liveTimer: liveCoordinator?.timer,
                shortcutDisplay: shortcutDisplay,
                isModifierHeld: isModifierHeld,
                isInteractive: isInteractive,
                onEvent: onEvent
            )
        case "world_clock":
            WorldClockWidgetCard(
                card: card,
                liveClock: liveCoordinator?.worldClock,
                shortcutDisplay: shortcutDisplay,
                isModifierHeld: isModifierHeld,
                isInteractive: isInteractive,
                onEvent: onEvent
            )
        case "pinned_notes":
            NotesTasksWidgetCard(
                card: card,
                shortcutDisplay: shortcutDisplay,
                isModifierHeld: isModifierHeld,
                isInteractive: isInteractive,
                onEvent: onEvent
            )
        case "clipboard_quick":
            ClipboardWidgetCard(
                card: card,
                shortcutDisplay: shortcutDisplay,
                isModifierHeld: isModifierHeld,
                isInteractive: isInteractive,
                onEvent: onEvent
            )
        case "ai_sessions":
            AiSessionsWidgetCard(
                card: card,
                shortcutDisplay: shortcutDisplay,
                isModifierHeld: isModifierHeld,
                isInteractive: isInteractive,
                onEvent: onEvent
            )
        default:
            PluginWidgetCard(
                card: card,
                shortcutDisplay: shortcutDisplay,
                isModifierHeld: isModifierHeld,
                isInteractive: isInteractive,
                onEvent: onEvent
            )
        }
    }

    private func paginationControls(pageCount: Int) -> some View {
        HStack(spacing: WidgetMetrics.tightGap) {
            Spacer(minLength: 0)
            Button {
                currentPage = max(clampedPageIndex - 1, 0)
            } label: {
                Image(systemName: "chevron.left")
                    .font(WidgetMetrics.microFont)
                    .foregroundStyle(clampedPageIndex == 0 ? FlashStyle.textTertiary : FlashStyle.textSecondary)
                    .frame(width: WidgetMetrics.pagerButtonSize, height: WidgetMetrics.pagerBarHeight)
                    .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())
            .disabled(clampedPageIndex == 0)
            .accessibilityLabel("Previous Widget Page")

            HStack(spacing: WidgetMetrics.microGap) {
                ForEach(0..<pageCount, id: \.self) { index in
                    Capsule()
                        .fill(index == clampedPageIndex ? FlashStyle.textPrimary : FlashStyle.textTertiary)
                        .frame(
                            width: index == clampedPageIndex
                                ? WidgetMetrics.pagerDotActiveWidth : WidgetMetrics.pagerDotSize,
                            height: WidgetMetrics.pagerDotSize
                        )
                        .onTapGesture {
                            currentPage = index
                        }
                }
            }

            Button {
                currentPage = min(clampedPageIndex + 1, pageCount - 1)
            } label: {
                Image(systemName: "chevron.right")
                    .font(WidgetMetrics.microFont)
                    .foregroundStyle(
                        clampedPageIndex + 1 >= pageCount ? FlashStyle.textTertiary : FlashStyle.textSecondary
                    )
                    .frame(width: WidgetMetrics.pagerButtonSize, height: WidgetMetrics.pagerBarHeight)
                    .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())
            .disabled(clampedPageIndex + 1 >= pageCount)
            .accessibilityLabel("Next Widget Page")
            Spacer(minLength: 0)
        }
        .frame(height: WidgetMetrics.pagerBarHeight)
        .accessibilityIdentifier("flash.widgets.pager")
    }
}

private struct WidgetStripRootView: View {
    @Bindable var store: WidgetStripStore

    var body: some View {
        if let snap = store.snapshot, snap.enabled, !snap.cards.isEmpty {
            WidgetBentoSurfaceView(
                cards: snap.cards,
                layoutMode: store.effectiveLayoutMode,
                shortcutDisplay: snap.shortcutDisplay,
                isModifierHeld: store.isModifierHeld,
                liveCoordinator: store.liveCoordinator,
                isInteractive: true,
                themeRevision: store.themeRevision,
                currentPage: $store.currentPage,
                onEvent: { event in store.onEvent?(event) }
            )
        }
    }
}

/// Diff-updating opt-in Liquid Glass Root Search Bento Widget surface rendered below the search bar
/// ONLY when `[widgets] enabled = true` and Root Search holds the empty Home view.
@MainActor
public final class WidgetStripView: NSView {
    public override var isFlipped: Bool { true }
    public var onActivate: (@MainActor (WidgetCardDTO) -> Void)?
    public var onSecondaryAction: (@MainActor (WidgetCardDTO) -> Void)?
    public var onWidgetEvent: (@MainActor (WidgetCardEvent) -> Void)?

    public var liveCoordinator: WidgetLiveCoordinator? {
        get { store.liveCoordinator }
        set { store.liveCoordinator = newValue }
    }

    public private(set) var cards: [WidgetCardDTO] = []
    public private(set) var showShortcuts = true
    public private(set) var isCompact = true
    public private(set) var layoutMode: String = "strip"
    public private(set) var shortcutDisplay: String = "on_modifier"
    public private(set) var rowCount: Int = 0
    public private(set) var isModifierHeld: Bool = false

    private let store = WidgetStripStore()
    private let hostingView: NSHostingView<WidgetStripRootView>

    public override init(frame frameRect: NSRect) {
        hostingView = NSHostingView(rootView: WidgetStripRootView(store: store))
        super.init(frame: frameRect)
        wantsLayer = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("flash.widgets.strip")

        hostingView.wantsLayer = true
        hostingView.layer?.backgroundColor = nil
        addSubview(hostingView)

        store.onEvent = { [weak self] event in
            self?.dispatchEvent(event)
        }
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    /// Updates displayed widgets in-place without tearing down existing views.
    public func update(snapshot: WidgetsSnapshotDTO?) {
        guard let snapshot, snapshot.enabled, !snapshot.cards.isEmpty else {
            cards = []
            rowCount = 0
            store.snapshot = nil
            store.currentPage = 0
            needsLayout = true
            return
        }
        cards = snapshot.cards
        showShortcuts = snapshot.showShortcuts
        isCompact = snapshot.compact
        layoutMode = snapshot.layout
        shortcutDisplay = snapshot.shortcutDisplay
        rowCount = Int(snapshot.rowCount)
        store.effectiveLayoutMode = snapshot.layout
        store.snapshot = snapshot
        let pages = WidgetBentoLayoutPartitioner.partition(cards: snapshot.cards, layoutMode: snapshot.layout)
        if store.currentPage >= pages.count {
            store.currentPage = max(pages.count - 1, 0)
        }
        needsLayout = true
    }

    /// Toggles the `⌥⌘` modifier-hold overlay state for `shortcut_display == "on_modifier"`.
    public func setModifierHeld(_ held: Bool) {
        guard isModifierHeld != held else { return }
        isModifierHeld = held
        store.isModifierHeld = held
    }

    /// Computes effective layout mode for the given panel height (auto-adapting 2-row grid to
    /// 1-row strip in Compact launcher height so Home rows remain visible).
    public func resolvedLayoutMode(forPanelHeight panelHeight: CGFloat) -> String {
        if layoutMode == "grid", panelHeight > 0, panelHeight < WidgetMetrics.compactGridBreakpoint {
            return "strip"
        }
        return layoutMode
    }

    /// Returns inner height needed for the active Bento layout and optional pagination bar.
    public func preferredInnerHeight(forPanelHeight panelHeight: CGFloat) -> CGFloat {
        guard !cards.isEmpty else { return 0 }
        let effective = resolvedLayoutMode(forPanelHeight: panelHeight)
        if store.effectiveLayoutMode != effective {
            store.effectiveLayoutMode = effective
        }
        let pages = WidgetBentoLayoutPartitioner.partition(cards: cards, layoutMode: effective)
        let activePageRows = pages.first?.count ?? 1
        let hasPager = pages.count > 1
        if activePageRows == 1 && !hasPager {
            return WidgetMetrics.stripHeight
        }
        if activePageRows >= 2 && !hasPager {
            return WidgetMetrics.gridHeight
        }
        return WidgetMetrics.innerHeight(rowCount: activePageRows, hasPagination: hasPager)
    }

    public func resolveColors() {
        store.themeRevision &+= 1
        hostingView.needsDisplay = true
        needsDisplay = true
    }

    public override func layout() {
        super.layout()
        hostingView.frame = bounds
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }

    private func dispatchEvent(_ event: WidgetCardEvent) {
        if let onWidgetEvent {
            onWidgetEvent(event)
            return
        }
        switch event {
        case .primary(let card):
            onActivate?(card)
        case .inlineAction(let card, let actionId, _):
            if card.secondaryActionId == actionId {
                onSecondaryAction?(card)
            } else {
                onActivate?(card)
            }
        case .mediaSeek, .toggleWeatherUnit, .refreshWeather:
            break
        }
    }
}
