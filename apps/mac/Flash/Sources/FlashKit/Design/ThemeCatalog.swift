import AppKit
import SwiftUI
import Synchronization

/// Curated look stored under `[ui] theme`, picked in Settings > General > Appearance.
/// `Flash Dark` is the default; `Flash Classic` keeps Flash's original Space Black look.
public enum FlashThemeMode: String, CaseIterable, Sendable, Equatable {
    case `default` = "default"
    case flashClassic = "flash_classic"
    case midnight = "midnight"
    case sunset = "sunset"
    case light = "light"

    public var displayName: String {
        switch self {
        case .default: "Flash Dark"
        case .flashClassic: "Flash Classic"
        case .midnight: "Midnight"
        case .sunset: "Sunset"
        case .light: "Flash Light"
        }
    }

    /// The themes the picker lists under "Dark Themes" and "Light Themes".
    public static let darkThemes: [FlashThemeMode] = [.default, .flashClassic, .midnight, .sunset]
    public static let lightThemes: [FlashThemeMode] = [.light]

    /// Every theme has a fixed polarity, so the system appearance never mixes palettes.
    public var forcedAppearanceName: NSAppearance.Name? {
        self == .light ? .aqua : .darkAqua
    }

    public var isLightTheme: Bool { self == .light }

    /// Whether this theme draws dark colours; the system appearance no longer decides.
    public func isDark(appearanceIsDark: Bool) -> Bool {
        !isLightTheme
    }

    /// Unknown and retired values (`nord`, `warm_paper`, `high_contrast`) fall back to the default.
    public static func resolve(_ value: String?) -> FlashThemeMode {
        guard let value, let parsed = FlashThemeMode(rawValue: value) else { return .default }
        return parsed
    }

    var palette: ThemePalette? {
        switch self {
        case .default: nil
        case .flashClassic: .flashClassic
        case .midnight: .midnight
        case .sunset: .sunset
        case .light: .flashLight
        }
    }

    var previewBackground: FlashThemedColor {
        palette?.token(for: .bgWindow) ?? FlashTokens.Color.Bg.window
    }

    var previewCard: FlashThemedColor {
        palette?.token(for: .bgCard) ?? FlashTokens.Color.Bg.card
    }

    var previewStroke: FlashThemedColor {
        palette?.token(for: .strokeControl) ?? FlashTokens.Color.Stroke.control
    }

