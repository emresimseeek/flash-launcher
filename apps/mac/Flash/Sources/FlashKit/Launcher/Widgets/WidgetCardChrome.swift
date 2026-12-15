import AppKit
import SwiftUI

/// Pure gating policy for shortcut keycap overlays (`1`–`9`) on Root Search widget cards.
public enum WidgetShortcutBadgePolicy {
    /// Returns whether shortcut keycap overlays should be displayed for the given display mode
    /// (`"on_modifier"`, `"always"`, `"off"`) and live modifier-hold state (`⌥⌘`).
    public static func shouldShowKeycap(displayMode: String, modifierHeld: Bool) -> Bool {
        switch displayMode.lowercased() {
        case "always":
            return true
        case "off":
            return false
        default:
            // Default `"on_modifier"`: keeps live status badges 100% uncluttered at rest,
            // revealing crisp `1`–`9` keycap overlays while holding `⌥⌘`.
            return modifierHeld
        }
    }

    /// True when the keycap should render as a floating modifier-hold overlay badge rather than
    /// a quiet inline resting keycap.
    public static func isModifierOverlay(displayMode: String, modifierHeld: Bool) -> Bool {
        displayMode.lowercased() != "always" && displayMode.lowercased() != "off" && modifierHeld
    }
}

/// Interactive events emitted by specialized widget cards back to `LauncherController` / `AppDelegate`.
public enum WidgetCardEvent: Equatable, Sendable {
    case primary(WidgetCardDTO)
    case inlineAction(card: WidgetCardDTO, actionId: String, target: String)
    case mediaSeek(card: WidgetCardDTO, fraction: Double)
    case toggleWeatherUnit(card: WidgetCardDTO, nextUnit: String)
    case refreshWeather(city: String)
}

/// Pure 12-column Bento page/row partitioner consuming Rust `compute_bento_layout` placements.
public enum WidgetBentoLayoutPartitioner {
    /// Partitions `cards` into `[Page]` where each page is `[Row]` and each row is `[WidgetCardDTO]`.
    public static func partition(cards: [WidgetCardDTO], layoutMode: String) -> [[[WidgetCardDTO]]] {
        guard !cards.isEmpty else { return [] }
        let maxRowsPerPage = (layoutMode == "grid") ? 2 : 1
        var pages: [[[WidgetCardDTO]]] = []
        var currentPage: [[WidgetCardDTO]] = []
        var currentRow: [WidgetCardDTO] = []
        var currentRowSpan = 0
        var currentRowIndex: UInt8?

        func flushRow() {
            guard !currentRow.isEmpty else { return }
            currentPage.append(currentRow)
            currentRow.removeAll(keepingCapacity: true)
            currentRowSpan = 0
            if currentPage.count >= maxRowsPerPage {
                pages.append(currentPage)
                currentPage.removeAll(keepingCapacity: true)
            }
        }

        for card in cards {
            let span = max(1, min(WidgetMetrics.bentoColumns, Int(card.colSpan)))
            let rowChanged = currentRowIndex != nil && card.rowIndex != currentRowIndex
            let overflowsRow = !currentRow.isEmpty && (currentRowSpan + span > WidgetMetrics.bentoColumns)
            if rowChanged || overflowsRow {
                flushRow()
            }
            currentRow.append(card)
            currentRowSpan += span
            currentRowIndex = card.rowIndex
        }
        flushRow()
        if !currentPage.isEmpty {
            pages.append(currentPage)
        }
        return pages
    }

    /// Computes exact pixel widths for one row's cards so they fill `availableWidth` flush
    /// left-to-right with zero right-edge orphan void.
    public static func cardWidths(for row: [WidgetCardDTO], availableWidth: CGFloat, gap: CGFloat) -> [CGFloat] {
        guard !row.isEmpty else { return [] }
        let totalGap = gap * CGFloat(max(row.count - 1, 0))
        let usable = max(availableWidth - totalGap, 0)
        let totalCols = max(row.reduce(0) { $0 + max(1, Int($1.colSpan)) }, 1)
        var widths: [CGFloat] = []
        widths.reserveCapacity(row.count)
        var consumed: CGFloat = 0
        for (index, card) in row.enumerated() {
            if index == row.count - 1 {
                widths.append(max(usable - consumed, 0))
            } else {
                let fraction = CGFloat(max(1, Int(card.colSpan))) / CGFloat(totalCols)
                let w = (usable * fraction).rounded(.down)
                widths.append(w)
                consumed += w
            }
        }
        return widths
    }
}

