import AppKit
import Foundation
import SwiftUI

/// Layout dimensions and Liquid Glass colors for the opt-in Root Search Widget Strip, sourced
/// exclusively from generated `FlashTokens.Widgets.*` and semantic theme tokens.
public enum WidgetMetrics {
    public static let stripHeight = CGFloat(FlashTokens.Widgets.stripHeight)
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
    public static let stripInset = CGFloat(FlashTokens.Launcher.contentInset)

    public static let iconBoxSize = CGFloat(FlashTokens.Widgets.iconBoxSize)
    public static let iconBoxRadius = CGFloat(FlashTokens.Widgets.iconBoxRadius)
    public static let iconGlyphSize = CGFloat(FlashTokens.Widgets.iconGlyphSize)
    public static let secondaryButtonSize = CGFloat(FlashTokens.Widgets.secondaryButtonSize)
    public static let secondaryGlyphSize: CGFloat = 10
    public static let secondaryRadius: CGFloat = secondaryButtonSize / 2
    public static let shortcutPadH: CGFloat = 4
    public static let shortcutPadV: CGFloat = 1.5
    public static let shortcutDoublePadH: CGFloat = shortcutPadH * 2
    public static let shortcutDoublePadV: CGFloat = shortcutPadV * 2
    public static let shortcutRadius: CGFloat = 5
    public static let activeDotSize: CGFloat = 6
    public static let titleSubtitleGap: CGFloat = 2
    public static let innerGap: CGFloat = 8
    public static let trailingGap: CGFloat = 4
    public static let borderWidth = CGFloat(FlashTokens.Launcher.dividerWidth)
    public static let hiddenAlpha: CGFloat = 0
    public static let visibleAlpha: CGFloat = 1

    @MainActor public static let titleFont = NSFont.systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let subtitleFont = NSFont.systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let shortcutFont = NSFont.monospacedSystemFont(ofSize: 9.5, weight: .medium)
    @MainActor public static let badgeFont = NSFont.monospacedDigitSystemFont(ofSize: 9.5, weight: .medium)

    public static let previewTitleFont = Font.system(size: 12, weight: .semibold)
    public static let previewSubtitleFont = Font.system(size: 11, weight: .regular)
    public static let previewShortcutFont = Font.system(size: 9.5, weight: .medium, design: .monospaced)
    public static let previewIconFont = Font.system(size: iconGlyphSize, weight: .semibold)

    /// Maps a widget id or icon token to a semantic accent palette color so every widget is
    /// immediately scannable at a glance without noisy visual clutter.
    static func semanticToken(for widgetIdOrIcon: String) -> FlashThemedColor {
        switch widgetIdOrIcon {
        case "next_event", "calendar":
            return FlashTokens.Color.AccentPalette.Blue.fill
        case "now_playing", "music":
            return FlashTokens.Color.AccentPalette.Pink.fill
        case "pinned_notes", "note":
            return FlashTokens.Color.AccentPalette.Yellow.fill
        case "ai_sessions", "sparkles":
            return FlashTokens.Color.AccentPalette.Purple.fill
        default:
            return FlashTokens.Color.AccentPalette.Blue.fill
        }
    }

    /// Maps a widget id or icon token to a `FlashIconTone` for Settings rows.
    public static func iconTone(for widgetIdOrIcon: String) -> FlashIconTone {
        switch widgetIdOrIcon {
        case "next_event", "calendar": return .indigo
        case "now_playing", "music": return .rose
        case "pinned_notes", "note": return .amber
        case "ai_sessions", "sparkles": return .violet
        default: return .sky
        }
    }

    @MainActor
    public static func cardFill(active: Bool, hovered: Bool, for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if active {
            let base = FlashColor.cgColor(FlashColor.accentFill, for: view)
            let alpha: CGFloat = hovered ? (isDark ? 0.20 : 0.16) : (isDark ? 0.14 : 0.10)
            return base.copy(alpha: alpha) ?? base
        }
        if isDark {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: hovered ? 0.11 : 0.06)
        }
        let base = FlashColor.cgColor(FlashColor.bgCard, for: view)
        return base.copy(alpha: hovered ? 0.94 : 0.78) ?? base
    }

    @MainActor
    public static func cardBorder(active: Bool, hovered: Bool, for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if active {
            let base = FlashColor.cgColor(FlashColor.accentFill, for: view)
            let alpha: CGFloat = hovered ? 0.56 : 0.40
            return base.copy(alpha: alpha) ?? base
        }
        if isDark {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: hovered ? 0.22 : 0.11)
        }
        let base = FlashColor.cgColor(FlashColor.strokeControl, for: view)
        return base.copy(alpha: hovered ? 0.90 : 0.65) ?? base
    }

    @MainActor
    public static func iconBoxFill(widgetID: String, iconToken: String, active: Bool, for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if active {
            let base = FlashColor.cgColor(FlashColor.accentFill, for: view)
            return base.copy(alpha: isDark ? 0.22 : 0.16) ?? base
        }
        let token = semanticToken(for: widgetID.isEmpty ? iconToken : widgetID)
        return token.cgColor(dark: isDark, alpha: isDark ? 0.16 : 0.14)
    }

    @MainActor
    public static func iconTint(widgetID: String, iconToken: String, active: Bool) -> NSColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if active {
            return FlashColor.accentText
        }
        let token = semanticToken(for: widgetID.isEmpty ? iconToken : widgetID)
        return token.nsColor(dark: isDark)
    }

    @MainActor
    public static func shortcutFill(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if isDark {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: 0.07)
        }
        let base = FlashColor.cgColor(FlashColor.fillControl, for: view)
        return base.copy(alpha: 0.75) ?? base
    }

    @MainActor
    public static func shortcutBorder(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if isDark {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: 0.12)
        }
        let base = FlashColor.cgColor(FlashColor.strokeControl, for: view)
        return base.copy(alpha: 0.55) ?? base
    }

    @MainActor
    public static func secondaryFill(hovered: Bool, for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if isDark {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: hovered ? 0.16 : 0.10)
        }
        let base = FlashColor.cgColor(FlashColor.fillControl, for: view)
        return base.copy(alpha: hovered ? 0.95 : 0.80) ?? base
    }

    // MARK: SwiftUI Preview Helpers (Settings > Widgets)

    public static func previewCardFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.06)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.88)
    }

    public static func previewCardBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.12)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.75)
    }

    public static func previewIconBoxFill(widgetID: String, dark: Bool) -> Color {
        semanticToken(for: widgetID).swiftUIColor(dark: dark, opacity: dark ? 0.18 : 0.14)
    }

    public static func previewIconColor(widgetID: String, dark: Bool) -> Color {
        semanticToken(for: widgetID).swiftUIColor(dark: dark)
    }

    public static func previewShortcutFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.07)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.75)
    }

    public static func previewShortcutBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.12)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.55)
    }

    /// Maps semantic widget icon tokens returned by Rust `widgets::snapshot` to valid macOS SF Symbols.
    public static func symbolName(for token: String) -> String {
        switch token {
        case "calendar": return "calendar"
        case "music": return "music.note"
        case "note": return "note.text"
        case "sparkles": return "sparkles"
        case "puzzle": return "puzzlepiece.extension"
        default: return "square.grid.2x2"
        }
    }
}
