import AppKit
import Foundation
import Observation
import SwiftUI

/// Immutable 31-role custom theme palette resolved by Rust `core` from a `.flashtheme` v1 file.
///
/// Lives inside `Design/` so every color conversion and dynamic palette override remains inside
/// the token-gated design layer.
public struct CustomThemePalette: Sendable, Equatable {
    public static let defaultGlassOpacity: Double = 0.78
    public static let defaultGlassTintAlpha: Double = 0.12
    public static let defaultBlurStyle: String = "regular"

    public let id: String
    public let name: String
    public let isDark: Bool
    public let glassOpacity: Double
    public let glassTintAlpha: Double
    public let blurStyle: String
    public let roles: [FlashColorRole: UInt32]

    public init(
        id: String,
        name: String,
        isDark: Bool,
        glassOpacity: Double,
        glassTintAlpha: Double,
        blurStyle: String,
        roles: [FlashColorRole: UInt32]
    ) {
        self.id = id
        self.name = name
        self.isDark = isDark
        self.glassOpacity = glassOpacity
        self.glassTintAlpha = glassTintAlpha
        self.blurStyle = blurStyle
        self.roles = roles
    }

    public init(from resolved: ResolvedPaletteDTO) {
        var mapped: [FlashColorRole: UInt32] = [:]
        mapped.reserveCapacity(FlashColorRole.allCases.count)
        for (key, rgb) in resolved.rolesRgb {
            if let role = FlashColorRole.fromStudioKey(key) {
                mapped[role] = rgb
            }
        }
        self.init(
            id: resolved.id,
            name: resolved.name,
            isDark: resolved.isDark,
            glassOpacity: resolved.glassOpacity,
            glassTintAlpha: resolved.glassTintAlpha,
            blurStyle: resolved.blurStyle,
            roles: mapped
        )
    }

    /// Returns a fixed-polarity token pair for `role` when present in this custom palette.
    func token(for role: FlashColorRole) -> FlashThemedColor? {
        guard let rgb = roles[role] else { return nil }
        return FlashThemedColor(light: rgb, dark: rgb)
    }

    /// Resolves `role` as `0xRRGGBB` when present.
    public func rgb(for role: FlashColorRole) -> UInt32? {
        roles[role]
    }
}

extension FlashColorRole {
    /// Maps Rust `themes::schema::ALL_COLOR_ROLES` snake_case keys to macOS `FlashColorRole`.
    public static func fromStudioKey(_ key: String) -> FlashColorRole? {
        switch key {
        case "accent_fill": return .accentFill
        case "accent_fill_pressed": return .accentFillPressed
        case "accent_on_fill": return .accentOnFill
        case "accent_text": return .accentText
        case "bg_window": return .bgWindow
        case "bg_sidebar": return .bgSidebar
        case "bg_card": return .bgCard
        case "bg_elevated": return .bgElevated
        case "fill_hover": return .fillHover
        case "fill_selected": return .fillSelected
        case "fill_selected_elevated": return .fillSelectedElevated
        case "fill_field": return .fillField
        case "fill_code": return .fillCode
        case "fill_control": return .fillControl
        case "fill_keycap": return .fillKeycap
        case "fill_control_pressed": return .fillControlPressed
        case "stroke_divider": return .strokeDivider
        case "stroke_control": return .strokeControl
        case "stroke_overlay": return .strokeOverlay
        case "stroke_focus": return .strokeFocus
        case "text_primary": return .textPrimary
        case "text_secondary": return .textSecondary
        case "text_tertiary": return .textTertiary
        case "text_on_selection": return .textOnSelection
        case "text_on_selection_secondary": return .textOnSelectionSecondary
        case "text_on_control": return .textOnControl
        case "text_on_control_secondary": return .textOnControlSecondary
        case "text_disabled": return .textDisabled
        case "status_danger": return .statusDanger
        case "status_success": return .statusSuccess
        case "status_warning": return .statusWarning
        default: return nil
        }
    }
}

/// Holds the active custom `.flashtheme` palette and any transient Theme Studio live-preview
/// override, pushing updates straight into `FlashThemeStore.shared` so every open SwiftUI and
/// AppKit window recolors immediately.
@MainActor
@Observable
public final class CustomThemeStore {
    public static let shared = CustomThemeStore()

