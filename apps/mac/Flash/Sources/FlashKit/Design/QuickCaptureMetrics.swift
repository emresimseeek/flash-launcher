import AppKit
import CoreGraphics
import Foundation

/// Design tokens and geometry constants for the Quick Capture native screenshot & annotation overlay.
/// Every visual constant lives here so overlay views stay free of raw literals.
public enum QuickCaptureMetrics {
    // MARK: - Selection & Scrim (Raycast Dark + Coral)
    public static let overlayClearBackground = NSColor.clear
    public static let scrimColor = NSColor(srgbRed: 0.0, green: 0.0, blue: 0.0, alpha: 0.42)
    public static let selectionBorderColor = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.94)
    public static let selectionBorderDash: [CGFloat] = [5, 4]
    public static let selectionBorderWidth: CGFloat = 1.25
    public static let selectionMinSize: CGFloat = 8
    public static let handleSize: CGFloat = 8
    public static let handleHoverSize: CGFloat = 10.5
    public static let handleCornerRadius: CGFloat = 2.0
    public static let handleHitRadius: CGFloat = 11
    public static let handleFillColor = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 1.0)
    public static let handleHoverFillColor = NSColor(srgbRed: 1.0, green: 0.388, blue: 0.388, alpha: 1.0)
    public static let handleStrokeColor = NSColor(srgbRed: 0.07, green: 0.07, blue: 0.08, alpha: 0.92)
    public static let handleStrokeWidth: CGFloat = 1.0

    // MARK: - Elevation & Tooltip
    public static let toolbarShadowColor = NSColor(srgbRed: 0.0, green: 0.0, blue: 0.0, alpha: 0.52)
    public static let toolbarShadowOffsetY: CGFloat = -6
    public static let toolbarShadowBlur: CGFloat = 18
    public static let tooltipBackground = NSColor(srgbRed: 0.07, green: 0.07, blue: 0.08, alpha: 0.96)
    public static let tooltipBorder = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.14)
    public static let tooltipCornerRadius: CGFloat = 7
    public static let tooltipPadX: CGFloat = 8
    public static let tooltipPadY: CGFloat = 4
    public static let tooltipGap: CGFloat = 7
    public static let tooltipFontSize: CGFloat = 11.0
    public static let thicknessDotMin: CGFloat = 4.0
    public static let thicknessDotMax: CGFloat = 12.0
    public static let doubleClickCount: Int = 2

    // MARK: - Hint & Dimension Badges
    public static let badgeBackground = NSColor(srgbRed: 0.07, green: 0.07, blue: 0.08, alpha: 0.92)
    public static let badgeBorder = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.14)
    public static let badgeTextColor = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.96)
    public static let badgeMutedTextColor = NSColor(srgbRed: 0.62, green: 0.62, blue: 0.65, alpha: 0.95)
    public static let badgeCornerRadius: CGFloat = 7
    public static let badgePadX: CGFloat = 9
    public static let badgePadY: CGFloat = 4
    public static let badgeGap: CGFloat = 8
    public static let badgeFontSize: CGFloat = 11.5
    public static let hintTopInset: CGFloat = 34
    public static let hintCornerRadius: CGFloat = 10
    public static let hintPadX: CGFloat = 14
    public static let hintPadY: CGFloat = 7
    public static let hintFontSize: CGFloat = 12.5

    // MARK: - Floating Toolbars (Raycast Dark + Coral)
    public static let toolbarBackground = NSColor(srgbRed: 0.07, green: 0.07, blue: 0.08, alpha: 0.94)
    public static let toolbarBorder = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.12)
    public static let toolbarBorderWidth: CGFloat = 1.0
    public static let toolbarCornerRadius: CGFloat = 10
    public static let toolbarPadding: CGFloat = 5
    public static let toolbarGap: CGFloat = 8
    public static let toolbarScreenMargin: CGFloat = 10
    public static let toolbarButtonSize: CGFloat = 30
    public static let toolbarButtonSpacing: CGFloat = 3
    public static let toolbarButtonCornerRadius: CGFloat = 7
    public static let toolbarDividerThickness: CGFloat = 1
    public static let toolbarDividerInset: CGFloat = 5
    public static let toolbarDividerColor = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.10)
    public static let toolbarButtonHoverBg = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.08)
    public static let toolbarButtonActiveBg = NSColor(srgbRed: 1.0, green: 0.388, blue: 0.388, alpha: 0.20)
    public static let toolbarButtonActiveBorder = NSColor(srgbRed: 1.0, green: 0.388, blue: 0.388, alpha: 0.44)
    public static let toolbarPrimaryBg = NSColor(srgbRed: 1.0, green: 0.388, blue: 0.388, alpha: 1.0)
    public static let toolbarPrimaryInk = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 1.0)
    public static let toolbarIconColor = NSColor(srgbRed: 0.94, green: 0.94, blue: 0.96, alpha: 0.92)
    public static let toolbarDisabledIconColor = NSColor(srgbRed: 0.55, green: 0.55, blue: 0.60, alpha: 0.45)
    public static let toolbarIconPointSize: CGFloat = 13.5
    public static let toolbarActionLabelSize: CGFloat = 11.5
    public static let toolbarActionPadX: CGFloat = 9
    public static let toolbarActionHeight: CGFloat = 28
    public static let swatchDotSize: CGFloat = 14
    public static let swatchRingWidth: CGFloat = 1.5
    public static let swatchPopoverPadding: CGFloat = 6
    public static let swatchPopoverSpacing: CGFloat = 6

    // MARK: - Annotation Ink Palette
    public static let inkCrimson = NSColor(srgbRed: 0.94, green: 0.27, blue: 0.27, alpha: 1.0)
    public static let inkAmber = NSColor(srgbRed: 0.96, green: 0.65, blue: 0.14, alpha: 1.0)
    public static let inkEmerald = NSColor(srgbRed: 0.13, green: 0.77, blue: 0.47, alpha: 1.0)
    public static let inkSky = NSColor(srgbRed: 0.23, green: 0.56, blue: 0.97, alpha: 1.0)
    public static let inkChampagne = NSColor(srgbRed: 0.96, green: 0.94, blue: 0.89, alpha: 1.0)
    public static let inkBlack = NSColor(srgbRed: 0.08, green: 0.08, blue: 0.09, alpha: 1.0)

    // MARK: - Drawing Geometry
    public static let defaultThickness: CGFloat = 3.5
    public static let minThickness: CGFloat = 2.0
    public static let maxThickness: CGFloat = 14.0
    public static let thicknessStep: CGFloat = 1.5
    public static let markerWidthMultiplier: CGFloat = 4.2
    public static let markerAlpha: CGFloat = 0.36
    public static let arrowHeadLengthMultiplier: CGFloat = 4.2
    public static let arrowHeadMinLength: CGFloat = 13.0
    public static let arrowHeadAngleRad: CGFloat = .pi / 6.5
    public static let rectCornerRadius: CGFloat = 3.0
    public static let blurBlockSizePx: Int = 14
    public static let blurMinBlockSizePx: Int = 6
    public static let blurPreviewBorderColor = NSColor(srgbRed: 0.96, green: 0.94, blue: 0.89, alpha: 0.60)

    // MARK: - Inline Text Editor
    public static let textBaseFontSize: CGFloat = 15.0
    public static let textThicknessFontScale: CGFloat = 1.6
    public static let textEditorMinWidth: CGFloat = 140
    public static let textEditorHeight: CGFloat = 28
    public static let textEditorPadX: CGFloat = 6
    public static let textEditorPadY: CGFloat = 3
    public static let textEditorExtraWidth: CGFloat = 24
    public static let textOutlineWidth: CGFloat = -2.4
    public static let textOutlineColor = NSColor(srgbRed: 0.04, green: 0.04, blue: 0.05, alpha: 0.78)
    public static let textFieldBg = NSColor(srgbRed: 0.06, green: 0.06, blue: 0.07, alpha: 0.72)
    public static let rgbaBytesPerPixel: Int = 4
    public static let rgbaRedChannel: Int = 0
    public static let rgbaGreenChannel: Int = 1
    public static let rgbaBlueChannel: Int = 2
    public static let rgbaAlphaChannel: Int = 3

    // MARK: - Tokenized Fonts & Symbol Config
    public static var badgeFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: badgeFontSize, weight: .medium) }
    public static var tooltipFont: NSFont { NSFont.systemFont(ofSize: tooltipFontSize, weight: .medium) }
    public static var hintFont: NSFont { NSFont.systemFont(ofSize: hintFontSize, weight: .medium) }
    public static var actionLabelFont: NSFont { NSFont.systemFont(ofSize: toolbarActionLabelSize, weight: .medium) }
    public static var actionPrimaryFont: NSFont { NSFont.systemFont(ofSize: toolbarActionLabelSize, weight: .semibold) }
    public static var toolbarSymbolConfig: NSImage.SymbolConfiguration {
        NSImage.SymbolConfiguration(pointSize: toolbarIconPointSize, weight: .medium)
    }

    public static func annotationTextFont(size: CGFloat) -> NSFont {
        NSFont.systemFont(ofSize: size, weight: .semibold)
    }

    public static func markerColor(for base: NSColor) -> NSColor {
        base.withAlphaComponent(markerAlpha)
    }

    // MARK: - Keyboard Codes & Nudge
    public static let escKeyCode: UInt16 = 53
    public static let returnKeyCode: UInt16 = 36
    public static let enterKeyCode: UInt16 = 76
    public static let leftArrowKeyCode: UInt16 = 123
    public static let rightArrowKeyCode: UInt16 = 124
    public static let downArrowKeyCode: UInt16 = 125
    public static let upArrowKeyCode: UInt16 = 126
    public static let nudgeSmallPt: CGFloat = 1
    public static let nudgeLargePt: CGFloat = 10
    public static let maxAnnotations: Int = 400
    public static let maxPointsPerStroke: Int = 4096
    public static let screenRecordingSettingsURL = URL(
        string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
    )!
}
