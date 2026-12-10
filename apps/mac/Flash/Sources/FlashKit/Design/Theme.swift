import AppKit
import SwiftUI

// The one place the app turns design tokens into AppKit and SwiftUI values. Everything else reads
// these names, so `cargo xtask ui-values` can refuse a literal anywhere outside this folder.

extension NSAppearance {
    /// Resolves this appearance to `.aqua` or `.darkAqua` without requiring `@MainActor`.
    public var matchedAquaName: NSAppearance.Name? {
        bestMatch(from: [.aqua, .darkAqua])
    }

    /// True when this appearance resolves to `.darkAqua`.
    public var isDark: Bool {
        matchedAquaName == .darkAqua
    }
}

extension FlashThemedColor {
    /// Resolves the Space Black sRGB colour for this token.
    var nsColor: NSColor {
        Self.srgb(dark)
    }

    static func srgb(_ rgb: UInt32) -> NSColor {
        let channel = { (shift: UInt32) in CGFloat((rgb >> shift) & 0xFF) / 255 }
        return NSColor(srgbRed: channel(16), green: channel(8), blue: channel(0), alpha: 1)
    }

    static func swiftUIColor(_ rgb: UInt32) -> Color {
        let channel = { (shift: UInt32) in Double((rgb >> shift) & 0xFF) / 255.0 }
        return Color(.sRGB, red: channel(16), green: channel(8), blue: channel(0), opacity: 1.0)
    }

    func nsColor(dark isDark: Bool, alpha: CGFloat = 1) -> NSColor {
        let base = Self.srgb(isDark ? dark : light)
        return alpha < 1 ? base.withAlphaComponent(alpha) : base
    }

    func cgColor(dark isDark: Bool, alpha: CGFloat = 1) -> CGColor {
        let base = Self.srgb(isDark ? dark : light).cgColor
        return alpha < 1 ? (base.copy(alpha: alpha) ?? base) : base
    }

    func swiftUIColor(dark isDark: Bool, opacity: Double = 1.0) -> Color {
        let base = Self.swiftUIColor(isDark ? dark : light)
        return opacity < 1.0 ? base.opacity(opacity) : base
    }
}

/// Every colour role the app draws, made once: a dynamic colour is cheap to resolve but not to
/// build, and rows ask for these on every show.
public enum FlashColor {
    public static let accentFill = FlashThemeStore.dynamicNSColor(for: .accentFill)
    public static let accentFillPressed = FlashThemeStore.dynamicNSColor(for: .accentFillPressed)
    public static let accentOnFill = FlashThemeStore.dynamicNSColor(for: .accentOnFill)
    public static let accentText = FlashThemeStore.dynamicNSColor(for: .accentText)
    public static let bgCard = FlashThemeStore.dynamicNSColor(for: .bgCard)
    public static let bgElevated = FlashThemeStore.dynamicNSColor(for: .bgElevated)
    public static let bgSidebar = FlashThemeStore.dynamicNSColor(for: .bgSidebar)
    public static let bgWindow = FlashThemeStore.dynamicNSColor(for: .bgWindow)
    public static let fillCode = FlashThemeStore.dynamicNSColor(for: .fillCode)
    public static let fillControl = FlashThemeStore.dynamicNSColor(for: .fillControl)
    public static let fillControlPressed = FlashThemeStore.dynamicNSColor(for: .fillControlPressed)
    public static let fillField = FlashThemeStore.dynamicNSColor(for: .fillField)
    public static let fillHover = FlashThemeStore.dynamicNSColor(for: .fillHover)
    public static let fillKeycap = FlashThemeStore.dynamicNSColor(for: .fillKeycap)
    public static let fillSelected = FlashThemeStore.dynamicNSColor(for: .fillSelected)
    public static let fillSelectedElevated = FlashThemeStore.dynamicNSColor(for: .fillSelectedElevated)
    public static let qrBackground = FlashTokens.Color.Qr.background.nsColor
    public static let qrModule = FlashTokens.Color.Qr.module.nsColor
    public static let statusDanger = FlashThemeStore.dynamicNSColor(for: .statusDanger)
    public static let statusSuccess = FlashThemeStore.dynamicNSColor(for: .statusSuccess)
    public static let statusWarning = FlashThemeStore.dynamicNSColor(for: .statusWarning)
    public static let strokeControl = FlashThemeStore.dynamicNSColor(for: .strokeControl)
    public static let strokeDivider = FlashThemeStore.dynamicNSColor(for: .strokeDivider)
    public static let strokeFocus = FlashThemeStore.dynamicNSColor(for: .strokeFocus)
    public static let strokeOverlay = FlashThemeStore.dynamicNSColor(for: .strokeOverlay)
    public static let textOnControl = FlashThemeStore.dynamicNSColor(for: .textOnControl)
    public static let textOnControlSecondary = FlashThemeStore.dynamicNSColor(for: .textOnControlSecondary)
    public static let textOnSelection = FlashThemeStore.dynamicNSColor(for: .textOnSelection)
    public static let textOnSelectionSecondary = FlashThemeStore.dynamicNSColor(for: .textOnSelectionSecondary)
    public static let textPrimary = FlashThemeStore.dynamicNSColor(for: .textPrimary)
    public static let textSecondary = FlashThemeStore.dynamicNSColor(for: .textSecondary)
    public static let textTertiary = FlashThemeStore.dynamicNSColor(for: .textTertiary)

