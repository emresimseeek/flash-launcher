import AppKit
import SwiftUI

/// Sizes of the Settings window: one floating glass sidebar (traffic lights, account, core pages,
/// then every extension) beside a detail pane with back and forward buttons.
///
/// Measured against the reference capture at 2 px per point (its traffic lights are 14 pt, 23 pt
/// apart, as macOS draws them), not eyeballed.
public enum SettingsSidebarMetrics {
    public static let width: CGFloat = 232
    /// The window's own corner: the reference measures 8 pt from the corner to the curve along the
    /// diagonal at 2 px per point, which a 26 pt continuous corner matches on screen.
    public static let windowCornerRadius: CGFloat = 26
    /// The sidebar floats this far from the window's top, left and bottom edges.
    public static let inset: CGFloat = 8
    /// Concentric with the window's corner: its radius minus the inset.
    public static let radius: CGFloat = windowCornerRadius - inset
    /// Room above the account row for the traffic lights, which macOS centres 26 pt down in a
    /// window with a unified toolbar.
    public static let trafficLightClearance: CGFloat = 46
    public static let padH: CGFloat = 8
    public static let rowHeight: CGFloat = 30
    public static let rowPadH: CGFloat = 6
    public static let rowGap: CGFloat = 2
    public static let rowRadius: CGFloat = 9
    public static let iconSize: CGFloat = 20
    public static let iconRadius: CGFloat = 5
    public static let iconGlyph: CGFloat = 11
    public static let iconLabelGap: CGFloat = 9
    public static let accountAvatar: CGFloat = 32
    public static let accountHeight: CGFloat = 48
    public static let accountBottomGap: CGFloat = 12
    public static let accountNameGap: CGFloat = 1
    /// The quiet gap between the core pages and the extensions, where a label used to sit.
    public static let groupGap: CGFloat = 14
    public static let bottomPad: CGFloat = 8
    /// The detail pane's header holding the back / forward capsule, level with the traffic lights.
    public static let detailHeaderHeight: CGFloat = 52
    public static let detailPadH: CGFloat = 16
    /// The capsule sits a little left of the cards, as the reference sets it.
    public static let navCapsuleLeading: CGFloat = 8
    public static let navCapsuleHeight: CGFloat = 34
    public static let navButtonWidth: CGFloat = 32
    public static let navDividerHeight: CGFloat = 16
    /// Theme picker: the swatch dot and the dropdown list.
    public static let themeSwatch: CGFloat = 14
    public static let themeSwatchInner: CGFloat = 6
    public static let themeMenuWidth: CGFloat = 240
    public static let themeMenuRowHeight: CGFloat = 30
    public static let themeMenuPad: CGFloat = 6
    public static let themeMenuSectionHeight: CGFloat = 26
    /// Text fields and path labels inside a settings row.
    public static let rowFieldWidth: CGFloat = 200
    public static let rowPathMaxWidth: CGFloat = 220
    /// Pinned suggestions: the reorder / remove glyph buttons.
    public static let pinButtonSize: CGFloat = 22
}

extension FlashStyle {
    /// The Settings canvas, drawn over an opaque `bgWindow` base. The reference canvas measures one
    /// flat `#121212` over a high-contrast wallpaper, so the window no longer blends the desktop
    /// in; half the deeper sidebar tone over `#141414` lands on that grey exactly.
    public static func settingsWindowFill(dark: Bool) -> Color {
        dark ? FlashStyle.bgSidebar.opacity(0.5) : FlashStyle.bgWindow
    }

