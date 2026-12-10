import AppKit
import Foundation

/// Design tokens, Space Black Matte layout metrics, pill colors, and keyboard constants for the
/// File Locksmith HUD. Kept inside `Design/` so `ui-values` stays clean.
public enum FileLocksmithMetrics {
    /// Overlay panel dimensions in points.
    public static let panelWidth: CGFloat = 568
    public static let panelHeight: CGFloat = 468
    public static let panelCornerRadius: CGFloat = 16
    public static let panelPadding: CGFloat = 16
    public static let sectionGap: CGFloat = 12
    public static let itemGap: CGFloat = 8
    public static let smallGap: CGFloat = 4
    public static let halfDivisor: CGFloat = 2
    public static let screenMargin: CGFloat = 24
    public static let borderWidth = PanelMetrics.dividerWidth
    public static let dropBorderWidth: CGFloat = 1.5

    /// Header, drop zone, toolbar, row, and footer metrics in points.
    public static let headerHeight: CGFloat = 26
    public static let closeButtonSize: CGFloat = 22
    public static let dropZoneHeight: CGFloat = 68
    public static let dropZoneCornerRadius: CGFloat = 12
    public static let dropZonePadX: CGFloat = 12
    public static let dropZoneIconSize: CGFloat = 30
    public static let toolbarHeight: CGFloat = 28
    public static let toolbarButtonHeight: CGFloat = 26
    public static let toolbarButtonCornerRadius: CGFloat = 7
    public static let chooseButtonWidth: CGFloat = 156
    public static let pasteButtonWidth: CGFloat = 88
    public static let refreshButtonWidth: CGFloat = 84
    public static let revealButtonWidth: CGFloat = 98
    public static let footerHeight: CGFloat = 20

    /// Process row metrics in points.
    public static let rowHeight: CGFloat = 56
    public static let rowGap: CGFloat = 8
    public static let rowCornerRadius: CGFloat = 10
    public static let rowPadX: CGFloat = 12
    public static let rowPadY: CGFloat = 8
    public static let iconSize: CGFloat = 28
    public static let iconCornerRadius: CGFloat = 6
    public static let titleHeight: CGFloat = 18
    public static let subtitleHeight: CGFloat = 15
    public static let pillHeight: CGFloat = 18
    public static let pillCornerRadius: CGFloat = 9
    public static let kindPillWidth: CGFloat = 78
    public static let protectedPillWidth: CGFloat = 70
    public static let quitButtonWidth: CGFloat = 56
    public static let forceButtonWidth: CGFloat = 88
    public static let actionButtonHeight: CGFloat = 24
    public static let actionButtonCornerRadius: CGFloat = 6

    /// Minimum dwell between arming Force Quit and confirming `SIGKILL` to block double-click kills.
    public static let forceConfirmCooldownSeconds: TimeInterval = 0.5

    /// Key codes for HUD shortcuts.
    public static let escapeKeyCode: UInt16 = 53
    public static let refreshKeyCode: UInt16 = 15
    public static let pasteKeyCode: UInt16 = 9

    /// Opacity tokens.
    public static let panelBackgroundAlpha: CGFloat = 0.96
    public static let dropSurfaceAlpha: CGFloat = 0.06
    public static let dropHighlightAlpha: CGFloat = 0.16
    public static let rowSurfaceAlpha: CGFloat = 0.06
    public static let buttonSurfaceAlpha: CGFloat = 0.10
    public static let openFilePillAlpha: CGFloat = 0.22
    public static let workingDirPillAlpha: CGFloat = 0.22
    public static let protectedPillAlpha: CGFloat = 0.22
    public static let dangerFillAlpha: CGFloat = 0.24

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

    /// Drop zone fill (champagne glow when a file drag hovers).
    @MainActor
    public static func dropZoneBackground(highlighted: Bool, for view: NSView) -> CGColor {
        if highlighted {
            let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
            return base.copy(alpha: dropHighlightAlpha) ?? base
        }
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: dropSurfaceAlpha) ?? base
    }

    /// Drop zone border color.
    @MainActor
    public static func dropZoneBorder(highlighted: Bool, for view: NSView) -> CGColor {
        if highlighted {
            return FlashTokens.Color.Accent.fill.cgColor(dark: true)
        }
        return FlashColor.cgColor(FlashColor.strokeOverlay, for: view)
    }

    /// Process row card background.
    @MainActor
    public static func rowBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: rowSurfaceAlpha) ?? base
    }

    /// Subtle dark button background fill.
    @MainActor
    public static func buttonBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: buttonSurfaceAlpha) ?? base
    }

    /// Danger confirmation fill for armed Force Quit buttons.
    public static var dangerBackground: CGColor {
        let base = FlashTokens.Color.Status.danger.cgColor(dark: true)
        return base.copy(alpha: dangerFillAlpha) ?? base
    }

    /// Open-file lock pill background (warm champagne).
    public static var openFilePillBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: openFilePillAlpha) ?? base
    }

    /// Working-directory lock pill background (cool blue accent).
    public static var workingDirPillBackground: CGColor {
        let base = FlashTokens.Color.AccentPalette.Blue.fill.cgColor(dark: true)
        return base.copy(alpha: workingDirPillAlpha) ?? base
    }

    /// Protected system-process pill background (amber warning).
    public static var protectedPillBackground: CGColor {
        let base = FlashTokens.Color.Status.warning.cgColor(dark: true)
        return base.copy(alpha: protectedPillAlpha) ?? base
    }

    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)
    public static let workingDirTextColor: NSColor = FlashTokens.Color.AccentPalette.Blue.text.nsColor(dark: true)
    public static let warningTextColor: NSColor = FlashTokens.Color.Status.warning.nsColor(dark: true)
    public static let dangerTextColor: NSColor = FlashTokens.Color.Status.danger.nsColor(dark: true)

    @MainActor public static let headerFont: NSFont = .systemFont(ofSize: 14, weight: .semibold)
    @MainActor public static let targetTitleFont: NSFont = .systemFont(ofSize: 13, weight: .semibold)
    @MainActor public static let rowTitleFont: NSFont = .systemFont(ofSize: 13, weight: .medium)
    @MainActor public static let subtitleFont: NSFont = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
    @MainActor public static let buttonFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let pillFont: NSFont = .systemFont(ofSize: 10, weight: .semibold)
    @MainActor public static let footerFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let emptyStateFont: NSFont = .systemFont(ofSize: 13, weight: .medium)
    @MainActor public static let iconSymbolConfig = NSImage.SymbolConfiguration(pointSize: 16, weight: .regular)
    @MainActor public static let closeSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
