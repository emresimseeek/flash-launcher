import AppKit
import Foundation
import SwiftUI

/// Layout dimensions, typography, and Liquid Glass color craft for the opt-in Root Search
/// Bento Widgets and Settings Gallery, sourced from generated `FlashTokens.Widgets.*` and
/// semantic theme tokens.
public enum WidgetMetrics {
    // MARK: - Container & Card Dimensions (from FlashTokens.Widgets)

    public static let stripHeight = CGFloat(FlashTokens.Widgets.stripHeight)
    public static let gridHeight = CGFloat(FlashTokens.Widgets.gridHeight)
    public static let cardMinWidth = CGFloat(FlashTokens.Widgets.cardMinWidth)
    public static let cardMaxWidth = CGFloat(FlashTokens.Widgets.cardMaxWidth)
    public static let cardHeight = CGFloat(FlashTokens.Widgets.cardHeight)
    public static let cardRadius = CGFloat(FlashTokens.Widgets.cardRadius)
    public static let cardPaddingH = CGFloat(FlashTokens.Widgets.cardPaddingH)
    public static let cardPaddingV = CGFloat(FlashTokens.Widgets.cardPaddingV)
    public static let cardGap = CGFloat(FlashTokens.Widgets.cardGap)
    public static let stripPadTop = CGFloat(FlashTokens.Widgets.stripPadTop)
    public static let stripPadBottom = CGFloat(FlashTokens.Widgets.stripPadBottom)
    public static let totalStripHeight = stripPadTop + stripHeight + stripPadBottom
    public static let totalGridHeight = stripPadTop + gridHeight + stripPadBottom
    public static let stripInset = CGFloat(FlashTokens.Launcher.contentInset)

    public static let iconBoxSize = CGFloat(FlashTokens.Widgets.iconBoxSize)
    public static let iconBoxRadius = CGFloat(FlashTokens.Widgets.iconBoxRadius)
    public static let iconGlyphSize = CGFloat(FlashTokens.Widgets.iconGlyphSize)
    public static let artworkSize = CGFloat(FlashTokens.Widgets.artworkSize)
    public static let artworkCompactSize = CGFloat(FlashTokens.Widgets.artworkCompactSize)
    public static let artworkRadius = CGFloat(FlashTokens.Widgets.artworkRadius)
    public static let secondaryButtonSize = CGFloat(FlashTokens.Widgets.secondaryButtonSize)
    public static let inlinePillHeight = CGFloat(FlashTokens.Widgets.inlinePillHeight)
    public static let inlinePillPadH = CGFloat(FlashTokens.Widgets.inlinePillPadH)
    public static let inlinePillRadius = CGFloat(FlashTokens.Widgets.inlinePillRadius)
    public static let progressBarHeight = CGFloat(FlashTokens.Widgets.progressBarHeight)
    public static let ringGaugeSize = CGFloat(FlashTokens.Widgets.ringGaugeSize)
    public static let ringStrokeWidth = CGFloat(FlashTokens.Widgets.ringStrokeWidth)
    public static let sparklineHeight = CGFloat(FlashTokens.Widgets.sparklineHeight)
    public static let eqBarWidth = CGFloat(FlashTokens.Widgets.eqBarWidth)
    public static let eqBarGap = CGFloat(FlashTokens.Widgets.eqBarGap)
    public static let galleryPreviewHeight = CGFloat(FlashTokens.Widgets.galleryPreviewHeight)

    public static let specularOpacityDark = FlashTokens.Widgets.specularOpacityDark
    public static let specularOpacityLight = FlashTokens.Widgets.specularOpacityLight
    public static let cornerAuraOpacity = FlashTokens.Widgets.cornerAuraOpacity

    // MARK: - Derived Micro-Metrics (centralized in Design adapter)