    /// `color` as a layer colour for `view`'s appearance: a `CGColor` is fixed, so a layer is given
    /// a new one whenever the view's appearance changes.
    @MainActor
    public static func cgColor(_ color: NSColor, for view: NSView) -> CGColor {
        var out = color.cgColor
        view.effectiveAppearance.performAsCurrentDrawingAppearance { out = color.cgColor }
        return out
    }

    /// The launcher's material tint: the window colour at the platform's tint opacity, laid over the
    /// material so the selected fill keeps its contrast whatever lies behind the panel.
    @MainActor
    public static func materialTint(for view: NSView) -> CGColor {
        let base = cgColor(bgWindow, for: view)
        return base.copy(alpha: CGFloat(FlashTokens.Launcher.tintOpacity)) ?? base
    }

    private static let darkSheenAlpha: CGFloat = 0.10

    /// Top warm champagne studio sheen gradient colours for the panel's search-row zone.
    @MainActor
    public static func panelSheenColors(for view: NSView) -> [CGColor] {
        let peak = FlashTokens.Color.Chrome.sheen.cgColor(dark: true, alpha: darkSheenAlpha)
        let fade = FlashTokens.Color.Chrome.sheen.cgColor(dark: true, alpha: 0)
        return [peak, fade]
    }

    /// Nightly channel amber top-edge reflection (Option A): clear -> amber -> bright amber -> amber -> clear.
    @MainActor
    public static func nightlyEdgeColors(for view: NSView) -> [CGColor] {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        let clear = NSColor.clear.cgColor
        let edge = FlashTokens.Color.Status.warning.cgColor(dark: isDark, alpha: isDark ? 0.35 : 0.45)
        let peak = FlashTokens.Color.Status.warning.cgColor(dark: isDark, alpha: isDark ? 0.90 : 0.85)
        return [clear, edge, peak, edge, clear]
    }

    /// Nightly channel subtle warm amber panel border colour.
    @MainActor
    public static func nightlyBorder(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Status.warning.cgColor(dark: isDark, alpha: isDark ? 0.34 : 0.42)
    }

    /// Nightly channel subtle warm amber search-row sheen.
    @MainActor
    public static func nightlySheenColors(for view: NSView) -> [CGColor] {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        let peak = FlashTokens.Color.Status.warning.cgColor(dark: isDark, alpha: isDark ? 0.12 : 0.10)
        let fade = FlashTokens.Color.Status.warning.cgColor(dark: isDark, alpha: 0)
        return [peak, fade]
    }

    /// Nightly footer pill fill, border and ink colours.
    @MainActor
    public static func nightlyPillBackground(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Status.warning.cgColor(dark: isDark, alpha: isDark ? 0.14 : 0.12)
    }

    @MainActor
    public static func nightlyPillBorder(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Status.warning.cgColor(dark: isDark, alpha: isDark ? 0.32 : 0.34)
    }

