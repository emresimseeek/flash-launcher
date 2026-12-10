import AppKit
import Foundation

/// Design tokens, status item spacer lengths, Space Black Matte HUD geometry, and persistence
/// constants for the Menu Bar Organizer & Auto-Hide Spacer HUD. Kept inside `Design/` so
/// `ui-values` stays clean.
public enum MenuBarOrganizerMetrics {
    /// Public AppKit `NSStatusItem.length` values for collapsed vs expanded spacer states.
    public static let collapsedStandardLength: CGFloat = 10_000
    public static let collapsedNotchSafeLength: CGFloat = 3_200
    public static let expandedSpacerLength: CGFloat = 0
    public static let dividerButtonLength: CGFloat = 22

    /// Persistence and status-item autosave identifiers.
    public static let configFileName = "menubar-organizer.json"
    public static let corruptSuffix = ".corrupt"
    public static let dividerAutosaveName = "app.flashlauncher.flash.menubarorganizer.divider"
    public static let spacerAutosaveName = "app.flashlauncher.flash.menubarorganizer.spacer"

    /// HUD overlay geometry in points.
    public static let panelWidth: CGFloat = 528
    public static let panelHeight: CGFloat = 396
    public static let panelCornerRadius: CGFloat = 16
    public static let panelPadding: CGFloat = 16
    public static let sectionGap: CGFloat = 12
    public static let itemGap: CGFloat = 8
    public static let smallGap: CGFloat = 4
    public static let halfDivisor: CGFloat = 2
    public static let screenMargin: CGFloat = 24
    public static let borderWidth = PanelMetrics.dividerWidth

    /// Header, button, chip, tip card, and footer dimensions in points.
    public static let headerHeight: CGFloat = 26
    public static let closeButtonSize: CGFloat = 22
    public static let statusPillWidth: CGFloat = 78
    public static let pillHeight: CGFloat = 20
    public static let pillCornerRadius: CGFloat = 10
    public static let primaryRowHeight: CGFloat = 32
    public static let primaryButtonCornerRadius: CGFloat = 8
    public static let sectionLabelHeight: CGFloat = 16
    public static let optionRowHeight: CGFloat = 28
    public static let optionButtonCornerRadius: CGFloat = 7
    public static let tipCardHeight: CGFloat = 42
    public static let tipCardCornerRadius: CGFloat = 10
    public static let tipPadX: CGFloat = 12
    public static let footerHeight: CGFloat = 20

    /// Key codes for HUD shortcuts.
    public static let escapeKeyCode: UInt16 = 53
    public static let spaceKeyCode: UInt16 = 49

    /// Opacity tokens.
    public static let panelBackgroundAlpha: CGFloat = 0.96
    public static let surfaceAlpha: CGFloat = 0.06
    public static let buttonAlpha: CGFloat = 0.10
    public static let selectedFillAlpha: CGFloat = 0.24
    public static let expandedPillAlpha: CGFloat = 0.22
    public static let collapsedPillAlpha: CGFloat = 0.24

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

    /// Subtle card fill for the usage tip banner.
    @MainActor
    public static func tipBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: surfaceAlpha) ?? base
    }

    /// Neutral button fill.
    @MainActor
    public static func buttonBackground(for view: NSView) -> CGColor {
        let base = FlashTokens.Color.Text.primary.cgColor(dark: true)
        return base.copy(alpha: buttonAlpha) ?? base
    }

    /// Champagne accent fill for selected options and active primary buttons.
    public static var selectedBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: selectedFillAlpha) ?? base
    }

    /// Emerald status pill when organizer is enabled and expanded.
    public static var expandedPillBackground: CGColor {
        let base = FlashTokens.Color.Status.success.cgColor(dark: true)
        return base.copy(alpha: expandedPillAlpha) ?? base
    }

    /// Champagne status pill when organizer is collapsed (hiding clutter).
    public static var collapsedPillBackground: CGColor {
        let base = FlashTokens.Color.Accent.fill.cgColor(dark: true)
        return base.copy(alpha: collapsedPillAlpha) ?? base
    }

    public static let primaryTextColor: NSColor = FlashTokens.Color.Text.primary.nsColor(dark: true)
    public static let secondaryTextColor: NSColor = FlashTokens.Color.Text.secondary.nsColor(dark: true)
    public static let tertiaryTextColor: NSColor = FlashTokens.Color.Text.tertiary.nsColor(dark: true)
    public static let accentTextColor: NSColor = FlashTokens.Color.Accent.fill.nsColor(dark: true)
    public static let expandedTextColor: NSColor = FlashTokens.Color.Status.success.nsColor(dark: true)

    @MainActor public static let headerFont: NSFont = .systemFont(ofSize: 14, weight: .semibold)
    @MainActor public static let sectionFont: NSFont = .systemFont(ofSize: 11, weight: .semibold)
    @MainActor public static let primaryButtonFont: NSFont = .systemFont(ofSize: 12, weight: .semibold)
    @MainActor public static let optionFont: NSFont = .systemFont(ofSize: 11, weight: .medium)
    @MainActor public static let pillFont: NSFont = .systemFont(ofSize: 10, weight: .semibold)
    @MainActor public static let tipFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let footerFont: NSFont = .systemFont(ofSize: 11, weight: .regular)
    @MainActor public static let closeSymbolConfig = NSImage.SymbolConfiguration(pointSize: 11, weight: .semibold)
}
