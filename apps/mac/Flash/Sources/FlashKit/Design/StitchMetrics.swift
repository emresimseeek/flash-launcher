import AppKit
import SwiftUI

/// Layout metrics for the Stitch Menu Bar Extra popover (320 pt smoked-glass card).
public enum MenuBarPopoverMetrics {
    public static let width: CGFloat = 320
    public static let cornerRadius: CGFloat = 16
    public static let outerPadding: CGFloat = 10
    public static let sectionSpacing: CGFloat = 8
    public static let rowSpacing: CGFloat = 2
    public static let cardRadius: CGFloat = 12
    public static let rowRadius: CGFloat = 8
    public static let cardPadX: CGFloat = 12
    public static let cardPadY: CGFloat = 10
    public static let clipPadY: CGFloat = 8
    public static let rowPadX: CGFloat = 10
    public static let rowPadY: CGFloat = 8
    public static let dotSize: CGFloat = 8
    public static let dotGap: CGFloat = 10
    public static let pillPadX: CGFloat = 10
    public static let pillPadY: CGFloat = 4
    public static let footerPadTop: CGFloat = 6
    public static let footerPadX: CGFloat = 4
    public static let shortcutGap: CGFloat = 4
    public static let textStackGap: CGFloat = 2
    public static let copiedResetMs: Int = 1_400
    public static let previewMaxChars: Int = 160
}

extension FlashStyle {
    /// Menu bar popover card fill (slightly translucent in dark, warm cream card in light).
    public static func menuBarCardFill(dark: Bool) -> Color {
        FlashTokens.Color.Bg.card.swiftUIColor(dark: dark, opacity: dark ? 0.90 : 1.0)
    }

    /// Menu bar latest-clipboard preview card fill.
    public static func menuBarClipFill(dark: Bool) -> Color {
        FlashTokens.Color.Bg.card.swiftUIColor(dark: dark, opacity: dark ? 0.72 : 1.0)
    }

    /// Menu bar primary active row fill (`bg-obsidian-pill` / `bg-cream-pill`).
    public static func menuBarPrimaryRowFill(dark: Bool) -> Color {
        FlashTokens.Color.Fill.control.swiftUIColor(dark: dark)
    }

    /// Menu bar hover row fill (`bg-obsidian-card` / `bg-cream-card`).
    public static func menuBarHoverFill(dark: Bool) -> Color {
        FlashTokens.Color.Bg.card.swiftUIColor(dark: dark)
    }

    /// Menu bar small pill button fill (`Pause` / `Resume`).
    public static func menuBarActionPillFill(dark: Bool, hovered: Bool) -> Color {
        if dark {
            return hovered
                ? FlashTokens.Color.Fill.controlPressed.swiftUIColor(dark: true)
                : FlashTokens.Color.Fill.control.swiftUIColor(dark: true)
        }
        return hovered
            ? FlashTokens.Color.Fill.control.swiftUIColor(dark: false)
            : FlashTokens.Color.Bg.window.swiftUIColor(dark: false)
    }

    /// Semantic granted/success green (`status.success`).
    public static func stitchGrantedInk(dark: Bool) -> Color {
        FlashTokens.Color.Status.success.swiftUIColor(dark: dark)
    }

    /// Semantic red hover colour for destructive footer actions (`Quit`).
    public static func stitchDangerHover(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Status.danger.swiftUIColor(dark: true)
            : FlashTokens.Color.AccentPalette.Red.fill.swiftUIColor(dark: false)
    }
}

extension FlashTextStyle {
    public static let onboardingBadgeMono = Font.system(size: 11, weight: .medium, design: .monospaced)
    public static let onboardingCaptionMono = Font.system(size: 12, weight: .regular, design: .monospaced)
}

