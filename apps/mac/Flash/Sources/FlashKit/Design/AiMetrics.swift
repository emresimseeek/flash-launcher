import AppKit
import CoreGraphics
import Foundation
import SwiftUI

/// Sizes, animations, and Liquid Glass colors of the Quick AI and AI Chat windows, sourced from
/// generated `FlashTokens.Ai.*` and semantic theme tokens.
public enum AiMetrics {
    public static let quickWidth: CGFloat = 700
    public static let quickHeight: CGFloat = 540
    public static let quickMinWidth: CGFloat = 540
    public static let quickMinHeight: CGFloat = 380
    public static let chatWidth: CGFloat = 920
    public static let chatHeight: CGFloat = 680
    public static let chatMinWidth: CGFloat = 680
    public static let chatMinHeight: CGFloat = 460

    public static let sidebarWidth = CGFloat(FlashTokens.Ai.sidebarWidth)
    public static let contentMaxWidth = CGFloat(FlashTokens.Ai.contentMaxWidth)
    public static let bubbleMaxWidth = CGFloat(FlashTokens.Ai.bubbleMaxWidth)
    public static let bubbleRadius = CGFloat(FlashTokens.Ai.bubbleRadius)
    public static let composerRadius = CGFloat(FlashTokens.Ai.composerRadius)
    public static let codeCardRadius = CGFloat(FlashTokens.Ai.codeCardRadius)
    public static let codeHeaderHeight = CGFloat(FlashTokens.Ai.codeHeaderHeight)
    public static let avatarSize = CGFloat(FlashTokens.Ai.avatarSize)
    public static let actionCircleSize = CGFloat(FlashTokens.Ai.actionCircleSize)
    public static let pulseDotSize = CGFloat(FlashTokens.Ai.pulseDotSize)
    public static let starterCardRadius = CGFloat(FlashTokens.Ai.starterCardRadius)

    public static let toolbarHeight = NotesMetrics.toolbarHeight
    public static let footerHeight: CGFloat = 42
    public static let spaceExtraSmall = NotesMetrics.spaceExtraSmall
    public static let spaceSmall = NotesMetrics.spaceSmall
    public static let spaceMedium = NotesMetrics.spaceMedium
    public static let spaceLarge = NotesMetrics.spaceLarge
    public static let controlRadius = NotesMetrics.controlRadius
    public static let pillRadius = NotesMetrics.pillRadius
    public static let pillHeight = NotesMetrics.pillHeight
    public static let pillPadH = NotesMetrics.pillPadH
    public static let dividerWidth = NotesMetrics.dividerWidth
    public static let statusDotSize = NotesMetrics.statusDotSize
    public static let quoteBarWidth = PageMetrics.quoteBarWidth
    public static let searchFieldHeight = NotesMetrics.searchFieldHeight

    public static let promptMinLines = 1
    public static let promptMaxLines = 6
    public static let composerMaxLines = 8
    public static let singleLine = 1
    public static let rowTitleLines = 1
    public static let bubbleInset: CGFloat = 64
    public static let sidebarRowHeight: CGFloat = 42
    public static let sidebarRowActionSize: CGFloat = 22
    public static let heroIconSize: CGFloat = 44
    public static let heroIconRadius: CGFloat = 12
    public static let starterColumnsCount = 2
    public static let starterMaxWidth: CGFloat = 520
    public static let starterCardPadH: CGFloat = 14
    public static let starterCardPadV: CGFloat = 12
    public static let microPillPadH: CGFloat = 7
    public static let microPillPadV: CGFloat = 2
    public static let microPillRadius: CGFloat = 6
    public static let composerPadH: CGFloat = 14
    public static let composerPadV: CGFloat = 10
    public static let composerShadowRadius: CGFloat = 14
    public static let composerShadowY: CGFloat = 4
    public static let quickTopClearance: CGFloat = 32
    public static let historyMaxHeight: CGFloat = 180
    public static let commandsMaxHeight: CGFloat = 260
    public static let settingsEditorHeight: CGFloat = 88
    public static let settingsPromptHeight: CGFloat = 72
    public static let hidden: Double = 0
    public static let visible: Double = 1
    public static let chipFadeWidth: CGFloat = 24
    public static let chipFadeTrailingInset: CGFloat = 18