    @MainActor
    public static func nightlyAccent(for view: NSView) -> NSColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Status.warning.nsColor(dark: isDark)
    }

    /// Fixed warm amber badge dot for the Nightly menu bar icon.
    public static let nightlyMenuBarDot: NSColor = FlashTokens.Color.Status.warning.nsColor(dark: true)

    /// Update-ready footer pill fill, border and ink colours (calm emerald status success).
    @MainActor
    public static func updatePillBackground(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Status.success.cgColor(dark: isDark, alpha: isDark ? 0.16 : 0.12)
    }

    @MainActor
    public static func updatePillBorder(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Status.success.cgColor(dark: isDark, alpha: isDark ? 0.36 : 0.34)
    }

    @MainActor
    public static func updateAccent(for view: NSView) -> NSColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Status.success.nsColor(dark: isDark)
    }

    /// Opaque stroke colour used strictly for CoreAnimation shape masks.
    public static let beamMaskStroke: CGColor = FlashTokens.Color.Chrome.highlight.cgColor(dark: true)
    /// Opaque white fill for tintable CoreAnimation emitter particles.
    public static let confettiParticleBase: NSColor = FlashTokens.Color.Chrome.highlight.nsColor(dark: true)
    /// Transparent CGColor for borderless hosted windows.
    public static let clearCGColor: CGColor = NSColor.clear.cgColor

    /// Celebration confetti palette for Onboarding completion (Champagne, Warm Pearl, White, Emerald, Violet, Gold, Coral).
    public static let confettiColors: [CGColor] = [
        FlashTokens.Color.Confetti.sapphireLight.cgColor(dark: true),
        FlashTokens.Color.Confetti.sapphire.cgColor(dark: true),
        FlashTokens.Color.Confetti.white.cgColor(dark: true),
        FlashTokens.Color.Confetti.emerald.cgColor(dark: true),
        FlashTokens.Color.Confetti.violet.cgColor(dark: true),
        FlashTokens.Color.Confetti.gold.cgColor(dark: true),
        FlashTokens.Color.Confetti.coral.cgColor(dark: true),
    ]

    /// Conic border-beam gradient stops framing the floating Space Black panel.
    @MainActor
    public static func panelBeamColors(for view: NSView) -> [CGColor] {
        let clear = NSColor.clear.cgColor
        let accent = FlashTokens.Color.Chrome.beamAccent.cgColor(dark: true, alpha: 0.50)
        let glint = FlashTokens.Color.Chrome.beamGlint.cgColor(dark: true, alpha: 0.92)
        return [clear, clear, accent, glint, clear]
    }

    /// Bottom vertical fade-scrim stops dissolving scrolling rows smoothly beneath the floating capsule.
    @MainActor
    public static func bottomScrimColors(for view: NSView) -> [CGColor] {
        let base = cgColor(bgWindow, for: view)
        let top = base.copy(alpha: 0.0) ?? base
        let mid = base.copy(alpha: 0.68) ?? base
        let bottom = base.copy(alpha: 1.0) ?? base
        return [top, mid, bottom]
    }

    /// Floating frosted-glass backdrop colour for the bottom-right Action Capsule.
    @MainActor
    public static func capsuleBackground(for view: NSView) -> CGColor {
        let store = FlashThemeStore.shared
        let isDark = store.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        if store.theme == .default {
            let base = isDark ? FlashTokens.Color.Fill.control.cgColor(dark: true) : cgColor(bgWindow, for: view)
            return base.copy(alpha: isDark ? 0.92 : 0.96) ?? base
        }
        let base = cgColor(bgCard, for: view)
        return base.copy(alpha: 0.94) ?? base
    }

    /// Hairline border around the floating Action Capsule.
    @MainActor
    public static func capsuleBorder(for view: NSView) -> CGColor {
        let store = FlashThemeStore.shared
        if store.theme == .default, store.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark) {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: 0.13)
        }
        return cgColor(strokeControl, for: view)
    }

    /// Ambient drop-shadow colour beneath the floating Action Capsule and Actions Popover.
    @MainActor
    public static func floatingShadowColor(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Chrome.shadow.cgColor(dark: isDark, alpha: isDark ? 0.60 : 0.14)
    }

    /// Crisp 1 px hairline border drawn around a selected launcher or action row pill.
    @MainActor
    public static func rowSelectionBorder(for view: NSView) -> NSColor {
        let store = FlashThemeStore.shared
        if store.theme == .default, store.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark) {
            return FlashTokens.Color.Chrome.highlight.nsColor(dark: true, alpha: 0.07)
        }
        return strokeDivider
    }

    /// Rounded-lg (28x28) row icon container tile fill.
    @MainActor
    public static func iconTileBackground(selected: Bool, for view: NSView) -> CGColor {
        let store = FlashThemeStore.shared
        let isDark = store.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        if store.theme == .default {
            if isDark {
                return selected ? FlashTokens.Color.Fill.controlPressed.cgColor(dark: true) : cgColor(bgCard, for: view)
            }
            return selected ? cgColor(bgWindow, for: view) : cgColor(bgCard, for: view)
        }
        return cgColor(selected ? fillControl : bgCard, for: view)
    }

    /// Rounded-lg (28x28) row icon container tile hairline border.
    @MainActor
    public static func iconTileBorder(selected: Bool, for view: NSView) -> CGColor {
        let store = FlashThemeStore.shared
        if store.theme == .default, store.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark) {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: selected ? 0.10 : 0.06)
        }
        return cgColor(strokeDivider, for: view)
    }

    /// Keycap fill: elevated (`fillControlPressed` / `bgWindow`) for active rows, footer & popover; subtle (`bgCard`) for resting rows.
    @MainActor
    public static func keycapBackground(elevated: Bool, for view: NSView) -> CGColor {
        let store = FlashThemeStore.shared
        let isDark = store.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        if store.theme == .default {
            if isDark {
                return elevated ? FlashTokens.Color.Fill.controlPressed.cgColor(dark: true) : cgColor(bgCard, for: view)
            }
            return elevated ? cgColor(bgWindow, for: view) : cgColor(bgCard, for: view)
        }
        return cgColor(elevated ? fillKeycap : bgCard, for: view)
    }

    /// Whisper-thin hairline border on keycaps (subtle in dark mode, cream-border in light mode).
    @MainActor
    public static func keycapBorder(elevated: Bool, for view: NSView) -> CGColor {
        let store = FlashThemeStore.shared
        if store.theme == .default, store.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark) {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: elevated ? 0.09 : 0.05)
        }
        return cgColor(strokeDivider, for: view)
    }

    /// Subtle darker strip behind the Actions popover's bottom filter field.
    @MainActor
    public static func actionsFilterBackground(for view: NSView) -> CGColor {
        let base = cgColor(bgWindow, for: view)
        return base.copy(alpha: 0.84) ?? base
    }

    /// Active pill fill on the floating Actions button while the Actions popover is open.
    @MainActor
    public static func actionsActivePillBackground(for view: NSView) -> CGColor {
        let store = FlashThemeStore.shared
        if store.theme == .default, store.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark) {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: 0.11)
        }
        return cgColor(fillSelected, for: view)
    }

    /// Preview card surface inside the Clipboard History split-pane right column.
    @MainActor
    public static func clipboardCardBackground(for view: NSView) -> CGColor {
        let store = FlashThemeStore.shared
        let isDark = store.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        let base = cgColor(bgCard, for: view)
        if store.theme == .default {
            return base.copy(alpha: isDark ? 0.88 : 0.92) ?? base
        }
        return base
    }

    /// Subtle hairline border framing the Clipboard History preview card and colour swatch.
    @MainActor
    public static func clipboardCardBorder(for view: NSView) -> CGColor {
        let store = FlashThemeStore.shared
        if store.theme == .default, store.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark) {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: 0.08)
        }
        return cgColor(strokeDivider, for: view)
    }

    /// Parses `#RGB`, `#RRGGBB`, or `#RRGGBBAA` into packed `0xRRGGBBAA` for clipboard colour swatches.
    public static func parseHexColor(_ raw: String) -> UInt32? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.first == "#" else { return nil }
        let hex = String(trimmed.dropFirst())
        switch hex.count {
        case 3:
            guard let val = UInt32(hex, radix: 16) else { return nil }
            let r = ((val >> 8) & 0xF) * 17
            let g = ((val >> 4) & 0xF) * 17
            let b = (val & 0xF) * 17
            return (r << 24) | (g << 16) | (b << 8) | 0xFF
        case 6:
            guard let rgb = UInt32(hex, radix: 16) else { return nil }
            return (rgb << 8) | 0xFF
        case 8:
            return UInt32(hex, radix: 16)
        default:
            return nil
        }
    }

    /// Arc angles in degrees for circular gauges drawn with `NSBezierPath.appendArc`.
    public static let gaugeStartDegrees: CGFloat = 90
    public static let gaugeFullCircleDegrees: CGFloat = 360

    /// Builds an sRGB `NSColor` from a packed `0xRRGGBBAA` data value (used for typed `#hex` swatch rows).
    public static func swatch(rgba: UInt32) -> NSColor {
        let r = CGFloat((rgba >> 24) & 0xFF) / 255
        let g = CGFloat((rgba >> 16) & 0xFF) / 255
        let b = CGFloat((rgba >> 8) & 0xFF) / 255
        let a = CGFloat(rgba & 0xFF) / 255
        return NSColor(srgbRed: r, green: g, blue: b, alpha: a)
    }

    /// Converts `color` to `.sRGB`, clamps each component to `0...1`, rounds halves upward to
    /// `0...255`, and packs `0xRRGGBBAA`. Returns `nil` when sRGB conversion is not possible.
    public static func packSRGB(_ color: NSColor) -> UInt32? {
        guard let converted = color.usingColorSpace(.sRGB), converted.numberOfComponents == 4 else {
            return nil
        }
        var components = [CGFloat](repeating: 0, count: 4)
        converted.getComponents(&components)
        let bytes = components.map { value -> UInt32 in
            let clamped = min(max(value, 0), 1)
            let rounded = Int((clamped * 255.0 + 0.5).rounded(.down))
            return UInt32(min(max(rounded, 0), 255))
        }
        return (bytes[0] << 24) | (bytes[1] << 16) | (bytes[2] << 8) | bytes[3]
    }

    /// Draws the rounded swatch icon for a `COLOR` row (`launcher.rowIconSize`), with a hairline
    /// border and a checkerboard beneath translucent colours.
    @MainActor
    public static func swatchImage(rgba: UInt32, appearance: NSAppearance? = nil) -> NSImage {
        let side = CGFloat(FlashTokens.Launcher.rowIconSize)
        let radius = CGFloat(FlashTokens.Radius.keycap)
        let border = CGFloat(FlashTokens.Launcher.dividerWidth)
        let cell = CGFloat(FlashTokens.Space.xs)
        let image = NSImage(size: NSSize(width: side, height: side))
        image.lockFocus()
        let draw: () -> Void = {
            let rect = NSRect(x: border / 2, y: border / 2, width: side - border, height: side - border)
            let path = NSBezierPath(roundedRect: rect, xRadius: radius, yRadius: radius)
            NSGraphicsContext.saveGraphicsState()
            path.addClip()
            if (rgba & 0xFF) < 0xFF {
                bgWindow.setFill()
                rect.fill()
                fillControl.setFill()
                let cols = Int((side / cell).rounded(.up))
                for row in 0..<cols {
                    for col in 0..<cols where (row + col).isMultiple(of: 2) {
                        NSRect(x: CGFloat(col) * cell, y: CGFloat(row) * cell, width: cell, height: cell).fill()
                    }
                }
            }
            swatch(rgba: rgba).setFill()
            path.fill()
            NSGraphicsContext.restoreGraphicsState()
            strokeControl.setStroke()
            path.lineWidth = border
            path.stroke()
        }
        if let appearance {
            appearance.performAsCurrentDrawingAppearance(draw)
        } else {
            draw()
        }
        image.unlockFocus()
        return image
    }
}

