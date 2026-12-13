import AppKit
import Foundation

/// Layout dimensions and colors for the opt-in Root Search Widget Strip, sourced exclusively from
/// generated `FlashTokens.Widgets.*` and semantic theme tokens.
public enum WidgetMetrics {
    public static let stripHeight = CGFloat(FlashTokens.Widgets.stripHeight)
    public static let cardMinWidth = CGFloat(FlashTokens.Widgets.cardMinWidth)
    public static let cardMaxWidth = CGFloat(FlashTokens.Widgets.cardMaxWidth)
    public static let cardHeight = CGFloat(FlashTokens.Widgets.cardHeight)
    public static let cardRadius = CGFloat(FlashTokens.Widgets.cardRadius)
    public static let cardPaddingH = CGFloat(FlashTokens.Widgets.cardPaddingH)
    public static let cardPaddingV = CGFloat(FlashTokens.Widgets.cardPaddingV)
    public static let cardGap = CGFloat(FlashTokens.Widgets.cardGap)
    public static let stripPadBottom = CGFloat(FlashTokens.Widgets.stripPadBottom)
    public static let totalStripHeight = stripHeight + stripPadBottom

    public static let iconBoxSize: CGFloat = 26
    public static let iconBoxRadius: CGFloat = 7
    public static let iconGlyphSize: CGFloat = 13
    public static let badgePadH: CGFloat = 6
    public static let badgePadV: CGFloat = 2
    public static let badgeDoublePadH: CGFloat = badgePadH * 2
    public static let badgeDoublePadV: CGFloat = badgePadV * 2
    public static let badgeHalfPadH: CGFloat = badgePadH / 2
    public static let badgeHalfPadV: CGFloat = badgePadV / 2
    public static let badgeMaxWidthShare: CGFloat = 0.5
    public static let badgeRadius: CGFloat = 5
    public static let textGap: CGFloat = 2
    public static let innerGap: CGFloat = 8
    public static let secondaryButtonSize: CGFloat = 20
    public static let borderWidth = CGFloat(FlashTokens.Launcher.dividerWidth)

    @MainActor public static let titleFont = NSFont.systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let subtitleFont = NSFont.systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let badgeFont = NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .medium)
    @MainActor public static let shortcutFont = NSFont.monospacedSystemFont(ofSize: 10, weight: .medium)

    @MainActor
    public static func cardFill(active: Bool, hovered: Bool, for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if active {
            let base = FlashColor.cgColor(FlashColor.accentFill, for: view)
            let alpha: CGFloat = hovered ? (isDark ? 0.22 : 0.16) : (isDark ? 0.14 : 0.10)
            return base.copy(alpha: alpha) ?? base
        }
        let base = FlashColor.cgColor(FlashColor.bgCard, for: view)
        let alpha: CGFloat = hovered ? (isDark ? 0.72 : 0.94) : (isDark ? 0.52 : 0.82)
        return base.copy(alpha: alpha) ?? base
    }

    @MainActor
    public static func cardBorder(active: Bool, hovered: Bool, for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if active {
            let base = FlashColor.cgColor(FlashColor.accentFill, for: view)
            let alpha: CGFloat = hovered ? 0.55 : 0.36
            return base.copy(alpha: alpha) ?? base
        }
        if isDark {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: hovered ? 0.16 : 0.09)
        }
        return FlashColor.cgColor(FlashColor.strokeDivider, for: view)
    }

    @MainActor
    public static func iconBoxFill(active: Bool, for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if active {
            let base = FlashColor.cgColor(FlashColor.accentFill, for: view)
            return base.copy(alpha: isDark ? 0.24 : 0.18) ?? base
        }
        let base = FlashColor.cgColor(FlashColor.fillControl, for: view)
        return base.copy(alpha: isDark ? 0.75 : 0.90) ?? base
    }

    @MainActor
    public static func badgeFill(active: Bool, for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if active {
            let base = FlashColor.cgColor(FlashColor.accentFill, for: view)
            return base.copy(alpha: isDark ? 0.26 : 0.16) ?? base
        }
        let base = FlashColor.cgColor(FlashColor.fillControl, for: view)
        return base.copy(alpha: isDark ? 0.55 : 0.75) ?? base
    }

    @MainActor
    public static func shortcutFill(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        if isDark {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: 0.08)
        }
        return FlashColor.cgColor(FlashColor.fillKeycap, for: view)
    }

    /// Maps semantic widget icon tokens returned by Rust `widgets::snapshot` to valid macOS SF Symbols.
    public static func symbolName(for token: String) -> String {
        switch token {
        case "calendar": return "calendar"
        case "music": return "music.note"
        case "focus": return "target"
        case "note": return "note.text"
        case "sparkles": return "sparkles"
        case "puzzle": return "puzzlepiece.extension"
        default: return "square.grid.2x2"
        }
    }
}
