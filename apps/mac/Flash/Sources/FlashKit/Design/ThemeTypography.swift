import AppKit
import SwiftUI

/// Type from the tokens: the system font (the Mac's `font.family.ui` is "system", never a name)
/// at a token size and weight.
@MainActor
public enum FlashFont {
    public static let search = font(FlashTokens.Font.Size.search, FlashTokens.Font.Weight.regular)
    /// Row titles: medium (`14px`), matched letters in semibold (`600`).
    public static let title = font(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.medium)
    public static let titleMatch = font(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.match)
    public static let body = font(FlashTokens.Font.Size.body, FlashTokens.Font.Weight.regular)
    public static let subtitle = font(FlashTokens.Font.Size.sectionHeader, FlashTokens.Font.Weight.regular)
    public static let badge = font(FlashTokens.Font.Size.keycap, FlashTokens.Font.Weight.medium)
    public static let actionItem = font(FlashTokens.Font.Size.footer, FlashTokens.Font.Weight.medium)
    public static let actionHeader = font(FlashTokens.Font.Size.sectionHeader, FlashTokens.Font.Weight.medium)
    public static let footer = font(FlashTokens.Font.Size.sectionHeader, FlashTokens.Font.Weight.regular)
    public static let footerMedium = font(FlashTokens.Font.Size.sectionHeader, FlashTokens.Font.Weight.medium)
    public static let sectionHeader = font(FlashTokens.Font.Size.keycap, FlashTokens.Font.Weight.medium)
    public static let sectionHeaderKerning: CGFloat = 0.7
    public static let keycap = NSFont.monospacedSystemFont(
        ofSize: CGFloat(FlashTokens.Font.Size.keycap),
        weight: nsWeight(FlashTokens.Font.Weight.medium))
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

/// SwiftUI fonts at token sizes and weights.
public enum FlashTextStyle {
    public static let pageTitle = make(FlashTokens.Font.Size.settingsTitle, FlashTokens.Font.Weight.medium)
    public static let onboardingHero = make(28, FlashTokens.Font.Weight.match)
    public static let onboardingTitle = make(24, FlashTokens.Font.Weight.match)
    public static let onboardingBody = make(14, FlashTokens.Font.Weight.regular)
    public static let onboardingCardTitle = make(14, FlashTokens.Font.Weight.medium)
    public static let onboardingCardTitleLarge = make(16, FlashTokens.Font.Weight.medium)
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

    // Private so the rest of the app can reach a font only through a named role.
    private static func make(_ size: Double, _ weight: Int) -> Font {
        .system(size: CGFloat(size), weight: FlashFont.swiftUIWeight(weight))
    }
}