    public static let secondaryGlyphSize: CGFloat = 11
    public static let secondaryRadius: CGFloat = secondaryButtonSize / 2
    public static let shortcutPadH: CGFloat = 5
    public static let shortcutPadV: CGFloat = 2
    public static let shortcutDoublePadH: CGFloat = shortcutPadH * 2
    public static let shortcutDoublePadV: CGFloat = shortcutPadV * 2
    public static let shortcutRadius: CGFloat = 5
    public static let activeDotSize: CGFloat = 6
    public static let statusDotSize: CGFloat = 5
    public static let titleSubtitleGap: CGFloat = 2
    public static let innerGap: CGFloat = 8
    public static let microGap: CGFloat = 4
    public static let tightGap: CGFloat = 6
    public static let sectionGap: CGFloat = 12
    public static let trailingGap: CGFloat = 5
    public static let accentBarWidth: CGFloat = 3
    public static let accentBarRadius: CGFloat = 1.5
    public static let checkboxSize: CGFloat = 14
    public static let colorSwatchSize: CGFloat = 12
    public static let pagerButtonSize: CGFloat = 22
    public static let pagerDotSize: CGFloat = 5
    public static let pagerDotActiveWidth: CGFloat = 14
    public static let pagerBarHeight: CGFloat = 18
    public static let eqTallHeight: CGFloat = 11
    public static let eqMidHeight: CGFloat = 7
    public static let eqLowHeight: CGFloat = 4
    public static let eyebrowTracking: CGFloat = 0.4
    public static let heroTracking: CGFloat = -0.3
    public static let bentoColumns: Int = 12
    public static let compactGridBreakpoint: CGFloat = 500
    public static let borderWidth = CGFloat(FlashTokens.Launcher.dividerWidth)
    public static let hiddenAlpha: CGFloat = 0
    public static let visibleAlpha: CGFloat = 1
    public static let dimOpacity: Double = 0.45
    public static let fullOpacity: Double = 1.0
    public static let hoverDuration: TimeInterval = 0.14
    public static let popoverWidth: CGFloat = 272
    public static let canvasCornerRadius: CGFloat = 16
    public static let canvasSearchHeight: CGFloat = 40
    public static let canvasOverlayPadH: CGFloat = 16
    public static let canvasOverlayPadV: CGFloat = 9
    public static let sizePillWidth: CGFloat = 24
    public static let sizePillHeight: CGFloat = 22
    public static let galleryColumnsSpacing: CGFloat = 10
    public static let galleryCardPad: CGFloat = 12
    public static let galleryPreviewPad: CGFloat = 10
    public static let galleryCardRadius: CGFloat = 12
    public static let boardRowPadV: CGFloat = 8
    public static let boardRowPadH: CGFloat = 10
    public static let boardSlotPillMinW: CGFloat = 24
    public static let ringCompactSize: CGFloat = 28
    public static let ringCompactStroke: CGFloat = 2.5
    public static let worldClockTimeWidth: CGFloat = 44
    public static let mediaTransportGap: CGFloat = 4
    public static let mediaPlayButtonSize: CGFloat = 24
    public static let mediaSkipButtonSize: CGFloat = 20
    public static let lightShadowRadius: CGFloat = 3
    public static let lightShadowY: CGFloat = 1
    public static let hoverLightAlpha: Double = 0.03
    public static let specularStopLocation: CGFloat = 0.35

    /// Computes total surface height (including top/bottom strip padding and optional pager bar)
    /// for the given row count and pagination state.
    public static func surfaceHeight(rowCount: Int, hasPagination: Bool) -> CGFloat {
        guard rowCount > 0 else { return 0 }
        let rows = CGFloat(min(max(rowCount, 1), 2))
        let cardsH = rows * cardHeight + max(rows - 1, 0) * cardGap
        let pagerH: CGFloat = hasPagination ? (pagerBarHeight + microGap) : 0
        return stripPadTop + cardsH + pagerH + stripPadBottom
    }

    /// Computes inner content height (excluding strip outer top/bottom padding).
    public static func innerHeight(rowCount: Int, hasPagination: Bool) -> CGFloat {
        guard rowCount > 0 else { return 0 }
        let rows = CGFloat(min(max(rowCount, 1), 2))
        let cardsH = rows * cardHeight + max(rows - 1, 0) * cardGap
        let pagerH: CGFloat = hasPagination ? (pagerBarHeight + microGap) : 0
        return cardsH + pagerH
    }