/// Unified Liquid Glass card chrome shared across all 9 built-in widgets and plugin slots:
/// crisp obsidian/light surface gradient, 1px top specular sheen, optional top-left semantic
/// aura ONLY when `statusKind` is `"live"` or `"urgent"`, hover lift, eyebrow header with
/// jewel-gradient `FlashSquircleIcon` + live status pill, and non-colliding `1`–`9` keycap badge.
struct WidgetCardChrome<Content: View>: View {
    let card: WidgetCardDTO
    let eyebrow: String
    let statusBadge: String
    let statusKind: String
    let shortcutDisplay: String
    let isModifierHeld: Bool
    let isInteractive: Bool
    let onEvent: (WidgetCardEvent) -> Void
    @ViewBuilder let content: () -> Content

    @State private var isHovered = false
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }
    private var isReduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    private var showKeycap: Bool {
        card.slot > 0
            && WidgetShortcutBadgePolicy.shouldShowKeycap(
                displayMode: shortcutDisplay, modifierHeld: isModifierHeld)
    }

    private var isOverlayKeycap: Bool {
        WidgetShortcutBadgePolicy.isModifierOverlay(
            displayMode: shortcutDisplay, modifierHeld: isModifierHeld)
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: WidgetMetrics.cardRadius, style: .continuous)
        ZStack(alignment: .topTrailing) {
            VStack(alignment: .leading, spacing: WidgetMetrics.tightGap) {
                headerRow
                content()
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            }
            .padding(.horizontal, WidgetMetrics.cardPaddingH)
            .padding(.vertical, WidgetMetrics.cardPaddingV)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(cardBackground(shape: shape))
            .clipShape(shape)
            .overlay(
                shape.strokeBorder(
                    WidgetMetrics.cardBorderColor(
                        tone: card.accentTone, statusKind: statusKind, hovered: isHovered, dark: isDark),
                    lineWidth: WidgetMetrics.borderWidth)
            )
            .shadow(
                color: WidgetMetrics.cardShadowColor(dark: isDark),
                radius: WidgetMetrics.lightShadowRadius,
                y: WidgetMetrics.lightShadowY)

            if showKeycap && isOverlayKeycap {
                floatingKeycapBadge
                    .padding(.top, WidgetMetrics.tightGap)
                    .padding(.trailing, WidgetMetrics.tightGap)
                    .transition(.opacity)
            }
        }
        .contentShape(shape)
        .onHover { hovering in
            guard isInteractive else { return }
            if isReduceMotion {
                isHovered = hovering
            } else {
                withAnimation(.easeOut(duration: WidgetMetrics.hoverDuration)) {
                    isHovered = hovering
                }
            }
        }
        .onTapGesture {
            guard isInteractive else { return }
            onEvent(.primary(card))
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.widgets.card.\(card.id)")
        .accessibilityLabel(statusBadge.isEmpty ? card.title : "\(card.title), \(statusBadge)")
    }

    private var headerRow: some View {
        HStack(spacing: WidgetMetrics.tightGap) {
            FlashSquircleIcon(
                systemName: WidgetMetrics.symbolName(for: card.icon),
                tone: WidgetMetrics.iconTone(for: card.accentTone.isEmpty ? card.id : card.accentTone),
                size: WidgetMetrics.iconBoxSize,
                cornerRadius: WidgetMetrics.iconBoxRadius
            )
            Text(eyebrow.uppercased())
                .font(WidgetMetrics.eyebrowFont)
                .tracking(WidgetMetrics.eyebrowTracking)
                .foregroundStyle(FlashStyle.textTertiary)
                .lineLimit(1)

            Spacer(minLength: WidgetMetrics.microGap)

            if !statusBadge.isEmpty {
                statusPill(text: statusBadge)
            }
            if showKeycap && !isOverlayKeycap {
                quietKeycapBadge
            }
        }
    }

    private func statusPill(text: String) -> some View {
        let pillShape = RoundedRectangle(cornerRadius: WidgetMetrics.shortcutRadius, style: .continuous)
        return Text(text)
            .font(WidgetMetrics.statusPillFont)
            .foregroundStyle(
                WidgetMetrics.statusPillForeground(tone: card.accentTone, statusKind: statusKind, dark: isDark)
            )
            .lineLimit(1)
            .fixedSize()
            .padding(.horizontal, WidgetMetrics.shortcutPadH)
            .padding(.vertical, WidgetMetrics.shortcutPadV)
            .background(
                pillShape.fill(
                    WidgetMetrics.statusPillBackground(tone: card.accentTone, statusKind: statusKind, dark: isDark))
            )
    }

    private var quietKeycapBadge: some View {
        let keyShape = RoundedRectangle(cornerRadius: WidgetMetrics.shortcutRadius, style: .continuous)
        return Text("\(card.slot)")
            .font(WidgetMetrics.keycapFont)
            .foregroundStyle(FlashStyle.textTertiary)
            .fixedSize()
            .padding(.horizontal, WidgetMetrics.shortcutPadH)
            .padding(.vertical, WidgetMetrics.shortcutPadV)
            .background(
                keyShape
                    .fill(WidgetMetrics.keycapOverlayBackground(dark: isDark))
                    .overlay(
                        keyShape.strokeBorder(
                            WidgetMetrics.keycapOverlayBorder(dark: isDark),
                            lineWidth: WidgetMetrics.borderWidth))
            )
    }

    private var floatingKeycapBadge: some View {
        let keyShape = RoundedRectangle(cornerRadius: WidgetMetrics.shortcutRadius, style: .continuous)
        return Text("\u{2325}\u{2318}\(card.slot)")
            .font(WidgetMetrics.keycapFont)
            .foregroundStyle(FlashStyle.textPrimary)
            .fixedSize()
            .padding(.horizontal, WidgetMetrics.shortcutPadH)
            .padding(.vertical, WidgetMetrics.shortcutPadV)
            .background(
                keyShape
                    .fill(WidgetMetrics.keycapOverlayBackground(dark: isDark))
                    .overlay(
                        keyShape.strokeBorder(
                            WidgetMetrics.keycapOverlayBorder(dark: isDark),
                            lineWidth: WidgetMetrics.borderWidth))
            )
    }

    @ViewBuilder
    private func cardBackground(shape: RoundedRectangle) -> some View {
        ZStack {
            shape.fill(WidgetMetrics.cardBaseFill(dark: isDark))
            shape.fill(WidgetMetrics.cardBackgroundGradient(dark: isDark, hovered: isHovered))
            if let aura = WidgetMetrics.semanticCornerAura(
                tone: card.accentTone, statusKind: statusKind, dark: isDark)
            {
                shape.fill(aura)
            }
            shape.strokeBorder(WidgetMetrics.topSpecularSheen(dark: isDark), lineWidth: WidgetMetrics.borderWidth)
        }
    }
}