/// The SwiftUI side of the same roles, backed by `FlashThemeStore.shared` so SwiftUI views
/// automatically observe theme and accent changes and see distinct `Color` values per revision.
@MainActor
public enum FlashStyle {
    public static var accentFill: Color { FlashThemeStore.shared.styleColor(for: .accentFill) }
    public static var accentFillPressed: Color { FlashThemeStore.shared.styleColor(for: .accentFillPressed) }
    public static var accentOnFill: Color { FlashThemeStore.shared.styleColor(for: .accentOnFill) }
    public static var accentText: Color { FlashThemeStore.shared.styleColor(for: .accentText) }
    public static var bgCard: Color { FlashThemeStore.shared.styleColor(for: .bgCard) }
    public static var bgElevated: Color { FlashThemeStore.shared.styleColor(for: .bgElevated) }
    public static var bgSidebar: Color { FlashThemeStore.shared.styleColor(for: .bgSidebar) }
    public static var bgWindow: Color { FlashThemeStore.shared.styleColor(for: .bgWindow) }
    public static var fillControl: Color { FlashThemeStore.shared.styleColor(for: .fillControl) }
    public static var fillField: Color { FlashThemeStore.shared.styleColor(for: .fillField) }
    public static var fillHover: Color { FlashThemeStore.shared.styleColor(for: .fillHover) }
    public static var fillSelected: Color { FlashThemeStore.shared.styleColor(for: .fillSelected) }
    public static var statusDanger: Color { FlashThemeStore.shared.styleColor(for: .statusDanger) }
    public static var statusSuccess: Color { FlashThemeStore.shared.styleColor(for: .statusSuccess) }
    public static var statusWarning: Color { FlashThemeStore.shared.styleColor(for: .statusWarning) }
    public static var strokeControl: Color { FlashThemeStore.shared.styleColor(for: .strokeControl) }
    public static var strokeDivider: Color { FlashThemeStore.shared.styleColor(for: .strokeDivider) }
    public static var textOnControl: Color { FlashThemeStore.shared.styleColor(for: .textOnControl) }
    public static var textOnControlSecondary: Color { FlashThemeStore.shared.styleColor(for: .textOnControlSecondary) }
    public static var textOnSelection: Color { FlashThemeStore.shared.styleColor(for: .textOnSelection) }
    public static var textPrimary: Color { FlashThemeStore.shared.styleColor(for: .textPrimary) }
    public static var textSecondary: Color { FlashThemeStore.shared.styleColor(for: .textSecondary) }
    public static var textTertiary: Color { FlashThemeStore.shared.styleColor(for: .textTertiary) }
    public static let clear = Color.clear
    /// Subtle warm champagne studio radial glow for Onboarding & Settings windows.
    public static var sapphireAura: Color {
        FlashTokens.Color.Chrome.sheen.swiftUIColor(dark: true, opacity: 0.09)
    }
    /// Subtle corner sheen inside Stitch glass permission cards.
    public static var cardCornerAura: Color {
        FlashTokens.Color.Chrome.cardGlow.swiftUIColor(dark: true, opacity: 0.08)
    }
    /// Ambient drop shadow under floating frosted-glass capsules.
    public static var capsuleShadow: Color {
        FlashTokens.Color.Chrome.shadow.swiftUIColor(dark: true, opacity: 0.28)
    }
    /// Subtle translucent pill surface on inverted primary CTA keycaps.
    public static var invertedKeycapFill: Color {
        FlashTokens.Color.Chrome.invertedKeycap.swiftUIColor(dark: true, opacity: 0.16)
    }

