import AppKit
import SwiftUI

/// The role-to-token table of one curated theme, read from `color.themePalette.*` in
/// `design/tokens/theme.*.tokens.json`. `Raycast Dark` (the default) has no table: it is the base tokens.
struct ThemePalette: Sendable {
    let tokens: [FlashColorRole: FlashThemedColor]

    func token(for role: FlashColorRole) -> FlashThemedColor? { tokens[role] }

    static let flashClassic = ThemePalette(tokens: [
        .accentFill: FlashTokens.Color.ThemePalette.FlashClassic.accentFill,
        .accentFillPressed: FlashTokens.Color.ThemePalette.FlashClassic.accentFillPressed,
        .accentOnFill: FlashTokens.Color.ThemePalette.FlashClassic.accentOnFill,
        .accentText: FlashTokens.Color.ThemePalette.FlashClassic.accentText,
        .bgWindow: FlashTokens.Color.ThemePalette.FlashClassic.bgWindow,
        .bgSidebar: FlashTokens.Color.ThemePalette.FlashClassic.bgSidebar,
        .bgCard: FlashTokens.Color.ThemePalette.FlashClassic.bgCard,
        .bgElevated: FlashTokens.Color.ThemePalette.FlashClassic.bgElevated,
        .fillHover: FlashTokens.Color.ThemePalette.FlashClassic.fillHover,
        .fillSelected: FlashTokens.Color.ThemePalette.FlashClassic.fillSelected,
        .fillSelectedElevated: FlashTokens.Color.ThemePalette.FlashClassic.fillSelectedElevated,
        .fillField: FlashTokens.Color.ThemePalette.FlashClassic.fillField,
        .fillCode: FlashTokens.Color.ThemePalette.FlashClassic.fillCode,
        .fillControl: FlashTokens.Color.ThemePalette.FlashClassic.fillControl,
        .fillKeycap: FlashTokens.Color.ThemePalette.FlashClassic.fillKeycap,
        .fillControlPressed: FlashTokens.Color.ThemePalette.FlashClassic.fillControlPressed,
        .strokeDivider: FlashTokens.Color.ThemePalette.FlashClassic.strokeDivider,
        .strokeControl: FlashTokens.Color.ThemePalette.FlashClassic.strokeControl,
        .strokeOverlay: FlashTokens.Color.ThemePalette.FlashClassic.strokeOverlay,
        .strokeFocus: FlashTokens.Color.ThemePalette.FlashClassic.accentFill,
        .textPrimary: FlashTokens.Color.ThemePalette.FlashClassic.textPrimary,
        .textSecondary: FlashTokens.Color.ThemePalette.FlashClassic.textSecondary,
        .textTertiary: FlashTokens.Color.ThemePalette.FlashClassic.textTertiary,
        .textOnSelection: FlashTokens.Color.ThemePalette.FlashClassic.textOnSelection,
        .textOnSelectionSecondary: FlashTokens.Color.ThemePalette.FlashClassic.textOnSelectionSecondary,
        .textOnControl: FlashTokens.Color.ThemePalette.FlashClassic.textOnControl,
        .textOnControlSecondary: FlashTokens.Color.ThemePalette.FlashClassic.textOnControlSecondary,
        .textDisabled: FlashTokens.Color.ThemePalette.FlashClassic.textDisabled,
        .statusDanger: FlashTokens.Color.ThemePalette.FlashClassic.statusDanger,
        .statusSuccess: FlashTokens.Color.ThemePalette.FlashClassic.statusSuccess,
        .statusWarning: FlashTokens.Color.ThemePalette.FlashClassic.statusWarning,
    ])

