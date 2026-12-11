import AppKit

/// The launcher's smoked Liquid Glass and its launcher-only ink, kept apart from the window roles
/// (`bgWindow`, `textSecondary`, ...) that Settings also draws with.
///
/// Dark themes darken regular glass with a black fill, never with a tint: measured on screen,
/// regular glass tinted black gets lighter over a dark desktop (it keeps its own luminance), the
/// milky grey the reference never shows. Clear glass took a black tint cleanly but lensed sharp
/// wallpaper edges into a visible ring through the search row, where regular glass dissolves them
/// into a soft glow. The fill deepens toward the rows, and a faint white lift on top keeps the
/// glass from going ink-black over a black desktop. Flash Light keeps its window-colour glass.
@MainActor
public enum LauncherGlass {
    /// The black fill at the panel's top and bottom edges.
    static let darkFillTopAlpha: CGFloat = 0.72
    static let darkFillBottomAlpha: CGFloat = 0.88
    /// The white veil over everything, so a black desktop still reads as glass.
    static let darkLiftAlpha: CGFloat = 0.055
    /// The floating action capsule floats a shade lighter than the rows around it.
    static let capsuleFillAlpha: CGFloat = 0.72
    /// The `⌘K` list sits over rows and text, so it is the densest surface.
    static let actionsFillAlpha: CGFloat = 0.86
    /// The share of a dark theme's own window colour in its glass base: Flash Dark and Flash
    /// Classic stay pure black, Midnight keeps its blue and Sunset its warmth.
    static func themeShare(_ theme: FlashThemeMode) -> CGFloat {
        switch theme {
        case .midnight, .sunset: 0.6
        case .default, .flashClassic, .light: 0
        }
    }

    static var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    /// The dark glass's base: `#000000` (`Chrome.shadow`), with a share of the theme's window colour.
    public static func base(for view: NSView) -> NSColor {
        let black = FlashTokens.Color.Chrome.shadow.nsColor(dark: true)
        let share = themeShare(FlashThemeStore.shared.theme)
        guard share > 0, let window = NSColor(cgColor: FlashColor.cgColor(FlashColor.bgWindow, for: view)) else {
            return black
        }
        return black.blended(withFraction: share, of: window) ?? black
    }

    /// The panel glass's own tint: none on dark themes (see the type's note).
    public static func panelTint(for view: NSView) -> NSColor? {
        isDark ? nil : FlashColor.panelGlassTint(for: view)
    }

    public static func panelFillTop(for view: NSView) -> CGColor {
        isDark ? base(for: view).withAlphaComponent(darkFillTopAlpha).cgColor : FlashColor.panelGlassFill(for: view)
    }

    public static func panelFillBottom(for view: NSView) -> CGColor {
        isDark
            ? base(for: view).withAlphaComponent(darkFillBottomAlpha).cgColor
            : FlashColor.panelGlassFillBottom(for: view)
    }

    /// The white veil drawn over the dark glass; none on Flash Light.
    public static func lift(for view: NSView) -> CGColor? {
        isDark ? FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: darkLiftAlpha) : nil
    }

    public static func capsuleTint(for view: NSView) -> NSColor? {
        isDark ? nil : FlashColor.panelGlassTint(for: view)
    }

    public static func capsuleFill(for view: NSView) -> CGColor {
        isDark
            ? base(for: view).withAlphaComponent(capsuleFillAlpha).cgColor : FlashColor.capsuleGlassFill(for: view)
    }

    public static func actionsTint(for view: NSView) -> NSColor? {
        isDark ? nil : FlashColor.panelGlassTint(for: view)
    }

    public static func actionsFill(for view: NSView) -> CGColor {
        isDark
            ? base(for: view).withAlphaComponent(actionsFillAlpha).cgColor : FlashColor.actionsGlassFill(for: view)
    }

    // MARK: Launcher ink

    /// The outer specular rim: a crisp 1 px hairline.
    static let rimAlpha: CGFloat = 0.12
    /// The floating capsule's rim.
    static let capsuleRimAlpha: CGFloat = 0.12
    /// Kind labels (`Command`), section headers and the search row's trailing hint.
    static let mutedAlpha: CGFloat = 0.45
    /// The inline subtitle after a row title, and the search placeholder.
    static let subtitleAlpha: CGFloat = 0.40
    /// The same two on a selected or hovered row, one step brighter.
    static let mutedSelectedAlpha: CGFloat = 0.60
    /// The search row's Flash mark: a translucent monochrome glyph.
    static let markAlpha: CGFloat = 0.48
    static let lightMarkAlpha: CGFloat = 0.45
    /// Framed keycaps: hairline border.
    static let keycapBorderAlpha: CGFloat = 0.20

    /// White on dark themes; the theme's own role on Flash Light.
    private static func ink(_ alpha: CGFloat, light: NSColor) -> NSColor {
        NSColor(name: nil) { _ in
            FlashThemeStore.activeIsDark
                ? FlashTokens.Color.Chrome.highlight.nsColor(dark: true, alpha: alpha)
                : light.usingColorSpace(.sRGB) ?? light
        }
    }

    public static let muted = ink(mutedAlpha, light: FlashColor.textSecondary)
    public static let subtitle = ink(subtitleAlpha, light: FlashColor.textSecondary)
    public static let mutedSelected = ink(mutedSelectedAlpha, light: FlashColor.textOnSelectionSecondary)
    public static let placeholder = ink(subtitleAlpha, light: FlashColor.textTertiary)
    public static let hint = ink(mutedAlpha, light: FlashColor.textTertiary)
    public static let mark = NSColor(name: nil) { _ in
        FlashThemeStore.activeIsDark
            ? FlashTokens.Color.Chrome.highlight.nsColor(dark: true, alpha: markAlpha)
            : FlashTokens.Color.Chrome.shadow.nsColor(dark: true, alpha: lightMarkAlpha)
    }
}