/// Layout metrics for the Stitch Plugin Store Marketplace & 38/62 Split Detail Drawer.
public enum StitchStoreMetrics {
    public static let gridColumnCount: Int = 2
    public static let gridGap: CGFloat = 10
    public static let contentPad: CGFloat = 14
    public static let bottomClearance: CGFloat = 56
    public static let categoryPadH: CGFloat = 14
    public static let categoryPadV: CGFloat = 8
    public static let categoryPillGap: CGFloat = 6
    public static let categoryPillPadH: CGFloat = 11
    public static let categoryPillPadV: CGFloat = 4
    public static let cardRadius: CGFloat = 12
    public static let cardPad: CGFloat = 12
    public static let cardGap: CGFloat = 8
    public static let cardIconSize: CGFloat = 32
    public static let cardIconRadius: CGFloat = 8
    public static let spotlightIconSize: CGFloat = 44
    public static let spotlightIconRadius: CGFloat = 12
    public static let spotlightAuraSize: CGFloat = 192
    public static let spotlightAuraRadius: CGFloat = 96
    public static let spotlightAuraBlur: CGFloat = 32
    public static let spotlightAuraOffset: CGFloat = 48
    public static let badgePadH: CGFloat = 8
    public static let badgePadV: CGFloat = 3
    public static let ctaPadH: CGFloat = 14
    public static let ctaPadV: CGFloat = 7
    public static let ctaRadius: CGFloat = 8
    public static let eyebrowTracking: CGFloat = 0.8
    public static let drawerLeftFraction: CGFloat = 0.38
    public static let drawerListPad: CGFloat = 14
    public static let drawerDetailPad: CGFloat = 20
    public static let drawerCodePad: CGFloat = 12
    public static let drawerCodeRadius: CGFloat = 8
    public static let chipPadH: CGFloat = 10
    public static let chipPadV: CGFloat = 4
    public static let chipRadius: CGFloat = 6
    public static let footerTopPad: CGFloat = 8
}

extension FlashStyle {
    /// Stitch inverted primary CTA background (`text.primary`).
    public static func stitchPrimaryFill(dark: Bool) -> Color {
        FlashTokens.Color.Text.primary.swiftUIColor(dark: dark)
    }

    /// Stitch inverted primary CTA foreground (`bg.window`).
    public static func stitchPrimaryInk(dark: Bool) -> Color {
        FlashTokens.Color.Bg.window.swiftUIColor(dark: dark)
    }

    /// Semantic green badge tint background (`15%` alpha).
    public static func stitchGrantedTint(dark: Bool) -> Color {
        stitchGrantedInk(dark: dark).opacity(0.15)
    }

    /// Stitch surface card fill (`bg.card`).
    public static func stitchCardFill(dark: Bool) -> Color {
        FlashTokens.Color.Bg.card.swiftUIColor(dark: dark)
    }

    /// Stitch elevated pill fill (`fill.control`).
    public static func stitchPillFill(dark: Bool) -> Color {
        FlashTokens.Color.Fill.control.swiftUIColor(dark: dark)
    }

    /// Stitch keycap / secondary tile fill (`fill.controlPressed`).
    public static func stitchKeycapFill(dark: Bool) -> Color {
        FlashTokens.Color.Fill.controlPressed.swiftUIColor(dark: dark)
    }

    /// Stitch subtle hairline border for cards (`highlight` 5.5% dark / `stroke.divider` light).
    public static func stitchHairline(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.055)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false)
    }

    /// Stitch standard border for pills/cards (`highlight` 8.5% dark / `stroke.divider` light).
    public static func stitchBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.085)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false)
    }

    /// Stitch selected monochrome rim (`beamGlint` 14% dark / 24% light).
    public static func stitchSelectedBorder(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.beamGlint.swiftUIColor(dark: dark, opacity: dark ? 0.14 : 0.24)
    }

    /// Stitch Spotlight / Target card warm champagne radial glow gradient stops.
    public static func stitchSapphireGlowStops(dark: Bool) -> [Gradient.Stop] {
        let color = FlashTokens.Color.Chrome.sheen.swiftUIColor(dark: dark)
        return [
            .init(color: color.opacity(dark ? 0.09 : 0.10), location: 0.0),
            .init(color: color.opacity(0.0), location: 0.72),
        ]
    }

    /// Store card subtle translucent fill matching the launcher's native glass material.
    public static func stitchStoreSurfaceFill(dark: Bool, selected: Bool, hovered: Bool) -> Color {
        let opacity: Double
        if selected {
            opacity = dark ? 0.11 : 0.09
        } else if hovered {
            opacity = dark ? 0.075 : 0.06
        } else {
            opacity = dark ? 0.04 : 0.035
        }
        return FlashTokens.Color.Text.primary.swiftUIColor(dark: dark).opacity(opacity)
    }

    /// Store drawer left-pane subtle translucent divider tint.
    public static func stitchDrawerListBackdrop(dark: Bool) -> Color {
        FlashTokens.Color.Text.primary.swiftUIColor(dark: dark).opacity(dark ? 0.025 : 0.02)
    }

    /// Store drawer right-pane surface fill letting the launcher glass show through cleanly.
    public static func stitchDrawerDetailBackdrop(dark: Bool) -> Color {
        FlashTokens.Color.Bg.window.swiftUIColor(dark: dark, opacity: dark ? 0.18 : 0.25)
    }
}