    static let midnight = ThemePalette(tokens: [
        .accentFill: FlashTokens.Color.ThemePalette.Midnight.accentFill,
        .accentFillPressed: FlashTokens.Color.ThemePalette.Midnight.accentFillPressed,
        .accentOnFill: FlashTokens.Color.ThemePalette.Midnight.accentOnFill,
        .accentText: FlashTokens.Color.ThemePalette.Midnight.accentText,
        .bgWindow: FlashTokens.Color.ThemePalette.Midnight.bgWindow,
        .bgSidebar: FlashTokens.Color.ThemePalette.Midnight.bgSidebar,
        .bgCard: FlashTokens.Color.ThemePalette.Midnight.bgCard,
        .bgElevated: FlashTokens.Color.ThemePalette.Midnight.bgElevated,
        .fillHover: FlashTokens.Color.ThemePalette.Midnight.fillHover,
        .fillSelected: FlashTokens.Color.ThemePalette.Midnight.fillSelected,
        .fillSelectedElevated: FlashTokens.Color.ThemePalette.Midnight.fillSelectedElevated,
        .fillField: FlashTokens.Color.ThemePalette.Midnight.fillField,
        .fillCode: FlashTokens.Color.ThemePalette.Midnight.fillCode,
        .fillControl: FlashTokens.Color.ThemePalette.Midnight.fillControl,
        .fillKeycap: FlashTokens.Color.ThemePalette.Midnight.fillKeycap,
        .fillControlPressed: FlashTokens.Color.ThemePalette.Midnight.fillControlPressed,
        .strokeDivider: FlashTokens.Color.ThemePalette.Midnight.strokeDivider,
        .strokeControl: FlashTokens.Color.ThemePalette.Midnight.strokeControl,
        .strokeOverlay: FlashTokens.Color.ThemePalette.Midnight.strokeOverlay,
        .strokeFocus: FlashTokens.Color.ThemePalette.Midnight.accentFill,
        .textPrimary: FlashTokens.Color.ThemePalette.Midnight.textPrimary,
        .textSecondary: FlashTokens.Color.ThemePalette.Midnight.textSecondary,
        .textTertiary: FlashTokens.Color.ThemePalette.Midnight.textTertiary,
        .textOnSelection: FlashTokens.Color.ThemePalette.Midnight.textOnSelection,
        .textOnSelectionSecondary: FlashTokens.Color.ThemePalette.Midnight.textOnSelectionSecondary,
        .textOnControl: FlashTokens.Color.ThemePalette.Midnight.textOnControl,
        .textOnControlSecondary: FlashTokens.Color.ThemePalette.Midnight.textOnControlSecondary,
        .textDisabled: FlashTokens.Color.ThemePalette.Midnight.textDisabled,
        .statusDanger: FlashTokens.Color.ThemePalette.Midnight.statusDanger,
        .statusSuccess: FlashTokens.Color.ThemePalette.Midnight.statusSuccess,
        .statusWarning: FlashTokens.Color.ThemePalette.Midnight.statusWarning,
    ])

    static let sunset = ThemePalette(tokens: [
        .accentFill: FlashTokens.Color.ThemePalette.Sunset.accentFill,
        .accentFillPressed: FlashTokens.Color.ThemePalette.Sunset.accentFillPressed,
        .accentOnFill: FlashTokens.Color.ThemePalette.Sunset.accentOnFill,
        .accentText: FlashTokens.Color.ThemePalette.Sunset.accentText,
        .bgWindow: FlashTokens.Color.ThemePalette.Sunset.bgWindow,
        .bgSidebar: FlashTokens.Color.ThemePalette.Sunset.bgSidebar,
        .bgCard: FlashTokens.Color.ThemePalette.Sunset.bgCard,
        .bgElevated: FlashTokens.Color.ThemePalette.Sunset.bgElevated,
        .fillHover: FlashTokens.Color.ThemePalette.Sunset.fillHover,
        .fillSelected: FlashTokens.Color.ThemePalette.Sunset.fillSelected,
        .fillSelectedElevated: FlashTokens.Color.ThemePalette.Sunset.fillSelectedElevated,
        .fillField: FlashTokens.Color.ThemePalette.Sunset.fillField,
        .fillCode: FlashTokens.Color.ThemePalette.Sunset.fillCode,
        .fillControl: FlashTokens.Color.ThemePalette.Sunset.fillControl,
        .fillKeycap: FlashTokens.Color.ThemePalette.Sunset.fillKeycap,
        .fillControlPressed: FlashTokens.Color.ThemePalette.Sunset.fillControlPressed,
        .strokeDivider: FlashTokens.Color.ThemePalette.Sunset.strokeDivider,
        .strokeControl: FlashTokens.Color.ThemePalette.Sunset.strokeControl,
        .strokeOverlay: FlashTokens.Color.ThemePalette.Sunset.strokeOverlay,
        .strokeFocus: FlashTokens.Color.ThemePalette.Sunset.accentFill,
        .textPrimary: FlashTokens.Color.ThemePalette.Sunset.textPrimary,
        .textSecondary: FlashTokens.Color.ThemePalette.Sunset.textSecondary,
        .textTertiary: FlashTokens.Color.ThemePalette.Sunset.textTertiary,
        .textOnSelection: FlashTokens.Color.ThemePalette.Sunset.textOnSelection,
        .textOnSelectionSecondary: FlashTokens.Color.ThemePalette.Sunset.textOnSelectionSecondary,
        .textOnControl: FlashTokens.Color.ThemePalette.Sunset.textOnControl,
        .textOnControlSecondary: FlashTokens.Color.ThemePalette.Sunset.textOnControlSecondary,
        .textDisabled: FlashTokens.Color.ThemePalette.Sunset.textDisabled,
        .statusDanger: FlashTokens.Color.ThemePalette.Sunset.statusDanger,
        .statusSuccess: FlashTokens.Color.ThemePalette.Sunset.statusSuccess,
        .statusWarning: FlashTokens.Color.ThemePalette.Sunset.statusWarning,
    ])