    /// Horizontal mask that keeps leading chips crisp while fading overflowing chips smoothly
    /// along the trailing edge instead of hard-clipping mid-word.
    public static var chipTrailingFadeMask: some View {
        HStack(spacing: 0) {
            Rectangle().fill(Color.black)
            LinearGradient(
                colors: [Color.black, Color.black.opacity(0)],
                startPoint: .leading,
                endPoint: .trailing
            )
            .frame(width: chipFadeWidth)
        }
    }

    public static let pulseDotCount = 3
    public static let pulseSpeed: Double = 4.6
    public static let pulsePhaseStep: Double = 0.75
    public static let pulseOpacityLow: Double = 0.25
    public static let pulseOpacityHigh: Double = 0.95
    public static let pulseScaleLow: CGFloat = 0.78
    public static let pulseScaleHigh: CGFloat = 1.08
    public static let copyResetDelay: Duration = .milliseconds(1500)

    /// A captured screen is scaled to fit this many pixels on its long side before it is encoded,
    /// which keeps the JSON payload small while the text on screen stays legible to vision models.
    public static let screenMaxPixels = 1600
    /// Quick Fix waits this long for the app to take focus back before it pastes.
    public static let pasteDelay: Duration = .milliseconds(120)

    public static let codeLanguageFont = Font.system(size: 11, weight: .medium, design: .monospaced)
    public static let microPillFont = Font.system(size: 10.5, weight: .medium)
    public static let keycapFont = Font.system(size: 10, weight: .medium, design: .monospaced)

    // MARK: Liquid Glass Surfaces

    @MainActor
    public static func composerGlassFill(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        let base = FlashColor.cgColor(FlashColor.bgElevated, for: view)
        return base.copy(alpha: isDark ? 0.80 : 0.92) ?? base
    }

    public static func composerBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.14)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.85)
    }

    public static func composerShadow(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.shadow.swiftUIColor(dark: dark, opacity: dark ? 0.34 : 0.10)
    }

    @MainActor
    public static func userBubbleFill(dark: Bool) -> Color {
        FlashStyle.accentFill.opacity(dark ? 0.16 : 0.11)
    }

    @MainActor
    public static func userBubbleBorder(dark: Bool) -> Color {
        FlashStyle.accentFill.opacity(dark ? 0.32 : 0.26)
    }

    public static func codeCardFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Fill.code.swiftUIColor(dark: true)
            : FlashTokens.Color.Fill.code.swiftUIColor(dark: false)
    }

    public static func codeHeaderFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.04)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.55)
    }

    public static func starterCardFill(hovered: Bool, dark: Bool) -> Color {
        if dark {
            return FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: hovered ? 0.09 : 0.05)
        }
        return FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: hovered ? 0.95 : 0.78)
    }

    public static func starterCardBorder(hovered: Bool, dark: Bool) -> Color {
        if dark {
            return FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: hovered ? 0.20 : 0.10)
        }
        return FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: hovered ? 0.95 : 0.65)
    }

    @MainActor
    public static func chipFill(active: Bool, dark: Bool) -> Color {
        if active {
            return FlashStyle.accentFill.opacity(dark ? 0.20 : 0.14)
        }
        return dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.06)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.75)
    }

    @MainActor
    public static func chipBorder(active: Bool, dark: Bool) -> Color {
        if active {
            return FlashStyle.accentFill.opacity(dark ? 0.45 : 0.38)
        }
        return dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.10)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.60)
    }

    @MainActor
    public static func avatarFill(dark: Bool) -> Color {
        FlashStyle.accentFill.opacity(dark ? 0.18 : 0.14)
    }

    public static func quietSurfaceFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.06)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.72)
    }
}
