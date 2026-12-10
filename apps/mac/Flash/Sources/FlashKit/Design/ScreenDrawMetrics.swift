import AppKit
import Foundation

/// Design tokens, stroke/point caps, arrowhead geometry, and Space Black Matte toolbar styling for
/// Live Screen Annotation & Quick Drawing Overlay. Kept inside `Design/` so `ui-values` stays clean.
public enum ScreenDrawMetrics {
    /// Stroke thickness bounds and step in points (`2...12 pt`, default `4 pt`).
    public static let minThicknessPt: CGFloat = 2
    public static let maxThicknessPt: CGFloat = 12
    public static let defaultThicknessPt: CGFloat = 4
    public static let thicknessStepPt: CGFloat = 2

    /// Memory caps so long annotation sessions stay bounded in RAM.
    public static let maxStrokes = 200
    public static let maxPointsPerStroke = 2_000

    /// Arrowhead wing geometry constants.
    public static let arrowHeadBaseLength: CGFloat = 12
    public static let arrowHeadThicknessFactor: CGFloat = 2.6
    public static let arrowWingAngleRadians: Double = 0.46
    public static let minArrowVectorLength: Double = 0.001

    /// Highlight and shape drawing constants.
    public static let highlightAlpha: CGFloat = 0.34
    public static let highlightWidthMultiplier: CGFloat = 3.2
    public static let rectCornerRadius: CGFloat = 4

    /// Space Black Matte top-center floating toolbar dimensions and spacing in points.
    public static let toolbarWidth: CGFloat = 556
    public static let toolbarHeight: CGFloat = 42
    public static let toolbarTopMargin: CGFloat = 20
    public static let toolbarCornerRadius: CGFloat = 12
    public static let toolbarPadX: CGFloat = 10
    public static let toolbarGap: CGFloat = 6
    public static let buttonHeight: CGFloat = 28
    public static let buttonCornerRadius: CGFloat = 7
    public static let penButtonWidth: CGFloat = 42
    public static let arrowButtonWidth: CGFloat = 50
    public static let boxButtonWidth: CGFloat = 40
    public static let highlightButtonWidth: CGFloat = 68
    public static let inkSwatchSize: CGFloat = 20
    public static let inkSwatchRadius: CGFloat = 10
    public static let inkSelectedBorderWidth: CGFloat = 2
    public static let actionButtonWidth: CGFloat = 46
    public static let doneButtonWidth: CGFloat = 74
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let toolbarBgAlpha: CGFloat = 0.94
    public static let surfaceFillAlpha: CGFloat = 0.08
    public static let selectedFillAlpha: CGFloat = 0.22
    public static let canvasCaptureAlpha: CGFloat = 0.004
    public static let halfDivisor: CGFloat = 2

    /// Keyboard virtual key code for Escape (`Esc`).
    public static let escKeyCode: UInt16 = 53

    /// Fallback screen size when no `NSScreen` is available in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Nearly invisible capture fill so AppKit delivers mouse events across the transparent canvas.
    public static var canvasCaptureColor: NSColor {
        FlashTokens.Color.Bg.window.nsColor(dark: true).withAlphaComponent(canvasCaptureAlpha)
    }

    /// Space Black Matte toolbar background (`#0B0B0B` at high opacity).
    @MainActor
    public static func toolbarBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Bg.window.cgColor(dark: true)
        return base.copy(alpha: toolbarBgAlpha) ?? base
    }

    /// Hairline border for the toolbar and unselected buttons.
    @MainActor
    public static func toolbarBorder(for view: NSView) -> CGColor {
        FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Subtle raised background behind toolbar buttons.
    @MainActor
    public static func surfaceBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceFillAlpha) ?? base
    }

    /// Highlighted background behind the active tool button.
    @MainActor
    public static func selectedToolBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: selectedFillAlpha) ?? base
    }

    /// Active swatch border ring colour.
    public static var selectedSwatchBorder: CGColor {
        FlashTokens.Color.Text.primary.cgColor(dark: true)
    }

    /// Studio ink colour mapped from design tokens (`Champagne`, `Amber`, `Crimson`, `Emerald`).
    public static func inkColor(for ink: DrawInk, isHighlight: Bool = false) -> NSColor {
        let base: NSColor
        switch ink {
        case .champagne:
            base = FlashTokens.Color.Accent.fill.nsColor(dark: true)
        case .amber:
            base = FlashTokens.Color.Status.warning.nsColor(dark: true)
        case .crimson:
            base = FlashTokens.Color.Status.danger.nsColor(dark: true)
        case .emerald:
            base = FlashTokens.Color.Status.success.nsColor(dark: true)
        }
        return isHighlight ? base.withAlphaComponent(highlightAlpha) : base
    }

    /// Warm ivory primary button label colour.
    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)

    /// Champagne accent label colour for selected tool buttons.
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)

    /// Typography roles for the compact annotation toolbar.
    @MainActor public static let controlFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let selectedControlFont: NSFont = .systemFont(ofSize: 11, weight: .semibold)
}