    static let raycastLight = ThemePalette(tokens: [
        .accentFill: FlashTokens.Color.ThemePalette.RaycastLight.accentFill,
        .accentFillPressed: FlashTokens.Color.ThemePalette.RaycastLight.accentFillPressed,
        .accentOnFill: FlashTokens.Color.ThemePalette.RaycastLight.accentOnFill,
        .accentText: FlashTokens.Color.ThemePalette.RaycastLight.accentText,
        .bgWindow: FlashTokens.Color.ThemePalette.RaycastLight.bgWindow,
        .bgSidebar: FlashTokens.Color.ThemePalette.RaycastLight.bgSidebar,
        .bgCard: FlashTokens.Color.ThemePalette.RaycastLight.bgCard,
        .bgElevated: FlashTokens.Color.ThemePalette.RaycastLight.bgElevated,
        .fillHover: FlashTokens.Color.ThemePalette.RaycastLight.fillHover,
        .fillSelected: FlashTokens.Color.ThemePalette.RaycastLight.fillSelected,
        .fillSelectedElevated: FlashTokens.Color.ThemePalette.RaycastLight.fillSelectedElevated,
        .fillField: FlashTokens.Color.ThemePalette.RaycastLight.fillField,
        .fillCode: FlashTokens.Color.ThemePalette.RaycastLight.fillCode,
        .fillControl: FlashTokens.Color.ThemePalette.RaycastLight.fillControl,
        .fillKeycap: FlashTokens.Color.ThemePalette.RaycastLight.fillKeycap,
        .fillControlPressed: FlashTokens.Color.ThemePalette.RaycastLight.fillControlPressed,
        .strokeDivider: FlashTokens.Color.ThemePalette.RaycastLight.strokeDivider,
        .strokeControl: FlashTokens.Color.ThemePalette.RaycastLight.strokeControl,
        .strokeOverlay: FlashTokens.Color.ThemePalette.RaycastLight.strokeOverlay,
        .strokeFocus: FlashTokens.Color.ThemePalette.RaycastLight.accentFill,
        .textPrimary: FlashTokens.Color.ThemePalette.RaycastLight.textPrimary,
        .textSecondary: FlashTokens.Color.ThemePalette.RaycastLight.textSecondary,
        .textTertiary: FlashTokens.Color.ThemePalette.RaycastLight.textTertiary,
        .textOnSelection: FlashTokens.Color.ThemePalette.RaycastLight.textOnSelection,
        .textOnSelectionSecondary: FlashTokens.Color.ThemePalette.RaycastLight.textOnSelectionSecondary,
        .textOnControl: FlashTokens.Color.ThemePalette.RaycastLight.textOnControl,
        .textOnControlSecondary: FlashTokens.Color.ThemePalette.RaycastLight.textOnControlSecondary,
        .textDisabled: FlashTokens.Color.ThemePalette.RaycastLight.textDisabled,
        .statusDanger: FlashTokens.Color.ThemePalette.RaycastLight.statusDanger,
        .statusSuccess: FlashTokens.Color.ThemePalette.RaycastLight.statusSuccess,
        .statusWarning: FlashTokens.Color.ThemePalette.RaycastLight.statusWarning,
    ])
}

/// Applies the active theme to a SwiftUI window root: its colour scheme, plus an identity that
/// changes with the theme and accent. Many helpers turn tokens into fixed `Color` values while a
/// body runs, so a new identity is what makes every open window repaint at once on a theme switch.
struct FlashThemedRoot: ViewModifier {
    private var store: FlashThemeStore { FlashThemeStore.shared }

    func body(content: Content) -> some View {
        content
            .id(store.paletteID)
            .preferredColorScheme(store.colorScheme)
    }
}

extension View {
    /// See `FlashThemedRoot`.
    func flashThemed() -> some View {
        modifier(FlashThemedRoot())
    }
}