/// Layout metrics for the Stitch 4-column System Monitor Bento cards.
public enum StitchMonitorMetrics {
    public static let cardCount: Int = 4
    public static let cardRadius: CGFloat = 14
    public static let cardPad: CGFloat = 12
    public static let cardGap: CGFloat = 10
    public static let innerGap: CGFloat = 4
    public static let sparkStrokeWidth: CGFloat = 1.6
    public static let netStrokeWidth: CGFloat = 1.5
    public static let donutSize: CGFloat = 34
    public static let donutStrokeWidth: CGFloat = 3.5
    public static let progressHeight: CGFloat = 8
    public static let minSparklineSamples: Int = 2
    public static let maxHistory: Int = 30
    public static let bytesPerGiB: Double = 1_073_741_824
    public static let bytesPerGB: Double = 1_000_000_000
    public static let bytesPerMB: Double = 1_000_000
    public static let bytesPerKB: Double = 1_000
    public static let netFloorBytesPerSec: Double = 1_024
    public static let percentScale: Double = 100.0
    public static let halfDivisor: CGFloat = 2
}

extension FlashFont {
    public static let stitchMonitorEyebrow = NSFont.systemFont(ofSize: 11, weight: .medium)
    public static let stitchMonitorBadgeMono = NSFont.monospacedSystemFont(ofSize: 11, weight: .medium)
    public static let stitchMonitorValueMono = NSFont.monospacedSystemFont(ofSize: 20, weight: .semibold)
    public static let stitchMonitorRateMono = NSFont.monospacedSystemFont(ofSize: 12, weight: .medium)
}

extension FlashColor {
    /// Stitch `bg.card` fill for AppKit layers.
    @MainActor
    public static func stitchCardFill(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Bg.card.cgColor(dark: isDark)
    }

    /// Stitch card hairline border (`highlight` 8.5% dark / `stroke.divider` light).
    @MainActor
    public static func stitchCardBorder(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        if isDark {
            return FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: 0.085)
        }
        return FlashTokens.Color.Stroke.divider.cgColor(dark: false)
    }

    /// Semantic green (`status.success`) for CPU sparkline, Charging badge, Battery bar.
    @MainActor
    public static func stitchGrantedNSColor(for view: NSView) -> NSColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Status.success.nsColor(dark: isDark)
    }

    /// Semantic green translucent area fill under CPU sparkline (`14%` dark / `12%` light).
    @MainActor
    public static func stitchGrantedAreaNSColor(for view: NSView) -> NSColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Status.success.nsColor(dark: isDark, alpha: isDark ? 0.14 : 0.12)
    }

    /// Converts an EventKit `CGColor` into an `#RRGGBB` hex string using sRGB channels.
    public static func hexString(from cgColor: CGColor?) -> String {
        guard let cgColor,
            let nsColor = NSColor(cgColor: cgColor)?.usingColorSpace(.sRGB)
        else {
            return "#3B82F6"
        }
        let maxChannel: CGFloat = 255.0
        let r = Int((nsColor.redComponent * maxChannel).rounded())
        let g = Int((nsColor.greenComponent * maxChannel).rounded())
        let b = Int((nsColor.blueComponent * maxChannel).rounded())
        return String(format: "#%02X%02X%02X", r, g, b)
    }

    /// Dark window background color for non-borderless hosted windows (e.g. Calendar).
    public static var darkWindowBackgroundNSColor: NSColor {
        FlashTokens.Color.Bg.window.nsColor(dark: true)
    }

    /// Warm champagne accent (`chrome.beamAccent`) for RAM donut & Network sparkline.
    @MainActor
    public static func stitchSapphireGraphNSColor(for view: NSView) -> NSColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Chrome.beamAccent.nsColor(dark: isDark)
    }

    /// Subtle warm champagne area fill under Network sparkline.
    @MainActor
    public static func stitchSapphireAreaNSColor(for view: NSView) -> NSColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Chrome.beamAccent.nsColor(dark: isDark, alpha: isDark ? 0.10 : 0.08)
    }

    /// Gauge/progress track fill (`fill.control`).
    @MainActor
    public static func stitchTrackNSColor(for view: NSView) -> NSColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Fill.control.nsColor(dark: isDark)
    }

    /// Donut background ring stroke (`highlight` 8% dark / `stroke.divider` light).
    @MainActor
    public static func stitchDonutTrackNSColor(for view: NSView) -> NSColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return isDark
            ? FlashTokens.Color.Chrome.highlight.nsColor(dark: true, alpha: 0.08)
            : FlashTokens.Color.Stroke.divider.nsColor(dark: false)
    }

    /// Stitch elevated pill fill (`fill.control`) as `CGColor`.
    @MainActor
    public static func stitchPillCGColor(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Fill.control.cgColor(dark: isDark)
    }

    /// Stitch focused pill rim (`beamGlint` 28% dark / 32% light) as `CGColor`.
    @MainActor
    public static func stitchFocusRimCGColor(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Chrome.beamGlint.cgColor(dark: isDark, alpha: isDark ? 0.28 : 0.32)
    }

    /// Stitch inverted primary CTA fill (`text.primary`) as `CGColor`.
    @MainActor
    public static func stitchPrimaryCGColor(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Text.primary.cgColor(dark: isDark)
    }

    /// Stitch inverted primary CTA foreground (`bg.window`) as `NSColor`.
    @MainActor
    public static func stitchPrimaryInkNSColor(for view: NSView) -> NSColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Bg.window.nsColor(dark: isDark)
    }

    /// Pure white plate background for scannable QR codes.
    public static let stitchQRPlateCGColor: CGColor = FlashTokens.Color.Chrome.highlight.cgColor(dark: true)
}