    var previewAccent: FlashThemedColor {
        palette?.token(for: .accentFill) ?? FlashTokens.Color.Accent.fill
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
    public static let cellRadius: CGFloat = CGFloat(FlashTokens.Emoji.cellRadius)
    public static let pillBarHeight: CGFloat = CGFloat(FlashTokens.Emoji.pillBarHeight)
    public static let previewBarHeight: CGFloat = CGFloat(FlashTokens.Emoji.previewBarHeight)
    public static let previewBadgeSize: CGFloat = CGFloat(FlashTokens.Emoji.previewBadgeSize)
    public static let previewBadgeRadius: CGFloat = CGFloat(FlashTokens.Emoji.pillRadius)
    public static let glyphFont: Font = .system(size: 30)
    public static let previewGlyphFont: Font = .system(size: CGFloat(FlashTokens.Emoji.previewGlyphSize))
    public static let selectionBorderWidth: CGFloat = CGFloat(FlashTokens.Emoji.selectionBorderWidth)
    public static let defaultColumns: Int = Int(FlashTokens.Emoji.columns)
    public static let storePillHeight: CGFloat = CGFloat(FlashTokens.Emoji.pillHeight)
    public static let storePillPadH: CGFloat = CGFloat(FlashTokens.Emoji.pillPadH)
    public static let storePillRadius: CGFloat = CGFloat(FlashTokens.Emoji.pillRadius)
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

/// Semantic color role resolved through `FlashThemeStore` for the active theme and accent.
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

/// Holds the active theme, accent and window size, and resolves semantic colours through them.
@MainActor
@Observable
public final class FlashThemeStore {
    public static let shared = FlashThemeStore()

    /// What off-main colour resolution needs: the dynamic `NSColor`s and the token accessors in
    /// `Theme.swift` read it while drawing, so it lives behind a lock rather than on the main actor.
    struct ActivePalette: Sendable {
        var theme: FlashThemeMode = .default
        var accent: FlashAccentChoice = .default
        var custom: CustomThemePalette? = nil
        var customRevision: UInt64 = 0
        /// Base role token (keyed by its light/dark pair) to the active theme's token. Empty for the
        /// default theme and accent, so the common path is one lock and one failed lookup.
        var remap: [UInt64: FlashThemedColor] = [:]

        var isDark: Bool {
            custom?.isDark ?? !theme.isLightTheme
        }
    }

    nonisolated private static let activePalette = Mutex<ActivePalette>(ActivePalette())

    public private(set) var theme: FlashThemeMode = .default
    public private(set) var accent: FlashAccentChoice = .default
    public private(set) var windowSize: FlashLauncherSize = .default
    public private(set) var appearanceSetting: String = "dark"
    public private(set) var customPalette: CustomThemePalette?
    public private(set) var customRevision: UInt64 = 0
    public private(set) var revision: UInt64 = 0
    private var styleColors: [FlashColorRole: Color] = [:]
    private var swatchColors: [FlashAccentChoice: Color] = [:]
    private var previewBgColors: [FlashThemeMode: Color] = [:]
    private var previewCardColors: [FlashThemeMode: Color] = [:]
    private var previewStrokeColors: [FlashThemeMode: Color] = [:]
    private var previewAccentColors: [FlashThemeMode: Color] = [:]

    public init() {
        rebuildStyleColors()
    }

    /// True for every dark built-in theme or any custom theme with dark appearance.
    public var isDarkTheme: Bool { customPalette?.isDark ?? !theme.isLightTheme }

    /// The SwiftUI colour scheme matching the active theme.
    public var colorScheme: ColorScheme { isDarkTheme ? .dark : .light }

    /// Changes when the theme, accent, or custom `.flashtheme` palette changes; SwiftUI roots use
    /// it as an identity so every colour read straight from a token is read again.
    public var paletteID: String {
        if let custom = customPalette {
            return "\(theme.rawValue).\(accent.rawValue).custom.\(custom.id).\(customRevision)"
        }
        return "\(theme.rawValue).\(accent.rawValue)"
    }

    /// Updates the active UI preferences; `appearance` is kept for the probe line only, since each
    /// theme fixes its own polarity.
    public func apply(
        appearance: String? = nil,
        theme: String? = nil,
        accent: String? = nil,
        windowSize: String? = nil
    ) {
        let previous = (self.theme, self.accent)
        if let appearance { appearanceSetting = appearance }
        if let theme { self.theme = FlashThemeMode.resolve(theme) }
        if let accent { self.accent = FlashAccentChoice.resolve(accent) }
        if let windowSize { self.windowSize = FlashLauncherSize.resolve(windowSize) }
        if previous != (self.theme, self.accent) || styleColors.isEmpty {
            publishPalette()
            rebuildStyleColors()
        }
        revision &+= 1
    }

    /// Applies or clears an active custom `.flashtheme` (or live preview) palette across every window.
    public func applyCustomPalette(_ palette: CustomThemePalette?) {
        guard customPalette != palette else { return }
        customPalette = palette
        customRevision &+= 1
        publishPalette()
        rebuildStyleColors()
        revision &+= 1
    }

    public func resetToDefaults() {
        appearanceSetting = "dark"
        theme = .default
        accent = .default
        windowSize = .default
        customPalette = nil
        customRevision = 0
        publishPalette()
        rebuildStyleColors()
        revision &+= 1
    }

    /// The appearance every Flash window takes under the active theme.
    public var preferredNSAppearance: NSAppearance? {
        let name: NSAppearance.Name? =
            if let custom = customPalette {
                custom.isDark ? .darkAqua : .aqua
            } else {
                theme.forcedAppearanceName
            }
        return name.flatMap { NSAppearance(named: $0) }
    }

    private func publishPalette() {
        let next = ActivePalette(
            theme: theme,
            accent: accent,
            custom: customPalette,
            customRevision: customRevision,
            remap: Self.buildRemap(theme: theme, accent: accent, custom: customPalette))
        Self.activePalette.withLock { $0 = next }
    }

    nonisolated private static func buildRemap(
        theme: FlashThemeMode,
        accent: FlashAccentChoice,
        custom: CustomThemePalette?
    ) -> [UInt64: FlashThemedColor] {
        guard custom != nil || theme != .default || accent != .default else { return [:] }
        var map: [UInt64: FlashThemedColor] = [:]
        for role in FlashColorRole.allCases {
            let base = defaultSurfaceToken(for: role)
            let target = themedColor(for: role, theme: theme, accent: accent, custom: custom)
            // Roles that share a base pair (text.primary / onSelection / onControl, accent.fill /
            // stroke.focus) resolve to the same colour in every palette; the first one wins.
            if target != base, map[base.pairKey] == nil {
                map[base.pairKey] = target
            }
        }
        return map
    }

    /// The active theme's replacement for a base role token, or `token` itself. Used by the token
    /// accessors in `Theme.swift`, so helpers that read `FlashTokens.Color.*` follow the theme.
    nonisolated static func themed(_ token: FlashThemedColor) -> (token: FlashThemedColor, isDark: Bool) {
        activePalette.withLock { palette in
            (palette.remap[token.pairKey] ?? token, palette.isDark)
        }
    }

    /// Whether the active theme draws dark colours; readable off the main actor.
    nonisolated public static var activeIsDark: Bool {
        activePalette.withLock { $0.isDark }
    }

    /// Custom glass surface opacity when a `.flashtheme` is active, or `nil` for built-in defaults.
    nonisolated public static var activeGlassOpacity: CGFloat? {
        activePalette.withLock { $0.custom.map { CGFloat($0.glassOpacity) } }
    }

    /// Custom glass tint alpha when a `.flashtheme` is active, or `nil` for built-in defaults.
    nonisolated public static var activeGlassTintAlpha: CGFloat? {
        activePalette.withLock { $0.custom.map { CGFloat($0.glassTintAlpha) } }
    }

    private func rebuildStyleColors() {
        let dark = isDarkTheme
        func color(_ pair: FlashThemedColor) -> Color {
            FlashThemedColor.swiftUIColor(dark ? pair.dark : pair.light)
        }
        var next: [FlashColorRole: Color] = [:]
        next.reserveCapacity(FlashColorRole.allCases.count)
        for role in FlashColorRole.allCases {
            next[role] = color(Self.themedColor(for: role, theme: theme, accent: accent, custom: customPalette))
        }
        styleColors = next

        var swatches: [FlashAccentChoice: Color] = [:]
        swatches.reserveCapacity(FlashAccentChoice.allCases.count)
        for choice in FlashAccentChoice.allCases {
            let token = choice == .default ? theme.previewAccent : choice.fillToken
            swatches[choice] = color(token)
        }
        swatchColors = swatches

        var bgs: [FlashThemeMode: Color] = [:]
        var cards: [FlashThemeMode: Color] = [:]
        var strokes: [FlashThemeMode: Color] = [:]
        var accents: [FlashThemeMode: Color] = [:]
        for mode in FlashThemeMode.allCases {
            let modeDark = !mode.isLightTheme
            func modeColor(_ pair: FlashThemedColor) -> Color {
                FlashThemedColor.swiftUIColor(modeDark ? pair.dark : pair.light)
            }
            bgs[mode] = modeColor(mode.previewBackground)
            cards[mode] = modeColor(mode.previewCard)
            strokes[mode] = modeColor(mode.previewStroke)
            accents[mode] = modeColor(mode.previewAccent)
        }
        previewBgColors = bgs
        previewCardColors = cards
        previewStrokeColors = strokes
        previewAccentColors = accents
    }

    /// Cached per-revision SwiftUI `Color` for `role`.
    public func styleColor(for role: FlashColorRole) -> Color {
        _ = revision
        if let cached = styleColors[role] {
            return cached
        }
        let pair = themedColor(for: role)
        return FlashThemedColor.swiftUIColor(isDarkTheme ? pair.dark : pair.light)
    }

    /// Accent swatch colour; `Default` shows the active theme's own accent.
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

    /// The theme's own accent, for the swatch dot in the theme picker.
    public func previewAccent(for mode: FlashThemeMode) -> Color {
        _ = revision
        return previewAccentColors[mode] ?? FlashThemedColor.swiftUIColor(mode.previewAccent.dark)
    }

    func themedColor(for role: FlashColorRole) -> FlashThemedColor {
        Self.themedColor(for: role, theme: theme, accent: accent, custom: customPalette)
    }

    public func resolveNSColor(_ role: FlashColorRole, appearance: NSAppearance? = nil) -> NSColor {
        let pair = Self.themedColor(for: role, theme: theme, accent: accent, custom: customPalette)
        return FlashThemedColor.srgb(isDarkTheme ? pair.dark : pair.light)
    }

    nonisolated public static func dynamicNSColor(for role: FlashColorRole) -> NSColor {
        NSColor(name: nil) { _ in
            let (theme, accent, custom, isDark) = activePalette.withLock {
                ($0.theme, $0.accent, $0.custom, $0.isDark)
            }
            let pair = themedColor(for: role, theme: theme, accent: accent, custom: custom)
            return FlashThemedColor.srgb(isDark ? pair.dark : pair.light)
        }
    }

    /// An active custom `.flashtheme` wins; else a non-default accent choice; else the theme's palette, then base tokens.
    nonisolated static func themedColor(
        for role: FlashColorRole,
        theme: FlashThemeMode,
        accent: FlashAccentChoice,
        custom: CustomThemePalette? = nil
    ) -> FlashThemedColor {
        if let customToken = custom?.token(for: role) {
            return customToken
        }
        if accent != .default, let accentPair = accentToken(for: role, accent: accent) {
            return accentPair
        }
        if let themed = theme.palette?.token(for: role) {
            return themed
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

    nonisolated static func defaultSurfaceToken(for role: FlashColorRole) -> FlashThemedColor {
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
