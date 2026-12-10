import AppKit
import SwiftUI
import Synchronization

/// Single visual theme (`Space Black`) used across the entire macOS app.
public enum FlashThemeMode: String, CaseIterable, Sendable, Equatable {
    case `default` = "default"

    public var displayName: String {
        "Space Black"
    }

    /// Always resolves to `.darkAqua` for the single Space Black theme.
    public var forcedAppearanceName: NSAppearance.Name? {
        .darkAqua
    }

    /// Always returns `true` for the single Space Black theme.
    public func isDark(appearanceIsDark: Bool) -> Bool {
        true
    }

    public static func resolve(_ value: String?) -> FlashThemeMode {
        .default
    }

    var previewBackground: FlashThemedColor {
        FlashTokens.Color.Bg.window
    }

    var previewCard: FlashThemedColor {
        FlashTokens.Color.Bg.card
    }

    var previewStroke: FlashThemedColor {
        FlashTokens.Color.Stroke.control
    }
}

/// Accent color choice stored under `[ui] accent`.
public enum FlashAccentChoice: String, CaseIterable, Sendable, Equatable {
    case `default` = "default"
    case blue = "blue"
    case purple = "purple"
    case pink = "pink"
    case red = "red"
    case orange = "orange"
    case yellow = "yellow"
    case green = "green"
    case graphite = "graphite"

    public var displayName: String {
        switch self {
        case .default: "Default"
        case .blue: "Blue"
        case .purple: "Purple"
        case .pink: "Pink"
        case .red: "Red"
        case .orange: "Orange"
        case .yellow: "Yellow"
        case .green: "Green"
        case .graphite: "Graphite"
        }
    }

    var fillToken: FlashThemedColor {
        switch self {
        case .default: FlashTokens.Color.AccentPalette.Ember.fill
        case .blue: FlashTokens.Color.AccentPalette.Blue.fill
        case .purple: FlashTokens.Color.AccentPalette.Purple.fill
        case .pink: FlashTokens.Color.AccentPalette.Pink.fill
        case .red: FlashTokens.Color.AccentPalette.Red.fill
        case .orange: FlashTokens.Color.AccentPalette.Orange.fill
        case .yellow: FlashTokens.Color.AccentPalette.Yellow.fill
        case .green: FlashTokens.Color.AccentPalette.Green.fill
        case .graphite: FlashTokens.Color.AccentPalette.Graphite.fill
        }
    }

    var fillPressedToken: FlashThemedColor {
        switch self {
        case .default: FlashTokens.Color.AccentPalette.Ember.fillPressed
        case .blue: FlashTokens.Color.AccentPalette.Blue.fillPressed
        case .purple: FlashTokens.Color.AccentPalette.Purple.fillPressed
        case .pink: FlashTokens.Color.AccentPalette.Pink.fillPressed
        case .red: FlashTokens.Color.AccentPalette.Red.fillPressed
        case .orange: FlashTokens.Color.AccentPalette.Orange.fillPressed
        case .yellow: FlashTokens.Color.AccentPalette.Yellow.fillPressed
        case .green: FlashTokens.Color.AccentPalette.Green.fillPressed
        case .graphite: FlashTokens.Color.AccentPalette.Graphite.fillPressed
        }
    }

    var onFillToken: FlashThemedColor {
        switch self {
        case .default: FlashTokens.Color.AccentPalette.Ember.onFill
        case .blue: FlashTokens.Color.AccentPalette.Blue.onFill
        case .purple: FlashTokens.Color.AccentPalette.Purple.onFill
        case .pink: FlashTokens.Color.AccentPalette.Pink.onFill
        case .red: FlashTokens.Color.AccentPalette.Red.onFill
        case .orange: FlashTokens.Color.AccentPalette.Orange.onFill
        case .yellow: FlashTokens.Color.AccentPalette.Yellow.onFill
        case .green: FlashTokens.Color.AccentPalette.Green.onFill
        case .graphite: FlashTokens.Color.AccentPalette.Graphite.onFill
        }
    }

    var textToken: FlashThemedColor {
        switch self {
        case .default: FlashTokens.Color.AccentPalette.Ember.text
        case .blue: FlashTokens.Color.AccentPalette.Blue.text
        case .purple: FlashTokens.Color.AccentPalette.Purple.text
        case .pink: FlashTokens.Color.AccentPalette.Pink.text
        case .red: FlashTokens.Color.AccentPalette.Red.text
        case .orange: FlashTokens.Color.AccentPalette.Orange.text
        case .yellow: FlashTokens.Color.AccentPalette.Yellow.text
        case .green: FlashTokens.Color.AccentPalette.Green.text
        case .graphite: FlashTokens.Color.AccentPalette.Graphite.text
        }
    }

