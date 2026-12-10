import AppKit
import Foundation

/// Design tokens, item caps, Space Black Matte card geometry, progress bar metrics, and typography
/// for the Floating Always-on-Top Quick Checklist HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum QuickChecklistMetrics {
    /// Hard limits for checklist items and single-item text length.
    public static let maxItems = 32
    public static let maxTextLength = 160
    /// JSON file name persisted inside Flash's data directory.
    public static let storeFileName = "quick-checklist.json"

    /// Space Black Matte floating card dimensions and spacing in points.
    public static let panelWidth: CGFloat = 336
    public static let minPanelHeight: CGFloat = 220
    public static let maxPanelHeight: CGFloat = 460
    public static let panelHeight: CGFloat = 360
    public static let panelCornerRadius: CGFloat = 14
    public static let inputCornerRadius: CGFloat = 8
    public static let rowCornerRadius: CGFloat = 8
    public static let buttonCornerRadius: CGFloat = 7
    public static let progressCornerRadius: CGFloat = 2
    public static let screenMargin: CGFloat = 20
    public static let padding: CGFloat = 12
    public static let rowGap: CGFloat = 8
    public static let itemGap: CGFloat = 6
    public static let headerHeight: CGFloat = 22
    public static let progressHeight: CGFloat = 4
    public static let inputHeight: CGFloat = 28
    public static let rowHeight: CGFloat = 30
    public static let rowPadX: CGFloat = 8
    public static let footerHeight: CGFloat = 26
    public static let buttonHeight: CGFloat = 24
    public static let iconButtonWidth: CGFloat = 22
    public static let addButtonWidth: CGFloat = 44
    public static let clearButtonWidth: CGFloat = 84
    public static let copyButtonWidth: CGFloat = 74
    public static let checkboxWidth: CGFloat = 20
    public static let deleteButtonWidth: CGFloat = 20
    public static let emptyLabelHeight: CGFloat = 20
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.96
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let rowFillAlpha: CGFloat = 0.05
    public static let progressTrackAlpha: CGFloat = 0.14
    public static let halfDivisor: CGFloat = 2

    /// Fallback screen size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte floating panel background.
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the card and input field.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised surface fill behind buttons and input controls.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Subtle card fill behind each checklist row.
    @MainActor
    public static func rowBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: rowFillAlpha) ?? base
    }

    /// Progress bar track colour.
    public static var progressTrackColor: CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: progressTrackAlpha) ?? base
    }

    /// Champagne accent fill for in-progress completion bar.
    public static var progressFillColor: CGColor {
        FlashTokens.Color.Accent.fill.cgColor(dark: true)
    }

    /// Emerald green fill when all checklist items are completed.
    public static var completedFillColor: CGColor {
        FlashTokens.Color.Status.success.cgColor(dark: true)
    }

    /// Warm ivory primary text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Subtle tertiary text colour for completed items and empty state.
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)

    /// Champagne accent colour for active checkmarks.
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    /// Emerald green check tint when an item is completed.
    public static let completedTextColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)

    /// Typography roles for the Quick Checklist HUD.
    @MainActor public static let titleFont: NSFont = .monospacedDigitSystemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let itemFont: NSFont = .systemFont(ofSize: 12, weight: .regular)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