    /// The sidebar's 1 px specular rim: brighter at the top edge, fading toward the bottom.
    public static func settingsSidebarRim(dark: Bool) -> LinearGradient {
        let top =
            dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.17)
            : FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.9)
        let bottom =
            dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.06)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false)
        return LinearGradient(colors: [top, bottom], startPoint: .top, endPoint: .bottom)
    }

    /// The fill inside the sidebar's Liquid Glass. Bare glass lifts the `#121212` canvas to about
    /// `#2E2E2E` on screen; the elevated surface at this opacity brings it back to the reference's
    /// `#1C1C1C`-`#201F1F`, leaving the glass its rim and edge light. A light theme keeps a milky card.
    @MainActor
    public static func settingsSidebarGlassFill(for view: NSView) -> CGColor {
        let dark = FlashThemeStore.shared.isDarkTheme
        let base = FlashColor.cgColor(dark ? FlashColor.bgElevated : FlashColor.bgCard, for: view)
        return base.copy(alpha: dark ? 0.72 : 0.55) ?? base
    }

    /// The nav capsule's divider and other quiet hairlines in the detail header.
    public static func settingsSidebarBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.08)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false)
    }

    /// The selected sidebar row: a soft lifted pill without an outline (`#444444` over `#242424`).
    public static func settingsSidebarSelection(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.105)
            : FlashTokens.Color.Fill.selected.swiftUIColor(dark: false)
    }

    /// The hovered sidebar row: half the selection.
    public static func settingsSidebarHover(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.045)
            : FlashTokens.Color.Fill.hover.swiftUIColor(dark: false)
    }

    /// The back / forward capsule in the detail header.
    public static func settingsNavCapsuleFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.055)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false)
    }

    /// A grouped settings card: a faint lift over the canvas and no outline.
    public static func settingsCardFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.038)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.94)
    }

    /// The hairline between two rows inside a settings card.
    public static func settingsCardDivider(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.055)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false, opacity: 0.7)
    }

    /// A light card on a light canvas needs a breath of shadow instead of an outline.
    public static func settingsCardShadow(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.shadow.swiftUIColor(dark: true, opacity: dark ? 0 : 0.05)
    }

    /// The account orb: a warm coral, amber and violet glass sphere.
    public static var settingsAvatarGradient: LinearGradient {
        LinearGradient(
            colors: [
                FlashThemedColor.swiftUIColor(0xFFB347),
                FlashThemedColor.swiftUIColor(0xF2725B),
                FlashThemedColor.swiftUIColor(0x9D8CFF),
            ],
            startPoint: .topLeading, endPoint: .bottomTrailing)
    }

    /// The orb's soft specular highlight in its upper left.
    public static var settingsAvatarSheen: RadialGradient {
        RadialGradient(
            colors: [
                FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.55),
                FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0),
            ],
            center: UnitPoint(x: 0.3, y: 0.25), startRadius: 0, endRadius: SettingsSidebarMetrics.accountAvatar * 0.55)
    }

    /// A core page's quiet tile: neutral glass with a light glyph, so only extensions carry colour.
    public static func settingsMonoTile(dark: Bool) -> LinearGradient {
        let top =
            dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.17)
            : FlashTokens.Color.Chrome.shadow.swiftUIColor(dark: true, opacity: 0.07)
        let bottom =
            dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.09)
            : FlashTokens.Color.Chrome.shadow.swiftUIColor(dark: true, opacity: 0.11)
        return LinearGradient(colors: [top, bottom], startPoint: .top, endPoint: .bottom)
    }

    public static func settingsMonoGlyph(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.86)
            : textSecondary
    }
}

/// A core Settings page's icon: the same squircle as the extensions, in neutral glass.
struct SettingsMonoIcon: View {
    let systemName: String
    let isDark: Bool

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsSidebarMetrics.iconRadius, style: .continuous)
        ZStack {
            shape
                .fill(FlashStyle.settingsMonoTile(dark: isDark))
                .overlay(shape.strokeBorder(RaycastIconTone.swiftUISpecularStroke, lineWidth: PageMetrics.dividerWidth))
            Image(systemName: systemName)
                .font(.system(size: SettingsSidebarMetrics.iconGlyph, weight: .medium))
                .foregroundStyle(FlashStyle.settingsMonoGlyph(dark: isDark))
        }
        .frame(width: SettingsSidebarMetrics.iconSize, height: SettingsSidebarMetrics.iconSize)
    }
}

/// The account orb: a glass sphere in place of a photo.
struct SettingsAvatarOrb: View {
    var body: some View {
        Circle()
            .fill(FlashStyle.settingsAvatarGradient)
            .overlay(Circle().fill(FlashStyle.settingsAvatarSheen))
            .overlay(Circle().strokeBorder(RaycastIconTone.swiftUISpecularStroke, lineWidth: PageMetrics.dividerWidth))
            .frame(width: SettingsSidebarMetrics.accountAvatar, height: SettingsSidebarMetrics.accountAvatar)
    }
}
