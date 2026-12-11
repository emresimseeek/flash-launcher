import AppKit
import SwiftUI

/// Type from the tokens: the system font (the Mac's `font.family.ui` is "system", never a name)
/// at a token size and weight.
@MainActor
public enum FlashFont {
    public static let search = font(FlashTokens.Font.Size.search, FlashTokens.Font.Weight.regular)
    /// Raycast v2 row titles: a light, crisp `14.5 pt` regular; only matched letters step up to
    /// semibold (`600`), so a resting list never reads as a wall of bold titles.
    public static let title = font(RaycastType.rowSize, FlashTokens.Font.Weight.regular)
    public static let titleMatch = font(RaycastType.rowSize, FlashTokens.Font.Weight.match)
    public static let body = font(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.regular)
    /// The muted subtitle right after a row title, at the title's own size (Raycast v2).
    public static let subtitle = font(RaycastType.rowSize, FlashTokens.Font.Weight.regular)
    /// The quiet `Command` / `Application` kind label in a row's right column.
    public static let kindLabel = font(RaycastType.rowSize, FlashTokens.Font.Weight.regular)
    public static let badge = font(FlashTokens.Font.Size.keycap, FlashTokens.Font.Weight.medium)
    public static let actionItem = font(FlashTokens.Font.Size.footer, FlashTokens.Font.Weight.regular)
    public static let actionHeader = font(FlashTokens.Font.Size.sectionHeader, FlashTokens.Font.Weight.medium)
    public static let footer = font(FlashTokens.Font.Size.sectionHeader, FlashTokens.Font.Weight.regular)
    public static let footerMedium = font(FlashTokens.Font.Size.sectionHeader, FlashTokens.Font.Weight.medium)
    /// The launcher's search-row scope hint and the floating capsule's labels (`Actions`).
    public static let launcherHint = font(FlashTokens.Font.Size.footer, FlashTokens.Font.Weight.regular)
    /// The capsule's primary action (`Open Command`).
    public static let launcherAction = font(FlashTokens.Font.Size.footer, FlashTokens.Font.Weight.medium)
    /// Title Case section headers (`Suggestions`, `Commands`): small, medium, never tracked caps.
    public static let sectionHeader = font(RaycastType.sectionSize, FlashTokens.Font.Weight.medium)
    public static let sectionHeaderKerning: CGFloat = 0
    /// Footer and popover keycap glyphs (`↵`, `⌘`, `K`) in the system face, like Raycast's.
    public static let keycap = font(FlashTokens.Font.Size.keycap, FlashTokens.Font.Weight.medium)
    /// Monospaced preview body for code, paths, and structured data inside Clipboard History.
    public static let clipboardPreview = NSFont.monospacedSystemFont(
        ofSize: CGFloat(FlashTokens.Font.Size.sectionHeader),
        weight: nsWeight(FlashTokens.Font.Weight.regular))
    /// Proportional prose preview body for plain text and URLs inside Clipboard History.
    public static let clipboardProsePreview = font(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.regular)
    /// Uppercase micro-header for the Clipboard History inspector metadata table.
    public static let clipboardInfoHeader = NSFont.systemFont(ofSize: 10, weight: .semibold)
    /// Tabular metadata values inside the Clipboard History inspector.
    public static let clipboardInfoValue = NSFont.monospacedDigitSystemFont(
        ofSize: CGFloat(FlashTokens.Font.Size.keycap),
        weight: nsWeight(FlashTokens.Font.Weight.medium))
    /// Compact two-line row title & subtitle inside the Clipboard History split-pane left list.
    public static let clipboardStackedTitle = font(FlashTokens.Font.Size.footer, FlashTokens.Font.Weight.medium)
    public static let clipboardStackedTitleMatch = font(FlashTokens.Font.Size.footer, FlashTokens.Font.Weight.match)
    public static let clipboardStackedSubtitle = font(FlashTokens.Font.Size.keycap, FlashTokens.Font.Weight.regular)
    /// Monospaced system font for shell output lines, using fixed advance for column alignment.
    public static let output: NSFont = {
        let base = NSFont.monospacedSystemFont(
            ofSize: CGFloat(FlashTokens.Font.Size.output),
            weight: nsWeight(FlashTokens.Font.Weight.regular))
        let fixed = base.fontDescriptor.addingAttributes([
            .fixedAdvance: base.maximumAdvancement.width
        ])
        return NSFont(descriptor: fixed, size: base.pointSize) ?? base
    }()

    public static let heading1 = font(FlashTokens.Font.Size.heading1, FlashTokens.Font.Weight.match)
    public static let heading2 = font(FlashTokens.Font.Size.heading2, FlashTokens.Font.Weight.match)
    public static let heading3 = font(FlashTokens.Font.Size.heading3, FlashTokens.Font.Weight.match)
    public static let headingSub = font(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.match)
    public static let bodyBold = font(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.match)
    public static let bodyItalic: NSFont = {
        let base = font(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.regular)
        return NSFontManager.shared.convert(base, toHaveTrait: .italicFontMask)
    }()
    public static let bodyBoldItalic: NSFont = {
        let base = font(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.match)
        return NSFontManager.shared.convert(base, toHaveTrait: .italicFontMask)
    }()
    public static let code = NSFont.monospacedSystemFont(
        ofSize: CGFloat(FlashTokens.Font.Size.code),
        weight: nsWeight(FlashTokens.Font.Weight.regular)
    )