    public static func resolve(_ value: String?) -> FlashAccentChoice {
        guard let value, let parsed = FlashAccentChoice(rawValue: value) else { return .default }
        return parsed
    }
}

/// Launcher window size preset stored under `[ui] window_size`.
public enum FlashLauncherSize: String, CaseIterable, Sendable, Equatable {
    case compact = "compact"
    case `default` = "default"
    case large = "large"

    public var displayName: String {
        switch self {
        case .compact: "Compact"
        case .default: "Default"
        case .large: "Large"
        }
    }

    public var panelWidth: CGFloat {
        switch self {
        case .compact: CGFloat(FlashTokens.LauncherSize.compactWidth)
        case .default: CGFloat(FlashTokens.LauncherSize.standardWidth)
        case .large: CGFloat(FlashTokens.LauncherSize.largeWidth)
        }
    }

    public var panelHeight: CGFloat {
        switch self {
        case .compact: CGFloat(FlashTokens.LauncherSize.compactHeight)
        case .default: CGFloat(FlashTokens.LauncherSize.standardHeight)
        case .large: CGFloat(FlashTokens.LauncherSize.largeHeight)
        }
    }

    public var emojiColumns: Int {
        switch self {
        case .compact: Int(FlashTokens.Emoji.compactColumns)
        case .default: Int(FlashTokens.Emoji.columns)
        case .large: Int(FlashTokens.Emoji.largeColumns)
        }
    }

    public static func resolve(_ value: String?) -> FlashLauncherSize {
        guard let value, let parsed = FlashLauncherSize(rawValue: value) else { return .default }
        return parsed
    }
}

/// Emoji grid dimensions sourced from `design/tokens/size.tokens.json`.
public enum EmojiGridMetrics {
    public static let cellSize: CGFloat = CGFloat(FlashTokens.Emoji.cellSize)
    public static let tileHeight: CGFloat = 56
    public static let gridSpacing: CGFloat = CGFloat(FlashTokens.Emoji.gridSpacing)
    public static let cellRadius: CGFloat = 10
    public static let pillBarHeight: CGFloat = 44
    public static let previewBarHeight: CGFloat = 42
    public static let previewBadgeSize: CGFloat = 30
    public static let previewBadgeRadius: CGFloat = 7
    public static let glyphFont: Font = .system(size: 30)
    public static let previewGlyphFont: Font = .system(size: CGFloat(FlashTokens.Emoji.previewGlyphSize))
    public static let selectionBorderWidth: CGFloat = PanelMetrics.dividerWidth
    public static let defaultColumns: Int = Int(FlashTokens.Emoji.columns)
    public static let storePillHeight: CGFloat = 26
    public static let storePillPadH: CGFloat = 10
    public static let storePillRadius: CGFloat = 7
    public static let singleLine: Int = 1
}

/// Appearance control sizes sourced from `design/tokens/size.tokens.json`.
public enum AppearanceControlMetrics {
    public static let swatchSize: CGFloat = CGFloat(FlashTokens.Settings.swatchSize)
    public static let swatchStrokeWidth: CGFloat = CGFloat(FlashTokens.Settings.swatchStrokeWidth)
    public static let themeChipWidth: CGFloat = CGFloat(FlashTokens.Settings.themeChipWidth)
    public static let themeChipHeight: CGFloat = CGFloat(FlashTokens.Settings.themeChipHeight)
    public static let themeChipRadius: CGFloat = CGFloat(FlashTokens.Settings.themeChipRadius)
    public static let themeChipBarHeight: CGFloat = CGFloat(FlashTokens.Settings.themeChipBarHeight)
    public static let tonePillSize: CGFloat = CGFloat(FlashTokens.Settings.tonePillSize)
}

