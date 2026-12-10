import AppKit
import Foundation

/// Design tokens, Space Black Matte card grid geometry, badge metrics, and keyboard constants for
/// the Visual Window Switcher overlay. Kept inside `Design/` so `ui-values` stays clean.
public enum VisualSwitcherMetrics {
    /// Grid column and visible-row limits.
    public static let minColumns = 1
    public static let maxColumns = 4
    public static let maxVisibleRows = 3
    public static let quickSelectMin = 1
    public static let quickSelectMax = 9

    /// Minimum real on-screen window size included by the live window scanner.
    public static let minWindowWidth: CGFloat = 80
    public static let minWindowHeight: CGFloat = 60
    /// Bounded Accessibility IPC timeout so an unresponsive app never freezes Flash's main actor.
    public static let axMessagingTimeoutSeconds: Float = 0.5
    /// Maximum point difference per edge when matching a `CGWindowList` frame to an `AXUIElement`.
    public static let axFrameMatchTolerancePt: CGFloat = 24

    /// Card geometry in points.
    public static let cardWidth: CGFloat = 224
    public static let cardHeight: CGFloat = 128
    public static let cardCornerRadius: CGFloat = 12
    public static let cardGap: CGFloat = 12
    public static let cardPadding: CGFloat = 12
    public static let cardSelectedBorderWidth: CGFloat = 2
    public static let cardBorderWidth = PanelMetrics.dividerWidth

    /// Overlay panel geometry in points.
    public static let panelPadding: CGFloat = 16
    public static let panelCornerRadius: CGFloat = 16
    public static let panelMinWidth: CGFloat = 500
    public static let panelMaxWidth: CGFloat = 964
    public static let searchRowHeight: CGFloat = 36
    public static let searchCornerRadius: CGFloat = 9
    public static let searchPadX: CGFloat = 12
    public static let searchIconSize: CGFloat = 14
    public static let searchCountWidth: CGFloat = 64
    public static let sectionGap: CGFloat = 12
    public static let footerHeight: CGFloat = 20
    public static let emptyStateHeight: CGFloat = 92
    public static let screenMargin: CGFloat = 24
    public static let halfDivisor: CGFloat = 2

    /// Card internal layout metrics in points.
    public static let iconSize: CGFloat = 36
    public static let iconCornerRadius: CGFloat = 8
    public static let badgeSize: CGFloat = 20
    public static let badgeCornerRadius: CGFloat = 5
    public static let pillHeight: CGFloat = 18
    public static let pillCornerRadius: CGFloat = 9
    public static let pillPadX: CGFloat = 7
    public static let pillMinWidth: CGFloat = 46
    public static let displayPillWidth: CGFloat = 62
    public static let activePillWidth: CGFloat = 46
    public static let itemGap: CGFloat = 6
    public static let textGap: CGFloat = 3
    public static let titleHeight: CGFloat = 18
    public static let subtitleHeight: CGFloat = 16

    /// Key codes for overlay navigation and dismissal.
    public static let escapeKeyCode: UInt16 = 53
    public static let returnKeyCode: UInt16 = 36
    public static let enterKeyCode: UInt16 = 76
    public static let tabKeyCode: UInt16 = 48
    public static let leftArrowKeyCode: UInt16 = 123
    public static let rightArrowKeyCode: UInt16 = 124
    public static let downArrowKeyCode: UInt16 = 125
    public static let upArrowKeyCode: UInt16 = 126

    /// Opacity tokens.
    public static let panelBackgroundAlpha: CGFloat = 0.96
    public static let searchBackgroundAlpha: CGFloat = 0.08
    public static let cardSurfaceAlpha: CGFloat = 0.06
    public static let cardSelectedFillAlpha: CGFloat = 0.18
    public static let badgeBackgroundAlpha: CGFloat = 0.12
    public static let badgeSelectedBackgroundAlpha: CGFloat = 0.30
    public static let pillBackgroundAlpha: CGFloat = 0.10
    public static let activePillBackgroundAlpha: CGFloat = 0.22

    /// Fallback screen size when no `NSScreen` is attached in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte background for the centered overlay panel.
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: panelBackgroundAlpha) ?? base
    }

    /// Subtle hairline border around the overlay panel.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle elevated fill for the top search input container.
    @MainActor
    public static func searchBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: searchBackgroundAlpha) ?? base
    }

    /// Card fill color (subtle matte lift when idle, warm champagne tint when selected).
    @MainActor
    public static func cardBackground(selected: Bool, for view: NSView) -> CGColor {
        if selected {
            let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
            return base.copy(alpha: cardSelectedFillAlpha) ?? base
        }
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: cardSurfaceAlpha) ?? base
    }

    /// Card border color (champagne highlight when selected, subtle stroke otherwise).
    @MainActor
    public static func cardBorder(selected: Bool, for view: NSView) -> CGColor {
        if selected {
            return FlashTokens.Color.Accent.fill.cgColor(dark: true)
        }
        return FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Quick-jump `1..9` badge background.
    @MainActor
    public static func badgeBackground(selected: Bool) -> CGColor {
        let base =
            selected
            ? FlashTokens.Color.Accent.fill.cgColor(dark: true)
            : FlashTokens.Color.Text.primary.cgColor(dark: true)
        let alpha = selected ? badgeSelectedBackgroundAlpha : badgeBackgroundAlpha
        return base.copy(alpha: alpha) ?? base
    }

    /// Display badge pill fill.
    public static var displayPillBackground: CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: pillBackgroundAlpha) ?? base
    }

    /// Active-window emerald status pill fill.
    public static var activePillBackground: CGColor {
        let base = FlashTokens.Color.Status.success.cgColor(dark: true)
        return base.copy(alpha: activePillBackgroundAlpha) ?? base
    }

    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)
    public static let activeStatusColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)

    @MainActor public static let searchFont: NSFont = .systemFont(ofSize: 14, weight: .regular)
    @MainActor public static let cardTitleFont: NSFont = .systemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let cardSubtitleFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let badgeFont: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let pillFont: NSFont = .systemFont(ofSize: 10, weight: .medium)
    @MainActor public static let footerFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let emptyStateFont: NSFont = .systemFont(ofSize: 13, weight: .medium)
    @MainActor public static let searchSymbolConfig = NSImage.SymbolConfiguration(pointSize: 13, weight: .medium)
    @MainActor public static let fallbackIconSymbolConfig = NSImage.SymbolConfiguration(pointSize: 22, weight: .regular)
}