    // Private so the rest of the app can reach a font only through a named role.
    private static func font(_ size: Double, _ weight: Int) -> NSFont {
        .systemFont(ofSize: CGFloat(size), weight: nsWeight(weight))
    }

    /// The height one line of `font` needs: its ascender, descender and leading, rounded up so a
    /// label never clips a descender.
    public static func lineHeight(_ font: NSFont) -> CGFloat {
        (font.ascender - font.descender + font.leading).rounded(.up)
    }

    private nonisolated static let nsWeights: [NSFont.Weight] = [
        .ultraLight, .thin, .light, .regular, .medium, .semibold, .bold, .heavy, .black,
    ]

    private nonisolated static let swiftUIWeights: [Font.Weight] = [
        .ultraLight, .thin, .light, .regular, .medium, .semibold, .bold, .heavy, .black,
    ]

    /// Maps the CSS weight scale (100-900) onto the nine system weight steps.
    private nonisolated static func weightStep(_ weight: Int) -> Int {
        switch weight {
        case ..<150: 0
        case ..<250: 1
        case ..<350: 2
        case ..<450: 3
        case ..<550: 4
        case ..<650: 5
        case ..<750: 6
        case ..<850: 7
        default: 8
        }
    }

    /// The token scale (100-900, CSS numbering) on the system's named weights.
    nonisolated static func nsWeight(_ weight: Int) -> NSFont.Weight {
        nsWeights[weightStep(weight)]
    }

    nonisolated static func swiftUIWeight(_ weight: Int) -> Font.Weight {
        swiftUIWeights[weightStep(weight)]
    }
}

/// Raycast v2 Dark type scale for the Mac shells (sizes measured from Raycast's own captures and
/// matched to SF Pro widths).
public enum RaycastType {
    /// Launcher row title, subtitle and kind label.
    public static let rowSize = 14.5
    /// Launcher list section header (`Suggestions`).
    public static let sectionSize = 12.0
    /// Settings body rows, sidebar items and store titles.
    public static let settingsSize = 13.0
    /// Settings row descriptions and store subtitles.
    public static let captionSize = 11.5
    /// Settings sidebar account caption (`Account`).
    public static let microSize = 11.0
}

/// SwiftUI fonts at token sizes and weights.
public enum FlashTextStyle {
    /// Raycast v2 Settings: row title, sidebar item and plain value text.
    public static let settingsRow = make(RaycastType.settingsSize, FlashTokens.Font.Weight.regular)
    /// Raycast v2 Settings: section titles (`Customize Search`) and the sidebar account name.
    public static let settingsSection = make(RaycastType.settingsSize, FlashTokens.Font.Weight.medium)
    /// Raycast v2 Settings: row description under a title.
    public static let settingsCaption = make(RaycastType.captionSize, FlashTokens.Font.Weight.regular)
    /// Raycast v2 Settings: the `Account` caption under the sidebar name.
    public static let settingsMicro = make(RaycastType.microSize, FlashTokens.Font.Weight.regular)
    /// Raycast v2 Settings: the history chevrons in the floating nav capsule.
    public static let settingsNavGlyph = make(RaycastType.settingsSize, FlashTokens.Font.Weight.medium)
    /// Raycast v2 Store list: row title and description share one size, colour sets them apart.
    public static let storeTitle = make(RaycastType.rowSize, FlashTokens.Font.Weight.regular)
    /// Raycast v2 Store list: `All Extensions` header and the category menu.
    public static let storeSection = make(RaycastType.sectionSize, FlashTokens.Font.Weight.medium)
    /// Raycast v2 Store list: the category menu's small chevron.
    public static let storeChevron = make(RaycastType.microSize - 2, FlashTokens.Font.Weight.match)
    public static let pageTitle = make(FlashTokens.Font.Size.settingsTitle, FlashTokens.Font.Weight.medium)
    public static let onboardingHero = make(28, FlashTokens.Font.Weight.match)
    public static let onboardingTitle = make(24, FlashTokens.Font.Weight.match)
    public static let onboardingBody = make(14, FlashTokens.Font.Weight.regular)
    public static let onboardingCardTitle = make(14, FlashTokens.Font.Weight.medium)
    public static let onboardingCardTitleLarge = make(16, FlashTokens.Font.Weight.medium)
    public static let raycastTabIcon = make(17, FlashTokens.Font.Weight.medium)
    public static let onboardingLabel = make(13, FlashTokens.Font.Weight.medium)
    public static let onboardingCaption = make(12, FlashTokens.Font.Weight.regular)
    public static let onboardingCaptionMedium = make(12, FlashTokens.Font.Weight.medium)
    public static let onboardingBadge = make(11, FlashTokens.Font.Weight.medium)
    public static let onboardingKeycapSymbol = make(20, FlashTokens.Font.Weight.medium)
    public static let onboardingKeycapWord = make(16, FlashTokens.Font.Weight.medium)
    public static let onboardingPermGlyph = make(18, FlashTokens.Font.Weight.medium)
    public static let heading = make(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.match)
    public static let cardTitle = make(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.medium)
    public static let subheading = make(FlashTokens.Font.Size.footer, FlashTokens.Font.Weight.medium)
    public static let body = make(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.regular)
    public static let caption = make(FlashTokens.Font.Size.sectionHeader, FlashTokens.Font.Weight.regular)
    public static let captionMedium = make(FlashTokens.Font.Size.sectionHeader, FlashTokens.Font.Weight.medium)
    public static let note = make(FlashTokens.Font.Size.sectionHeader, FlashTokens.Font.Weight.regular)
    public static let sheetTitle = make(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.medium)
    public static let sidebarGlyph = make(FlashTokens.Font.Size.keycap, FlashTokens.Font.Weight.medium)
    /// Monospaced keycap badge label.
    public static let keycap = Font.system(
        size: CGFloat(FlashTokens.Font.Size.keycap),
        weight: FlashFont.swiftUIWeight(FlashTokens.Font.Weight.medium),
        design: .monospaced)
    /// Large tactile keycap glyph for Onboarding hotkey preview.
    public static let keycapLarge = Font.system(
        size: CGFloat(FlashTokens.Font.Size.footer),
        weight: FlashFont.swiftUIWeight(FlashTokens.Font.Weight.medium),
        design: .monospaced)
    /// Snippet keywords: monospaced, so a keyword's every character is easy to tell apart.
    public static let keyword = Font.system(
        size: CGFloat(FlashTokens.Font.Size.body), weight: FlashFont.swiftUIWeight(FlashTokens.Font.Weight.regular),
        design: .monospaced)
    /// Small uppercase or pill badge label.
    public static let badge = make(FlashTokens.Font.Size.keycap, FlashTokens.Font.Weight.medium)
    /// Monospaced code text for source views.
    public static let code = Font.system(
        size: CGFloat(FlashTokens.Font.Size.output), weight: FlashFont.swiftUIWeight(FlashTokens.Font.Weight.regular),
        design: .monospaced)