/// Crisp interactive pill or icon button placed inside a widget card without triggering card click.
struct WidgetInlineControlButton: View {
    let label: String
    let symbol: String?
    let style: String
    let tone: String
    let accessibilityText: String
    let action: () -> Void

    @State private var isHovered = false
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        let isIconOnly = label.isEmpty
        let shape = RoundedRectangle(
            cornerRadius: isIconOnly ? WidgetMetrics.secondaryRadius : WidgetMetrics.inlinePillRadius,
            style: .continuous
        )
        Button(action: action) {
            HStack(spacing: WidgetMetrics.microGap) {
                if let symbol, !symbol.isEmpty {
                    Image(systemName: symbol)
                        .font(WidgetMetrics.secondaryGlyphFont)
                }
                if !label.isEmpty {
                    Text(label)
                        .font(WidgetMetrics.inlinePillFont)
                        .lineLimit(1)
                        .fixedSize()
                }
            }
            .foregroundStyle(WidgetMetrics.inlineControlForeground(style: style, dark: isDark))
            .padding(.horizontal, isIconOnly ? 0 : WidgetMetrics.inlinePillPadH)
            .frame(
                minWidth: isIconOnly ? WidgetMetrics.secondaryButtonSize : nil,
                minHeight: isIconOnly ? WidgetMetrics.secondaryButtonSize : WidgetMetrics.inlinePillHeight
            )
            .background(
                shape.fill(
                    WidgetMetrics.inlineControlFill(style: style, tone: tone, hovered: isHovered, dark: isDark))
            )
            .contentShape(shape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { isHovered = $0 }
        .accessibilityLabel(accessibilityText)
    }
}