    // MARK: Stitch Onboarding Palette (Space Black & Warm Cream Light)

    public static func onboardingWindowFill(dark: Bool) -> Color {
        FlashTokens.Color.Bg.window.swiftUIColor(dark: dark, opacity: dark ? 0.96 : 0.98)
    }

    public static func onboardingWindowBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.09)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false)
    }

    public static func onboardingWindowInnerHighlight(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: dark, opacity: dark ? 0.06 : 0.65)
    }

    public static func onboardingBeamStops(dark: Bool, intense: Bool = false) -> [Gradient.Stop] {
        let accentAlpha = intense ? 0.55 : 0.50
        let glintAlpha = intense ? 0.95 : 0.88
        return [
            .init(color: .clear, location: 0.0),
            .init(color: .clear, location: intense ? 0.63 : 0.667),
            .init(
                color: FlashTokens.Color.Chrome.beamAccent.swiftUIColor(dark: true, opacity: accentAlpha),
                location: 0.805),
            .init(
                color: FlashTokens.Color.Chrome.beamGlint.swiftUIColor(dark: true, opacity: glintAlpha),
                location: 0.916),
            .init(color: .clear, location: 1.0),
        ]
    }

    public static func onboardingStep1Aura(dark: Bool) -> [Gradient.Stop] {
        if dark {
            return [
                .init(
                    color: FlashTokens.Color.OnboardingAura.step1Primary.swiftUIColor(dark: true, opacity: 0.12),
                    location: 0.0),
                .init(
                    color: FlashTokens.Color.OnboardingAura.step1Mid.swiftUIColor(dark: true, opacity: 0.06),
                    location: 0.46),
                .init(color: .clear, location: 0.78),
            ]
        }
        return [
            .init(
                color: FlashTokens.Color.OnboardingAura.step1Primary.swiftUIColor(dark: false, opacity: 0.14),
                location: 0.0),
            .init(color: .clear, location: 0.76),
        ]
    }

    public static func onboardingStep2Aura(dark: Bool) -> [Gradient.Stop] {
        [
            .init(
                color: FlashTokens.Color.OnboardingAura.step2Primary.swiftUIColor(
                    dark: dark, opacity: dark ? 0.09 : 0.10),
                location: 0.0),
            .init(color: .clear, location: 0.72),
        ]
    }

    public static func onboardingStep3Aura(dark: Bool) -> [Gradient.Stop] {
        [
            .init(
                color: FlashTokens.Color.OnboardingAura.step3Primary.swiftUIColor(
                    dark: dark, opacity: dark ? 0.10 : 0.11),
                location: 0.0),
            .init(color: .clear, location: 0.75),
        ]
    }

    public static func onboardingStep4Aura(dark: Bool) -> [Gradient.Stop] {
        if dark {
            return [
                .init(
                    color: FlashTokens.Color.OnboardingAura.step4Primary.swiftUIColor(dark: true, opacity: 0.14),
                    location: 0.0),
                .init(
                    color: FlashTokens.Color.OnboardingAura.step4Mid.swiftUIColor(dark: true, opacity: 0.06),
                    location: 0.50),
                .init(color: .clear, location: 0.75),
            ]
        }
        return [
            .init(
                color: FlashTokens.Color.OnboardingAura.step4Primary.swiftUIColor(dark: false, opacity: 0.15),
                location: 0.0),
            .init(color: .clear, location: 0.75),
        ]
    }

    public static func onboardingPermCornerGlow(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.cardGlow.swiftUIColor(dark: dark, opacity: dark ? 0.08 : 0.09)
    }

    public static func onboardingCardFill(dark: Bool, selected: Bool) -> Color {
        if selected {
            return FlashTokens.Color.Fill.control.swiftUIColor(dark: dark)
        }
        return FlashTokens.Color.Bg.card.swiftUIColor(dark: dark, opacity: dark ? 0.90 : 0.94)
    }

    public static func onboardingCardBorder(dark: Bool, selected: Bool) -> Color {
        if dark {
            return FlashTokens.Color.Chrome.beamGlint.swiftUIColor(dark: true, opacity: selected ? 0.22 : 0.12)
        }
        return selected
            ? FlashTokens.Color.Chrome.beamGlint.swiftUIColor(dark: false, opacity: 0.22)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false)
    }

    public static func onboardingStageFill(dark: Bool, selected: Bool) -> Color {
        let opacity = dark ? (selected ? 0.65 : 0.50) : (selected ? 0.85 : 0.68)
        return FlashTokens.Color.Bg.window.swiftUIColor(dark: dark, opacity: opacity)
    }

    public static func onboardingStageBorder(dark: Bool, selected: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: selected ? 0.07 : 0.05)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false, opacity: 0.85)
    }

    public static func onboardingKeycapFill(dark: Bool, prominent: Bool) -> Color {
        let opacity = prominent ? 1.0 : (dark ? 0.85 : 0.86)
        return FlashTokens.Color.Fill.controlPressed.swiftUIColor(dark: dark, opacity: opacity)
    }

    public static func onboardingKeycapBorder(dark: Bool, prominent: Bool) -> Color {
        let opacity = dark ? (prominent ? 0.16 : 0.10) : (prominent ? 0.14 : 0.08)
        return FlashTokens.Color.Chrome.beamGlint.swiftUIColor(dark: dark, opacity: opacity)
    }

    public static func onboardingKeycapBevelShadow(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.shadow.swiftUIColor(dark: dark, opacity: dark ? 0.50 : 0.16)
    }

    public static func onboardingIconBoxFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Fill.controlPressed.swiftUIColor(dark: true)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false)
    }

    public static func onboardingIconBoxBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.15)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false)
    }

    public static func onboardingAllowPillFill(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.beamGlint.swiftUIColor(dark: dark, opacity: dark ? 0.12 : 0.08)
    }

    public static func onboardingAllowPillBorder(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.beamGlint.swiftUIColor(dark: dark, opacity: dark ? 0.16 : 0.14)
    }

    public static func onboardingCapsuleFill(dark: Bool) -> Color {
        FlashTokens.Color.Fill.control.swiftUIColor(dark: dark, opacity: dark ? 0.90 : 0.94)
    }

    public static func onboardingCapsuleBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.10)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false)
    }

    public static func onboardingInactiveDot(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.beamGlint.swiftUIColor(dark: dark, opacity: 0.20)
    }

    public static func onboardingGrantedColor(dark: Bool) -> Color {
        FlashTokens.Color.Status.success.swiftUIColor(dark: dark)
    }

    public static func onboardingGrantedBorder(dark: Bool) -> Color {
        FlashTokens.Color.Status.success.swiftUIColor(dark: dark, opacity: dark ? 0.34 : 0.30)
    }

    public static func onboardingGrantedIconFill(dark: Bool) -> Color {
        FlashTokens.Color.Status.success.swiftUIColor(dark: dark, opacity: dark ? 0.16 : 0.12)
    }

    public static func onboardingWaitingColor(dark: Bool) -> Color {
        FlashTokens.Color.Status.warning.swiftUIColor(dark: dark)
    }

    public static func onboardingWaitingFill(dark: Bool) -> Color {
        FlashTokens.Color.Status.warning.swiftUIColor(dark: dark, opacity: dark ? 0.14 : 0.12)
    }

    public static func onboardingWaitingBorder(dark: Bool) -> Color {
        FlashTokens.Color.Status.warning.swiftUIColor(dark: dark, opacity: dark ? 0.32 : 0.28)
    }

    public static func onboardingGuidanceFill(dark: Bool) -> Color {
        FlashTokens.Color.Bg.card.swiftUIColor(dark: dark, opacity: dark ? 0.88 : 0.92)
    }

    public static func onboardingCloseFill(dark: Bool, hovered: Bool) -> Color {
        FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: dark, opacity: hovered ? 0.12 : 0.05)
    }

    public static func onboardingDivider(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.08)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false)
    }

    public static func onboardingBadgeFill(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.beamGlint.swiftUIColor(dark: dark, opacity: 0.08)
    }

    public static func onboardingHeroDropShadow(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.shadow.swiftUIColor(dark: dark, opacity: dark ? 0.85 : 0.22)
    }

    public static func onboardingCardShadow(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.shadow.swiftUIColor(dark: dark, opacity: dark ? 0.42 : 0.08)
    }

    public static func onboardingSecondaryKeycapFill(dark: Bool) -> Color {
        FlashTokens.Color.Fill.controlPressed.swiftUIColor(dark: dark)
    }

    public static func settingsTopAura(dark: Bool) -> [Gradient.Stop] {
        [
            .init(
                color: FlashTokens.Color.Chrome.sheen.swiftUIColor(dark: dark, opacity: 0.10),
                location: 0.0),
            .init(color: .clear, location: 0.72),
        ]
    }

    public static func settingsToggleTrack(on: Bool, dark: Bool) -> Color {
        on
            ? FlashTokens.Color.Text.primary.swiftUIColor(dark: dark)
            : FlashTokens.Color.Fill.controlPressed.swiftUIColor(dark: dark)
    }

    public static func settingsToggleKnob(on: Bool, dark: Bool) -> Color {
        on
            ? FlashTokens.Color.Bg.window.swiftUIColor(dark: dark)
            : FlashTokens.Color.Text.secondary.swiftUIColor(dark: dark)
    }

    public static func settingsSubtleHeaderFill(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.beamGlint.swiftUIColor(dark: dark, opacity: dark ? 0.025 : 0.03)
    }

    public static func settingsGrantedPillFill(dark: Bool) -> Color {
        FlashTokens.Color.Status.success.swiftUIColor(dark: dark, opacity: dark ? 0.15 : 0.12)
    }

    public static func settingsFadeScrim(dark: Bool) -> [Color] {
        let base = onboardingWindowFill(dark: dark)
        return [base.opacity(0), base.opacity(0.62), base.opacity(0.98)]
    }

    /// Parses `#RRGGBB` into an sRGB SwiftUI `Color`, falling back to `accentFill` when empty or invalid.
    public static func swatch(hex: String) -> Color {
        guard hex.count == 7, hex.first == "#", let rgb = UInt32(hex.dropFirst(), radix: 16) else {
            return accentFill
        }
        return Color(nsColor: FlashColor.swatch(rgba: (rgb << 8) | 0xFF))
    }
}