    // MARK: - Typography (100% tokenized sizes)

    public static let eyebrowSize = CGFloat(FlashTokens.Widgets.eyebrowFontSize)
    public static let heroSize = CGFloat(FlashTokens.Widgets.heroFontSize)
    public static let titleSize = CGFloat(FlashTokens.Widgets.titleFontSize)
    public static let subtitleSize = CGFloat(FlashTokens.Widgets.subtitleFontSize)
    public static let microSize = CGFloat(FlashTokens.Widgets.microFontSize)
    public static let keycapSize = CGFloat(FlashTokens.Widgets.keycapFontSize)
    public static let clockHeroSize: CGFloat = 15

    @MainActor public static let titleFont = NSFont.systemFont(ofSize: titleSize, weight: .semibold)
    @MainActor public static let subtitleFont = NSFont.systemFont(ofSize: subtitleSize, weight: .regular)
    @MainActor public static let shortcutFont = NSFont.monospacedSystemFont(ofSize: keycapSize, weight: .medium)
    @MainActor public static let badgeFont = NSFont.monospacedDigitSystemFont(ofSize: eyebrowSize, weight: .semibold)

    public static let eyebrowFont = Font.system(size: eyebrowSize, weight: .semibold)
    public static let statusPillFont = Font.system(size: eyebrowSize, weight: .semibold).monospacedDigit()
    public static let heroFont = Font.system(size: heroSize, weight: .bold).monospacedDigit()
    public static let clockHeroFont = Font.system(size: clockHeroSize, weight: .semibold).monospacedDigit()
    public static let cardTitleFont = Font.system(size: titleSize, weight: .semibold)
    public static let cardSubtitleFont = Font.system(size: subtitleSize, weight: .regular)
    public static let microFont = Font.system(size: microSize, weight: .medium).monospacedDigit()
    public static let keycapFont = Font.system(size: keycapSize, weight: .semibold, design: .monospaced)
    public static let inlinePillFont = Font.system(size: microSize, weight: .semibold)
    public static let iconGlyphFont = Font.system(size: iconGlyphSize, weight: .semibold)
    public static let secondaryGlyphFont = Font.system(size: secondaryGlyphSize, weight: .semibold)
    public static let ringValueFont = Font.system(size: keycapSize, weight: .bold).monospacedDigit()

    public static let previewTitleFont = cardTitleFont
    public static let previewSubtitleFont = cardSubtitleFont
    public static let previewShortcutFont = keycapFont
    public static let previewIconFont = iconGlyphFont

    // MARK: - Semantic Tone & Color Mapping

    /// Resolves a `FlashIconTone` from either a card's `accentTone` wire name, widget id, or icon token.
    public static func iconTone(for idOrTone: String) -> FlashIconTone {
        switch idOrTone.lowercased() {
        case "indigo", "next_event", "calendar": return .indigo
        case "rose", "now_playing", "music": return .rose
        case "sky", "weather", "cloud.sun", "cloud.sun.fill": return .sky
        case "emerald", "system_monitor", "cpu": return .emerald
        case "coral", "focus_timer", "timer": return .coral
        case "azure", "world_clock", "globe": return .azure
        case "amber", "pinned_notes", "note": return .amber
        case "teal", "clipboard_quick", "clipboard": return .teal
        case "violet", "ai_sessions", "sparkles": return .violet
        case "slate", "plugin", "puzzle": return .slate
        default:
            if idOrTone.hasPrefix("plugin:") { return .slate }
            return .indigo
        }
    }