/// Layout metrics for Stitch Clip Editor + Live QR Preview, Standalone QR Overlay, and Inline Arguments.
public enum StitchClipArgsMetrics {
    public static let outerPad: CGFloat = 16
    public static let splitGap: CGFloat = 16
    public static let bottomClearance: CGFloat = 64
    public static let cardRadius: CGFloat = 14
    public static let editorPad: CGFloat = 14
    public static let qrCardWidth: CGFloat = 216
    public static let qrCardPad: CGFloat = 16
    public static let qrPlateSize: CGFloat = 144
    public static let qrPlateRadius: CGFloat = 12
    public static let qrPlatePad: CGFloat = 10
    public static let standaloneQRSide: CGFloat = 188
    public static let standaloneCardWidth: CGFloat = 340
    public static let buttonHeight: CGFloat = 30
    public static let buttonPadH: CGFloat = 14
    public static let buttonRadius: CGFloat = 8
    public static let argPillRadius: CGFloat = 8
    public static let argPillHeight: CGFloat = 28
    public static let argPillPadH: CGFloat = 10
    public static let argInnerGap: CGFloat = 5
    public static let argFieldWidth: CGFloat = 112
    public static let argPopupWidth: CGFloat = 96
    public static let argStripGap: CGFloat = 6
    public static let returnKeyCode: UInt16 = 36
    public static let enterKeyCode: UInt16 = 76
    public static let escapeKeyCode: UInt16 = 53
}

extension FlashFont {
    public static let stitchArgText = NSFont.systemFont(ofSize: 12, weight: .regular)
    public static let stitchButtonMedium = NSFont.systemFont(ofSize: 12, weight: .medium)
    public static let stitchLookupBody = NSFont.systemFont(ofSize: 16, weight: .regular)
    public static let stitchLookupAnswer = NSFont.systemFont(ofSize: 16, weight: .medium)
    public static let stitchCalcHeroBig = NSFont.monospacedDigitSystemFont(ofSize: 27, weight: .semibold)
    public static let stitchCalcHeroMedium = NSFont.monospacedDigitSystemFont(ofSize: 20, weight: .semibold)
    public static let stitchCalcExprBig = NSFont.monospacedDigitSystemFont(ofSize: 18, weight: .medium)
    public static let stitchCalcExprCompact = NSFont.monospacedDigitSystemFont(ofSize: 15, weight: .medium)
    public static let stitchCalcMicroLabel = NSFont.systemFont(ofSize: 10, weight: .semibold)
    public static let stitchCalcNote = NSFont.systemFont(ofSize: 11, weight: .regular)
}

/// Layout metrics for Stitch Lookup / Translate cards and Calculator Split Hero card.
public enum StitchLookupCalcMetrics {
    public static let outerPad: CGFloat = 16
    public static let bottomClearance: CGFloat = 64
    public static let cardRadius: CGFloat = 12
    public static let cardPad: CGFloat = 20
    public static let cardGap: CGFloat = 14
    public static let headerHeight: CGFloat = 28
    public static let pillPadH: CGFloat = 10
    public static let pillRadius: CGFloat = 8
    public static let footerHeight: CGFloat = 26
    public static let dimAlpha: CGFloat = 0.55
    public static let fullAlpha: CGFloat = 1.0
    public static let calcHeroHeight: CGFloat = 122
    public static let calcHeroBottomGap: CGFloat = 10
    public static let calcArrowSize: CGFloat = 28
    public static let calcArrowRadius: CGFloat = 14
    public static let calcPillHeight: CGFloat = 22
    public static let calcPillRadius: CGFloat = 11
    public static let calcDotSize: CGFloat = 6
    public static let calcDotGap: CGFloat = 5
    public static let calcRowGap: CGFloat = 5
    public static let calcCompactThreshold: Int = 15
    public static let calcExprCompactThreshold: Int = 22
    public static let sapphireGlowStartX: CGFloat = 0.85
    public static let sapphireGlowStartY: CGFloat = 0.90
    public static let sapphireGlowEndX: CGFloat = 0.10
    public static let sapphireGlowEndY: CGFloat = 0.05
}