/// Semantic color role resolved through `FlashThemeStore` (locked to Space Black).
public enum FlashColorRole: Sendable, CaseIterable {
    case accentFill
    case accentFillPressed
    case accentOnFill
    case accentText
    case bgWindow
    case bgSidebar
    case bgCard
    case bgElevated
    case fillHover
    case fillSelected
    case fillSelectedElevated
    case fillField
    case fillCode
    case fillControl
    case fillKeycap
    case fillControlPressed
    case strokeDivider
    case strokeControl
    case strokeOverlay
    case strokeFocus
    case textPrimary
    case textSecondary
    case textTertiary
    case textOnSelection
    case textOnSelectionSecondary
    case textOnControl
    case textOnControlSecondary
    case textDisabled
    case statusDanger
    case statusSuccess
    case statusWarning
}

/// Holds active accent and window size selection and resolves Space Black semantic tokens.
@MainActor
@Observable
public final class FlashThemeStore {
    public static let shared = FlashThemeStore()
    nonisolated private static let activePalette = Mutex<(theme: FlashThemeMode, accent: FlashAccentChoice)>(
        (
            .default, .default
        ))

    public private(set) var theme: FlashThemeMode = .default
    public private(set) var accent: FlashAccentChoice = .default
    public private(set) var windowSize: FlashLauncherSize = .default
    public private(set) var appearanceSetting: String = "dark"
    public private(set) var revision: UInt64 = 0
    private var styleColors: [FlashColorRole: Color] = [:]
    private var swatchColors: [FlashAccentChoice: Color] = [:]
    private var previewBgColors: [FlashThemeMode: Color] = [:]
    private var previewCardColors: [FlashThemeMode: Color] = [:]
    private var previewStrokeColors: [FlashThemeMode: Color] = [:]

    public init() {
        rebuildStyleColors()
    }

    /// Updates active UI preferences while keeping the single Space Black theme locked.
    public func apply(
        appearance: String? = nil,
        theme: String? = nil,
        accent: String? = nil,
        windowSize: String? = nil
    ) {
        let previousAccent = self.accent
        appearanceSetting = "dark"
        self.theme = .default
        if let accent { self.accent = FlashAccentChoice.resolve(accent) }
        if let windowSize { self.windowSize = FlashLauncherSize.resolve(windowSize) }
        let snapshot = (self.theme, self.accent)
        Self.activePalette.withLock { $0 = snapshot }
        if previousAccent != self.accent || styleColors.isEmpty {
            rebuildStyleColors()
        }
        revision &+= 1
    }

    public func resetToDefaults() {
        appearanceSetting = "dark"
        theme = .default
        accent = .default
        windowSize = .default
        Self.activePalette.withLock { $0 = (.default, .default) }
        rebuildStyleColors()
        revision &+= 1
    }

    /// Always `.darkAqua` for the single Space Black theme.
    public var preferredNSAppearance: NSAppearance? {
        NSAppearance(named: .darkAqua)
    }

    private func rebuildStyleColors() {
        var next: [FlashColorRole: Color] = [:]
        next.reserveCapacity(FlashColorRole.allCases.count)
        for role in FlashColorRole.allCases {
            let pair = Self.themedColor(for: role, theme: theme, accent: accent)
            next[role] = FlashThemedColor.swiftUIColor(pair.dark)
        }
        styleColors = next

        var swatches: [FlashAccentChoice: Color] = [:]
        swatches.reserveCapacity(FlashAccentChoice.allCases.count)
        for choice in FlashAccentChoice.allCases {
            swatches[choice] = FlashThemedColor.swiftUIColor(choice.fillToken.dark)
        }
        swatchColors = swatches

        var bgs: [FlashThemeMode: Color] = [:]
        var cards: [FlashThemeMode: Color] = [:]
        var strokes: [FlashThemeMode: Color] = [:]
        for mode in FlashThemeMode.allCases {
            bgs[mode] = FlashThemedColor.swiftUIColor(mode.previewBackground.dark)
            cards[mode] = FlashThemedColor.swiftUIColor(mode.previewCard.dark)
            strokes[mode] = FlashThemedColor.swiftUIColor(mode.previewStroke.dark)
        }
        previewBgColors = bgs
        previewCardColors = cards
        previewStrokeColors = strokes
    }

    /// Cached per-revision SwiftUI `Color` for `role`.
    public func styleColor(for role: FlashColorRole) -> Color {
        _ = revision
        if let cached = styleColors[role] {
            return cached
        }
        return FlashThemedColor.swiftUIColor(themedColor(for: role).dark)
    }

    /// Accent swatch color in Space Black.
    public func swatchColor(for choice: FlashAccentChoice) -> Color {
        _ = revision
        if let cached = swatchColors[choice] {
            return cached
        }
        return FlashThemedColor.swiftUIColor(choice.fillToken.dark)
    }

