import AppKit
import Foundation

/// Design tokens, geometry, aspect-ratio/scale constants, and Space Black Matte colours for
/// Multi-Monitor Display Inspector & Window Teleport HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum DisplayInspectorMetrics {
    /// Aspect-ratio normalization and DPI scale constants.
    public static let ultrawideTargetRatio: Double = 21.0 / 9.0
    public static let ultrawideTolerance: Double = 0.08
    public static let notchedMacAspectCenter: Double = 1.542
    public static let notchedMacAspectTolerance: Double = 0.015
    public static let maxCleanAspectComponent = 32
    public static let scalePercentBase: Double = 100.0
    public static let defaultScalePercent = 100

    /// Window teleport clamping and fallback geometry constants in points.
    public static let minWindowWidth: CGFloat = 100
    public static let minWindowHeight: CGFloat = 80
    public static let halfWindowDivisor: CGFloat = 2
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte floating HUD panel dimensions and spacing in points.
    public static let hudWidth: CGFloat = 480
    public static let hudHeight: CGFloat = 340
    public static let minHudWidth: CGFloat = 360
    public static let minHudHeight: CGFloat = 220
    public static let panelCornerRadius: CGFloat = 16
    public static let cardCornerRadius: CGFloat = 10
    public static let buttonCornerRadius: CGFloat = 8
    public static let badgeCornerRadius: CGFloat = 6
    public static let screenMargin: CGFloat = 20
    public static let padding: CGFloat = 14
    public static let rowGap: CGFloat = 10
    public static let itemGap: CGFloat = 8
    public static let cardPaddingX: CGFloat = 12
    public static let cardPaddingY: CGFloat = 10
    public static let cardGap: CGFloat = 8
    public static let headerHeight: CGFloat = 24
    public static let footerHeight: CGFloat = 28
    public static let cardHeight: CGFloat = 58
    public static let buttonHeight: CGFloat = 28
    public static let smallButtonHeight: CGFloat = 24
    public static let iconButtonWidth: CGFloat = 24
    public static let centerButtonWidth: CGFloat = 82
    public static let primaryBadgeWidth: CGFloat = 56
    public static let primaryBadgeHeight: CGFloat = 18
    public static let statusLineHeight: CGFloat = 16
    public static let emptyLabelHeight: CGFloat = 44
    public static let minCardTextWidth: CGFloat = 120
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let backgroundAlpha: CGFloat = 0.96
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let cardFillAlpha: CGFloat = 0.05
    public static let primaryBorderAlpha: CGFloat = 0.45
    public static let halfDivisor: CGFloat = 2
    public static let threeColumnCount: CGFloat = 3
    public static let twoGapCount: CGFloat = 2

    /// Space Black Matte floating panel background (`#0B0B0B` at high opacity).
    @MainActor
    public static func panelBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: backgroundAlpha) ?? base
    }

    /// Hairline border for the floating HUD and display cards.
    @MainActor
    public static func panelBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised surface fill behind action buttons.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Subtle card container fill behind each attached display entry.
    @MainActor
    public static func cardBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: cardFillAlpha) ?? base
    }

    /// Highlighted hairline border for the Primary display card.
    @MainActor
    public static func primaryCardBorder(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: primaryBorderAlpha) ?? base
    }

    /// Accent pill fill for the Primary display tag.
    public static var primaryBadgeFill: CGColor {
        FlashTokens.Color.Accent.fill.cgColor(dark: true)
    }

    /// Warm ivory primary text colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Muted stone secondary text colour.
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)

    /// Subtle tertiary text colour.
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)

    /// Dark ink colour drawn on bright accent badges.
    public static let badgeTextColor: NSColor = FlashTokens.Color.Accent.onFill.nsColor(dark: true)

    /// Typography roles for the Display Inspector & Window Teleport HUD.
    @MainActor public static let titleFont: NSFont = .systemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let cardTitleFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let specFont: NSFont = .monospacedSystemFont(ofSize: 11, weight: .medium)
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let badgeFont: NSFont = .systemFont(ofSize: 10, weight: .bold)
    @MainActor public static let statusFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let buttonSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