    public private(set) var activePalette: CustomThemePalette?
    public private(set) var livePreviewPalette: CustomThemePalette?
    public private(set) var revision: UInt64 = 0

    /// Hook invoked by `AppDelegate` to repaint open AppKit panels/windows and update `NSAppearance`.
    @ObservationIgnored public var onPaletteChanged: (@MainActor () -> Void)?

    public init() {}

    /// The palette currently applied to the UI (transient live preview takes precedence over saved).
    public var effectivePalette: CustomThemePalette? {
        livePreviewPalette ?? activePalette
    }

    /// Applies the persisted active custom theme (`nil` restores curated built-in `[ui] theme`).
    public func applyActive(_ resolved: ResolvedPaletteDTO?) {
        let next = resolved.map(CustomThemePalette.init(from:))
        guard activePalette != next else { return }
        activePalette = next
        commitToThemeStore()
    }

    /// Applies a transient live-preview palette while editing in Theme Studio.
    public func setLivePreview(_ resolved: ResolvedPaletteDTO?) {
        let next = resolved.map(CustomThemePalette.init(from:))
        guard livePreviewPalette != next else { return }
        livePreviewPalette = next
        commitToThemeStore()
    }

    /// Ends live preview and reverts to `activePalette` (or the curated built-in theme).
    public func clearLivePreview() {
        guard livePreviewPalette != nil else { return }
        livePreviewPalette = nil
        commitToThemeStore()
    }

    /// Clears both active and preview palettes (used by tests and reset flows).
    public func reset() {
        activePalette = nil
        livePreviewPalette = nil
        commitToThemeStore()
    }

    private func commitToThemeStore() {
        revision &+= 1
        FlashThemeStore.shared.applyCustomPalette(effectivePalette)
        onPaletteChanged?()
    }
}

/// Token-gated color conversion helpers for Theme Studio editors and status badges.
@MainActor
public enum StudioColorCodec {
    /// Converts a `#RRGGBB` hex string to a SwiftUI `Color`, falling back to `FlashStyle.accentFill`.
    public static func swiftUIColor(hex: String) -> Color {
        FlashStyle.swatch(hex: hex)
    }

    /// Converts a SwiftUI `Color` into canonical uppercase `#RRGGBB`.
    public static func hexString(from color: Color) -> String {
        let nsColor = NSColor(color)
        guard let packed = FlashColor.packSRGB(nsColor) else {
            return "#FF6363"
        }
        let rgb = (packed >> 8) & 0x00FF_FFFF
        return String(format: "#%06X", rgb)
    }

    /// Translucent pill fill derived from a semantic status color.
    public static func statusPillFill(_ color: Color) -> Color {
        color.opacity(0.14)
    }

    /// Hairline pill border derived from a semantic status color.
    public static func statusPillBorder(_ color: Color) -> Color {
        color.opacity(0.32)
    }

    /// Monospace recovery key container background.
    public static func recoveryBoxFill(dark: Bool) -> Color {
        FlashTokens.Color.Fill.code.swiftUIColor(dark: dark, opacity: dark ? 0.90 : 0.96)
    }
}

/// Layout metrics for Theme Studio, Encrypted Backups, BYO-Folder Sync, and Cloud E2EE settings UI.
public enum StudioMetrics {
    public static let swatchDotSize: CGFloat = 16
    public static let swatchPreviewWidth: CGFloat = 44
    public static let swatchPreviewHeight: CGFloat = 28
    public static let swatchPreviewRadius: CGFloat = 6
    public static let hexFieldWidth: CGFloat = 92
    public static let sliderWidth: CGFloat = 156
    public static let badgePadH: CGFloat = 8
    public static let badgePadV: CGFloat = 3
    public static let badgeRadius: CGFloat = 6
    public static let compactGap: CGFloat = 6
    public static let sectionGap: CGFloat = 10
    public static let swatchGridGap: CGFloat = 10
    public static let recoveryBoxPad: CGFloat = 12
    public static let recoveryBoxRadius: CGFloat = 8
    public static let contrastBarWidth: CGFloat = 60
    public static let reorderButtonSize: CGFloat = 22
    public static let sheetMinWidth: CGFloat = 420
    public static let colorPickerMinColumnWidth: CGFloat = 210
    public static let jsonEditorMinHeight: CGFloat = 140
    public static let fullOpacity: Double = 1.0
    public static let mutedPreviewOpacity: Double = 0.45
}