    /// Clean Keyboard lock overlay icon glyph.
    public static let cleanKeyboardIcon = make(
        FlashTokens.CleanKeyboard.iconSize, FlashTokens.Font.Weight.regular)
    /// Clean Keyboard lock overlay title.
    public static let cleanKeyboardTitle = make(FlashTokens.Font.Size.heading3, FlashTokens.Font.Weight.medium)
    /// Clean Keyboard lock overlay countdown timer (tabular digits).
    public static let cleanKeyboardTimer = Font.system(
        size: CGFloat(FlashTokens.Font.Size.body), weight: FlashFont.swiftUIWeight(FlashTokens.Font.Weight.medium)
    ).monospacedDigit()

    /// Notion Calendar-style window: `December` in the toolbar, its year a step lighter.
    public static let calendarMonth = make(19, FlashTokens.Font.Weight.match)
    public static let calendarYear = make(19, FlashTokens.Font.Weight.regular)
    /// The quiet `W50` beside the month, and the toolbar's `Today` / `Week` words.
    public static let calendarToolbarMuted = make(12.5, FlashTokens.Font.Weight.regular)
    public static let calendarToolbar = make(12.5, FlashTokens.Font.Weight.medium)
    /// `Mon 15` day headers and the today badge's number.
    public static let calendarDayHeader = make(12.5, FlashTokens.Font.Weight.regular)
    public static let calendarDayNumber = make(12.5, FlashTokens.Font.Weight.medium)
    /// Hour gutter labels, the time zone label and the current-time pill.
    public static let calendarGutter = make(10.5, FlashTokens.Font.Weight.regular)
    public static let calendarNowPill = make(10.5, FlashTokens.Font.Weight.medium)
    /// Event cards: a crisp medium title over a lighter time.
    public static let calendarEventTitle = make(11.5, FlashTokens.Font.Weight.medium)
    public static let calendarEventTime = make(10.5, FlashTokens.Font.Weight.regular)
    public static let calendarEventGlyph = make(8.5, FlashTokens.Font.Weight.medium)
    /// Sidebar: mini month header, weekday letters and days, account labels and calendar rows.
    public static let calendarMiniTitle = make(13, FlashTokens.Font.Weight.match)
    public static let calendarMiniWeekday = make(10.5, FlashTokens.Font.Weight.regular)
    public static let calendarMiniDay = make(11.5, FlashTokens.Font.Weight.regular)
    public static let calendarMiniToday = make(11.5, FlashTokens.Font.Weight.match)
    public static let calendarSidebarLabel = make(11.5, FlashTokens.Font.Weight.regular)
    public static let calendarSidebarRow = make(12.5, FlashTokens.Font.Weight.regular)

    // Private so the rest of the app can reach a font only through a named role.
    private static func make(_ size: Double, _ weight: Int) -> Font {
        .system(size: CGFloat(size), weight: FlashFont.swiftUIWeight(weight))
    }
}