    /// Maps a widget tone/id to its semantic SwiftUI accent color.
    public static func toneColor(_ toneName: String, dark: Bool) -> Color {
        switch iconTone(for: toneName) {
        case .indigo: return FlashTokens.Color.AccentPalette.Blue.fill.swiftUIColor(dark: dark)
        case .rose: return FlashTokens.Color.AccentPalette.Pink.fill.swiftUIColor(dark: dark)
        case .sky: return FlashTokens.Color.Visual.rainSkyBlue.swiftUIColor(dark: dark)
        case .emerald: return FlashTokens.Color.Status.success.swiftUIColor(dark: dark)
        case .coral: return FlashTokens.Color.AccentPalette.Red.fill.swiftUIColor(dark: dark)
        case .azure: return FlashTokens.Color.AccentPalette.Blue.fill.swiftUIColor(dark: dark)
        case .amber: return FlashTokens.Color.Status.warning.swiftUIColor(dark: dark)
        case .teal: return FlashTokens.Color.AccentPalette.Green.fill.swiftUIColor(dark: dark)
        case .violet: return FlashTokens.Color.AccentPalette.Purple.fill.swiftUIColor(dark: dark)
        case .gold: return FlashTokens.Color.Visual.sunGold.swiftUIColor(dark: dark)
        case .slate: return FlashTokens.Color.Text.secondary.swiftUIColor(dark: dark)
        case .magenta: return FlashTokens.Color.AccentPalette.Pink.fill.swiftUIColor(dark: dark)
        }
    }

    static func semanticToken(for widgetIdOrIcon: String) -> FlashThemedColor {
        switch iconTone(for: widgetIdOrIcon) {
        case .indigo, .azure, .sky: return FlashTokens.Color.AccentPalette.Blue.fill
        case .rose, .magenta: return FlashTokens.Color.AccentPalette.Pink.fill
        case .emerald, .teal: return FlashTokens.Color.AccentPalette.Green.fill
        case .coral: return FlashTokens.Color.AccentPalette.Red.fill
        case .amber, .gold: return FlashTokens.Color.AccentPalette.Yellow.fill
        case .violet: return FlashTokens.Color.AccentPalette.Purple.fill
        case .slate: return FlashTokens.Color.Text.secondary
        }
    }

    // MARK: - Crisp Surface Card Chrome (Zero Muddy Accent Wash)