    public func previewBackground(for mode: FlashThemeMode) -> Color {
        _ = revision
        return previewBgColors[mode] ?? FlashThemedColor.swiftUIColor(mode.previewBackground.dark)
    }

    public func previewCard(for mode: FlashThemeMode) -> Color {
        _ = revision
        return previewCardColors[mode] ?? FlashThemedColor.swiftUIColor(mode.previewCard.dark)
    }

    public func previewStroke(for mode: FlashThemeMode) -> Color {
        _ = revision
        return previewStrokeColors[mode] ?? FlashThemedColor.swiftUIColor(mode.previewStroke.dark)
    }

    func themedColor(for role: FlashColorRole) -> FlashThemedColor {
        Self.themedColor(for: role, theme: theme, accent: accent)
    }

    public func resolveNSColor(_ role: FlashColorRole, appearance: NSAppearance? = nil) -> NSColor {
        let pair = Self.themedColor(for: role, theme: theme, accent: accent)
        return FlashThemedColor.srgb(pair.dark)
    }

    nonisolated public static func dynamicNSColor(for role: FlashColorRole) -> NSColor {
        NSColor(name: nil) { _ in
            let (theme, accent) = activePalette.withLock { $0 }
            let pair = themedColor(for: role, theme: theme, accent: accent)
            return FlashThemedColor.srgb(pair.dark)
        }
    }

    nonisolated static func themedColor(
        for role: FlashColorRole,
        theme: FlashThemeMode,
        accent: FlashAccentChoice
    ) -> FlashThemedColor {
        if let accentPair = accentToken(for: role, accent: accent) {
            return accentPair
        }
        return defaultSurfaceToken(for: role)
    }

    nonisolated private static func accentToken(for role: FlashColorRole, accent: FlashAccentChoice)
        -> FlashThemedColor?
    {
        switch role {
        case .accentFill, .strokeFocus: accent.fillToken
        case .accentFillPressed: accent.fillPressedToken
        case .accentOnFill: accent.onFillToken
        case .accentText: accent.textToken
        default: nil
        }
    }

    nonisolated private static func defaultSurfaceToken(for role: FlashColorRole) -> FlashThemedColor {
        switch role {
        case .accentFill: FlashTokens.Color.Accent.fill
        case .accentFillPressed: FlashTokens.Color.Accent.fillPressed
        case .accentOnFill: FlashTokens.Color.Accent.onFill
        case .accentText: FlashTokens.Color.Accent.text
        case .bgWindow: FlashTokens.Color.Bg.window
        case .bgSidebar: FlashTokens.Color.Bg.sidebar
        case .bgCard: FlashTokens.Color.Bg.card
        case .bgElevated: FlashTokens.Color.Bg.elevated
        case .fillHover: FlashTokens.Color.Fill.hover
        case .fillSelected: FlashTokens.Color.Fill.selected
        case .fillSelectedElevated: FlashTokens.Color.Fill.selectedElevated
        case .fillField: FlashTokens.Color.Fill.field
        case .fillCode: FlashTokens.Color.Fill.code
        case .fillControl: FlashTokens.Color.Fill.control
        case .fillKeycap: FlashTokens.Color.Fill.keycap
        case .fillControlPressed: FlashTokens.Color.Fill.controlPressed
        case .strokeDivider: FlashTokens.Color.Stroke.divider
        case .strokeControl: FlashTokens.Color.Stroke.control
        case .strokeOverlay: FlashTokens.Color.Stroke.overlay
        case .strokeFocus: FlashTokens.Color.Stroke.focus
        case .textPrimary: FlashTokens.Color.Text.primary
        case .textSecondary: FlashTokens.Color.Text.secondary
        case .textTertiary: FlashTokens.Color.Text.tertiary
        case .textOnSelection: FlashTokens.Color.Text.onSelection
        case .textOnSelectionSecondary: FlashTokens.Color.Text.onSelectionSecondary
        case .textOnControl: FlashTokens.Color.Text.onControl
        case .textOnControlSecondary: FlashTokens.Color.Text.onControlSecondary
        case .textDisabled: FlashTokens.Color.Text.disabled
        case .statusDanger: FlashTokens.Color.Status.danger
        case .statusSuccess: FlashTokens.Color.Status.success
        case .statusWarning: FlashTokens.Color.Status.warning
        }
    }
}
