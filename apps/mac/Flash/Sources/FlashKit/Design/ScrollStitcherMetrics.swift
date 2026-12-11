import AppKit
import Foundation

/// Design tokens, OOM/overlap algorithm limits, Space Black Matte HUD geometry, and export
/// constants for the Scrolling Capture Stitcher HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum ScrollStitcherMetrics {
    /// Safety caps and overlap-detection algorithm constants.
    public static let maxFrames = 32
    public static let autoScrollMaxFrames = 16
    public static let autoScrollHideDelayUs: useconds_t = 250_000
    public static let autoScrollSettleUs: useconds_t = 360_000
    public static let autoScrollStepPixels: Int32 = -520
    public static let autoScrollMinWindowSide: CGFloat = 120
    public static let autoScrollBottomMatchMaxDelta: Double = 2.0
    public static let autoScrollBandInsetFraction: Double = 0.2
    public static let autoScrollSampleGrid = 24
    public static let maxOutputHeight = 16_384
    public static let maxStickyCropPx = 160
    public static let stickyStepPx = 8
    public static let manualOverlapStepPx = 4
    public static let minOverlapCandidatePx = 8
    public static let maxOverlapPercent = 85
    public static let percentScale = 100
    public static let bytesPerPixel = 4
    public static let bitsPerComponent = 8
    public static let rgbChannelCount = 3
    public static let maxChannelDelta = 255
    public static let sampleColumnsTarget = 64
    public static let coarseOverlapRowThreshold = 48
    public static let coarseRowStride = 2
    public static let refineRadiusPx = 4
    public static let maxAcceptedMeanChannelError: Double = 24
    /// Minimum vertical pixel delta required inside an overlap band so flat whitespace never falsely matches.
    public static let minOverlapContrast = 12
    /// Error tie threshold used when comparing floating-point mean channel errors.
    public static let overlapErrorTieEpsilon: Double = 0.000_001
    public static let confidenceHighThreshold = 85
    public static let confidenceMediumThreshold = 50
    public static let maxCollisionAttempts = 999

    /// Collision-free PNG export naming.
    public static let exportFilePrefix = "flash-scroll-stitch-"
    public static let exportFileExtension = "png"

    /// Overlay panel dimensions in points.
    public static let panelWidth: CGFloat = 604
    public static let panelHeight: CGFloat = 532
    public static let panelCornerRadius: CGFloat = 16
    public static let panelPadding: CGFloat = 16
    public static let sectionGap: CGFloat = 10
    public static let itemGap: CGFloat = 8
    public static let smallGap: CGFloat = 4
    public static let halfDivisor: CGFloat = 2
    public static let screenMargin: CGFloat = 24
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let dropBorderWidth: CGFloat = 1.5
    public static let selectedBorderWidth: CGFloat = 1.5

    /// Header, drop zone, toolbars, rows, and footer geometry in points.
    public static let headerHeight: CGFloat = 26
    public static let closeButtonSize: CGFloat = 22
    public static let dropZoneHeight: CGFloat = 56
    public static let dropZoneCornerRadius: CGFloat = 11
    public static let dropZonePadX: CGFloat = 12
    public static let toolbarHeight: CGFloat = 28
    public static let stickyBarHeight: CGFloat = 28
    public static let exportBarHeight: CGFloat = 30
    public static let actionButtonHeight: CGFloat = 26
    public static let actionButtonCornerRadius: CGFloat = 7
    public static let smallButtonWidth: CGFloat = 26
    public static let smallButtonHeight: CGFloat = 22
    public static let autoScrollButtonWidth: CGFloat = 168
    public static let addClipButtonWidth: CGFloat = 94
    public static let addFilesButtonWidth: CGFloat = 82
    public static let captureButtonWidth: CGFloat = 104
    public static let clearButtonWidth: CGFloat = 56
    public static let copyButtonWidth: CGFloat = 152
    public static let saveButtonWidth: CGFloat = 116
    public static let stickyLabelWidth: CGFloat = 122
    public static let footerHeight: CGFloat = 20

    /// Per-frame row geometry in points.
    public static let rowHeight: CGFloat = 58
    public static let rowGap: CGFloat = 8
    public static let rowCornerRadius: CGFloat = 10
    public static let rowPadX: CGFloat = 10
    public static let titleHeight: CGFloat = 18
    public static let subtitleHeight: CGFloat = 15
    public static let pillHeight: CGFloat = 18
    public static let pillCornerRadius: CGFloat = 9
    public static let overlapPillWidth: CGFloat = 86
    public static let confidencePillWidth: CGFloat = 54
    public static let nudgeButtonWidth: CGFloat = 32

    /// Key codes for HUD shortcuts.
    public static let escapeKeyCode: UInt16 = 53

    /// Opacity tokens.
    public static let panelBackgroundAlpha: CGFloat = 0.96
    public static let surfaceAlpha: CGFloat = 0.06
    public static let selectedFillAlpha: CGFloat = 0.14
    public static let dropHighlightAlpha: CGFloat = 0.18
    public static let buttonAlpha: CGFloat = 0.10
    public static let accentButtonAlpha: CGFloat = 0.24
    public static let pillAlpha: CGFloat = 0.22

    /// Fallback screen frame when no `NSScreen` is attached in headless tests.
    public static let fallbackScreenWidth: CGFloat = 1440
    public static let fallbackScreenHeight: CGFloat = 900

    /// Space Black Matte HUD background.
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

    /// Drop zone fill (champagne wash when dragging images over).
    @MainActor
    public static func dropZoneBackground(highlighted: Bool, for view: NSView) -> CGColor {
        if highlighted {
            let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
            return base.copy(alpha: dropHighlightAlpha) ?? base
        }
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceAlpha) ?? base
    }

    /// Drop zone border color.
    @MainActor
    public static func dropZoneBorder(highlighted: Bool, for view: NSView) -> CGColor {
        if highlighted {
            return FlashTokens.Color.Accent.fill.cgColor(dark: true)
        }
        return FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Frame row card fill.
    @MainActor
    public static func rowBackground(selected: Bool, for view: NSView) -> CGColor {
        if selected {
            let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
            return base.copy(alpha: selectedFillAlpha) ?? base
        }
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceAlpha) ?? base
    }

    /// Frame row border.
    @MainActor
    public static func rowBorder(selected: Bool, for view: NSView) -> CGColor {
        if selected {
            return FlashTokens.Color.Accent.fill.cgColor(dark: true)
        }
        return FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Neutral dark button fill.
    @MainActor
    public static func buttonBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: buttonAlpha) ?? base
    }

    /// Champagne accent fill for primary export buttons.
    public static var accentButtonBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: accentButtonAlpha) ?? base
    }

    /// Overlap pill fill (cool blue).
    public static var overlapPillBackground: CGColor {
        let base = FlashTokens.Color.AccentPalette.Blue.fill.cgColor(dark: true)
        return base.copy(alpha: pillAlpha) ?? base
    }

    /// Confidence pill fill based on match score (`0...100%`).
    public static func confidencePillBackground(percent: Int) -> CGColor {
        if percent >= confidenceHighThreshold {
            let base = FlashTokens.Color.Status.success.cgColor(dark: true)
            return base.copy(alpha: pillAlpha) ?? base
        }
        if percent >= confidenceMediumThreshold {
            let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
            return base.copy(alpha: pillAlpha) ?? base
        }
        let base = FlashTokens.Color.Status.warning.cgColor(dark: true)
        return base.copy(alpha: pillAlpha) ?? base
    }

    /// Confidence text color based on match score (`0...100%`).
    public static func confidenceTextColor(percent: Int) -> NSColor {
        if percent >= confidenceHighThreshold {
            return FlashTokens.Color.Status.success.nsColor(dark: true)
        }
        if percent >= confidenceMediumThreshold {
            return FlashTokens.Color.Accent.fill.nsColor(dark: true)
        }
        return FlashTokens.Color.Status.warning.nsColor(dark: true)
    }

    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)
    public static let overlapTextColor: NSColor = FlashTokens.Color.AccentPalette.Blue.text.nsColor(dark: true)
    public static let dangerTextColor: NSColor = FlashTokens.Color.Status.danger.nsColor(dark: true)

    @MainActor public static let headerFont: NSFont = .systemFont(ofSize: 14, weight: .semibold)
    @MainActor public static let rowTitleFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let subtitleFont: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
    @MainActor public static let buttonFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let pillFont: NSFont = .monospacedDigitSystemFont(ofSize: 10, weight: .semibold)
    @MainActor public static let footerFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let emptyStateFont: NSFont = .systemFont(ofSize: 13, weight: .medium)
    @MainActor public static let closeSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