    public static func cardBackgroundGradient(dark: Bool, hovered: Bool) -> LinearGradient {
        if dark {
            let topOpacity = hovered ? 0.085 : 0.055
            let bottomOpacity = hovered ? 0.045 : 0.02
            return LinearGradient(
                colors: [
                    FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: topOpacity),
                    FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: bottomOpacity),
                ],
                startPoint: .top,
                endPoint: .bottom
            )
        }
        let baseOpacity = hovered ? 0.98 : 0.94
        return LinearGradient(
            colors: [
                FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: baseOpacity),
                FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: baseOpacity),
            ],
            startPoint: .top,
            endPoint: .bottom
        )
    }

    public static func cardBaseFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Bg.card.swiftUIColor(dark: true, opacity: 0.88)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.94)
    }

    /// Subtle 1px inner top-edge specular sheen fading to clear over the top 35% of the card.
    public static func topSpecularSheen(dark: Bool) -> LinearGradient {
        let topAlpha = dark ? specularOpacityDark : specularOpacityLight
        return LinearGradient(
            stops: [
                .init(
                    color: FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: topAlpha), location: 0),
                .init(
                    color: FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0),
                    location: specularStopLocation),
            ],
            startPoint: .top,
            endPoint: .bottom
        )
    }

    /// Soft semantic top-left corner aura rendered ONLY when `statusKind` is `"live"` or `"urgent"`.
    public static func semanticCornerAura(tone: String, statusKind: String, dark: Bool) -> RadialGradient? {
        guard statusKind == "live" || statusKind == "urgent" else { return nil }
        let tint =
            statusKind == "urgent"
            ? FlashTokens.Color.Status.danger.swiftUIColor(dark: dark) : toneColor(tone, dark: dark)
        let peak = statusKind == "urgent" ? cornerAuraOpacity * 1.35 : cornerAuraOpacity
        return RadialGradient(
            colors: [tint.opacity(peak), tint.opacity(0)],
            center: .topLeading,
            startRadius: 2,
            endRadius: 96
        )
    }

    public static func cardBorderColor(tone: String, statusKind: String, hovered: Bool, dark: Bool) -> Color {
        if statusKind == "urgent" {
            return FlashTokens.Color.Status.danger.swiftUIColor(dark: dark, opacity: hovered ? 0.52 : 0.36)
        }
        if statusKind == "live" {
            return toneColor(tone, dark: dark).opacity(hovered ? 0.45 : 0.30)
        }
        if dark {
            return FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: hovered ? 0.18 : 0.09)
        }
        return FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: hovered ? 0.92 : 0.75)
    }

    public static func cardShadowColor(dark: Bool) -> Color {
        dark
            ? Color.clear
            : FlashTokens.Color.Chrome.shadow.swiftUIColor(dark: true, opacity: 0.06)
    }

    public static func statusPillBackground(tone: String, statusKind: String, dark: Bool) -> Color {
        switch statusKind {
        case "urgent":
            return FlashTokens.Color.Status.danger.swiftUIColor(dark: dark, opacity: dark ? 0.22 : 0.14)
        case "live":
            return toneColor(tone, dark: dark).opacity(dark ? 0.20 : 0.13)
        case "done":
            return FlashTokens.Color.Status.success.swiftUIColor(dark: dark, opacity: dark ? 0.20 : 0.14)
        default:
            return dark
                ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.07)
                : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.80)
        }
    }

    public static func statusPillForeground(tone: String, statusKind: String, dark: Bool) -> Color {
        switch statusKind {
        case "urgent": return FlashTokens.Color.Status.danger.swiftUIColor(dark: dark)
        case "live": return toneColor(tone, dark: dark)
        case "done": return FlashTokens.Color.Status.success.swiftUIColor(dark: dark)
        default: return FlashTokens.Color.Text.secondary.swiftUIColor(dark: dark)
        }
    }

    public static func inlineControlFill(style: String, tone: String, hovered: Bool, dark: Bool) -> Color {
        if style == "primary" {
            return toneColor(tone, dark: dark).opacity(hovered ? 0.96 : 0.84)
        }
        if dark {
            return FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: hovered ? 0.16 : 0.09)
        }
        return FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: hovered ? 0.96 : 0.80)
    }

    public static func inlineControlForeground(style: String, dark: Bool) -> Color {
        if style == "primary" {
            return FlashIconTone.glyphSwiftUIColor
        }
        return FlashTokens.Color.Text.primary.swiftUIColor(dark: dark)
    }

    public static func keycapOverlayBackground(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Bg.window.swiftUIColor(dark: true, opacity: 0.88)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.95)
    }

    public static func keycapOverlayBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.24)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.85)
    }

    public static func gaugeColor(percent: Int, dark: Bool) -> Color {
        if percent >= 85 {
            return FlashTokens.Color.Status.danger.swiftUIColor(dark: dark)
        }
        if percent >= 70 {
            return FlashTokens.Color.Status.warning.swiftUIColor(dark: dark)
        }
        return FlashTokens.Color.Status.success.swiftUIColor(dark: dark)
    }

    public static func gaugeTrackColor(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.10)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false, opacity: 0.80)
    }

    public static func progressTrackColor(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.11)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false, opacity: 0.65)
    }

    public static func workingHoursDotColor(isWorking: Bool, dark: Bool) -> Color {
        isWorking
            ? FlashTokens.Color.Status.success.swiftUIColor(dark: dark)
            : FlashTokens.Color.Visual.nightIndigo.swiftUIColor(dark: dark, opacity: 0.72)
    }

    public static func weatherGlyphColor(code: Int, isDay: Bool, dark: Bool) -> Color {
        switch code {
        case 0, 1:
            return isDay
                ? FlashTokens.Color.Visual.sunGold.swiftUIColor(dark: dark)
                : FlashTokens.Color.Visual.nightIndigo.swiftUIColor(dark: dark)
        case 2, 3, 45, 48:
            return FlashTokens.Color.Visual.cloudSilver.swiftUIColor(dark: dark)
        case 51...67, 80...82:
            return FlashTokens.Color.Visual.rainSkyBlue.swiftUIColor(dark: dark)
        case 71...77, 85, 86:
            return FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.90)
        case 95...99:
            return FlashTokens.Color.Status.warning.swiftUIColor(dark: dark)
        default:
            return FlashTokens.Color.Visual.sunGold.swiftUIColor(dark: dark)
        }
    }

    public static func weatherSymbolName(code: Int, isDay: Bool) -> String {
        switch code {
        case 0: return isDay ? "sun.max.fill" : "moon.stars.fill"
        case 1, 2: return isDay ? "cloud.sun.fill" : "cloud.moon.fill"
        case 3: return "cloud.fill"
        case 45, 48: return "cloud.fog.fill"
        case 51...57: return "cloud.drizzle.fill"
        case 61...67, 80...82: return "cloud.rain.fill"
        case 71...77, 85, 86: return "cloud.snow.fill"
        case 95...99: return "cloud.bolt.rain.fill"
        default: return isDay ? "cloud.sun.fill" : "cloud.moon.fill"
        }
    }

    public static func colorFromHex(_ hex: String) -> Color? {
        var cleaned = hex.trimmingCharacters(in: .whitespacesAndNewlines)
        if cleaned.hasPrefix("#") {
            cleaned.removeFirst()
        }
        if cleaned.count == 3 {
            cleaned = cleaned.map { "\($0)\($0)" }.joined()
        }
        guard cleaned.count == 6 || cleaned.count == 8, let value = UInt64(cleaned, radix: 16) else {
            return nil
        }
        let rgb = cleaned.count == 8 ? UInt32((value >> 8) & 0xFF_FFFF) : UInt32(value & 0xFF_FFFF)
        return FlashThemedColor.swiftUIColor(rgb)
    }

    public static func canvasShellFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Bg.window.swiftUIColor(dark: true, opacity: 0.94)
            : FlashTokens.Color.Bg.window.swiftUIColor(dark: false, opacity: 0.96)
    }

    public static func canvasOverlayGlassFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Bg.elevated.swiftUIColor(dark: true, opacity: 0.88)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.94)
    }

    public static func canvasBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.12)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.78)
    }

    public static func hairlineDivider(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.08)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false, opacity: 0.75)
    }

    // MARK: - Legacy AppKit Helpers (kept clean, zero muddy full-box accent wash)

    @MainActor
    public static func cardFill(active: Bool, hovered: Bool, for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if isDark {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: hovered ? 0.09 : 0.05)
        }
        let base = FlashColor.cgColor(FlashColor.bgCard, for: view)
        return base.copy(alpha: hovered ? 0.98 : 0.94) ?? base
    }

    @MainActor
    public static func cardBorder(active: Bool, hovered: Bool, for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if active {
            let base = FlashColor.cgColor(FlashColor.accentFill, for: view)
            return base.copy(alpha: hovered ? 0.42 : 0.30) ?? base
        }
        if isDark {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: hovered ? 0.18 : 0.09)
        }
        let base = FlashColor.cgColor(FlashColor.strokeControl, for: view)
        return base.copy(alpha: hovered ? 0.90 : 0.72) ?? base
    }

    public static func previewCardFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.055)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.94)
    }

    public static func previewCardBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.11)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.75)
    }

    /// Maps semantic widget icon tokens returned by Rust `widgets::snapshot` to valid macOS SF Symbols.
    public static func symbolName(for token: String) -> String {
        switch token {
        case "calendar": return "calendar"
        case "music": return "music.note"
        case "cloud.sun": return "cloud.sun.fill"
        case "cpu": return "cpu"
        case "timer": return "timer"
        case "globe": return "globe"
        case "note": return "note.text"
        case "clipboard": return "doc.on.clipboard"
        case "sparkles": return "sparkles"
        case "puzzle": return "puzzlepiece.extension"
        case "video": return "video.fill"
        case "play": return "play.fill"
        case "pause": return "pause.fill"
        case "backward": return "backward.fill"
        case "forward": return "forward.fill"
        case "plus": return "plus"
        case "reset": return "arrow.counterclockwise"
        case "copy": return "doc.on.doc"
        case "battery": return "battery.75percent"
        case "sliders": return "slider.horizontal.3"
        case "circle": return "circle"
        case "arrow.up.right": return "arrow.up.right"
        default: return "square.grid.2x2"
        }
    }
}