extension FlashColor {
    /// Stronger target-card border (`highlight` 12% dark / `stroke.divider` light) for Lookup & Calculator hero.
    @MainActor
    public static func stitchHeroBorder(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return isDark
            ? FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: 0.12)
            : FlashTokens.Color.Stroke.divider.cgColor(dark: false)
    }

    /// Radial warm champagne studio glow colors for Lookup target card and Calculator hero card.
    @MainActor
    public static func stitchHeroSapphireColors(for view: NSView) -> [CGColor] {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        let peak = FlashTokens.Color.Chrome.heroGlow.cgColor(dark: isDark, alpha: 0.09)
        let clear = FlashTokens.Color.Chrome.heroGlow.cgColor(dark: isDark, alpha: 0)
        return [peak, clear]
    }

    /// Selected grid card border (`beamGlint` 24% dark / 28% light).
    @MainActor
    public static func stitchGridSelectedRim(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Chrome.beamGlint.cgColor(dark: isDark, alpha: isDark ? 0.24 : 0.28)
    }

    /// Subtle warm champagne focus halo on selected grid cards.
    @MainActor
    public static func stitchGridSapphireHalo(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Chrome.beamAccent.cgColor(dark: isDark, alpha: isDark ? 0.20 : 0.16)
    }

    /// Window-toned inset well inside grid thumbnails (`bg.window`).
    @MainActor
    public static func stitchWindowWellCGColor(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Bg.window.cgColor(dark: isDark)
    }

    /// Translucent sidebar surface for 38% DocumentPane metadata panel.
    @MainActor
    public static func stitchMetaSidebarCGColor(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Bg.card.cgColor(dark: isDark, alpha: isDark ? 0.65 : 0.90)
    }

    /// Warm champagne web panel loading progress bar fill.
    @MainActor
    public static func stitchSapphireProgressCGColor(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return FlashTokens.Color.Chrome.sheen.cgColor(dark: isDark)
    }

    /// Subtle loading track under web panel header.
    @MainActor
    public static func stitchProgressTrackCGColor(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.theme.isDark(appearanceIsDark: view.effectiveAppearance.isDark)
        return isDark
            ? FlashTokens.Color.Chrome.highlight.cgColor(dark: true, alpha: 0.05)
            : FlashTokens.Color.Stroke.divider.cgColor(dark: false)
    }

    /// Semantic terminal green `NSColor` (dynamic dark/light appearance provider).
    public static let stitchTerminalGranted = NSColor(name: nil) { appearance in
        FlashTokens.Color.Status.success.nsColor(dark: appearance.isDark)
    }
}

/// Layout metrics for Stitch Plugin Pages (Grid, Form, Detail/Reading) and Web Panel.
public enum StitchPagesMetrics {
    public static let formPad: CGFloat = 20
    public static let formFieldGap: CGFloat = 14
    public static let formLabelGap: CGFloat = 6
    public static let formBottomClearance: CGFloat = 64
    public static let formInputRadius: CGFloat = 8
    public static let formTextEditorPad: CGFloat = 10
    public static let formSubmitPadH: CGFloat = 16
    public static let formSubmitPadV: CGFloat = 8
    public static let gridCardRadius: CGFloat = 14
    public static let gridCardPad: CGFloat = 8
    public static let gridThumbRadius: CGFloat = 8
    public static let gridHaloOpacity: Float = 0.9
    public static let gridHaloRadius: CGFloat = 3
    public static let detailBodyFraction: CGFloat = 0.62
    public static let detailNarrowStackWidth: CGFloat = 460
    public static let detailStackedMetaFraction: CGFloat = 0.36
    public static let detailPad: CGFloat = 20
    public static let detailMetaGap: CGFloat = 12
    public static let detailMetaInnerGap: CGFloat = 4
    public static let webProgressHeight: CGFloat = 3
    public static let webHostPillPadH: CGFloat = 10
    public static let webHostPillHeight: CGFloat = 24
    public static let webHostPillRadius: CGFloat = 12
}
