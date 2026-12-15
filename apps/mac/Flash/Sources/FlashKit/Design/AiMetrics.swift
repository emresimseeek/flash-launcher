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
    public static let inlineMaxHeight = CGFloat(FlashTokens.Ai.inlineMaxHeight)
    public static let attachmentThumbSize = CGFloat(FlashTokens.Ai.attachmentThumbSize)
    public static let providerCardRadius = CGFloat(FlashTokens.Ai.providerCardRadius)
    public static let providerIconSize = CGFloat(FlashTokens.Ai.providerIconSize)
    public static let providerCardPad = CGFloat(FlashTokens.Ai.providerCardPad)
    public static let selectionPaletteWidth = CGFloat(FlashTokens.Ai.selectionPaletteWidth)
    public static let selectionPaletteMaxHeight = CGFloat(FlashTokens.Ai.selectionPaletteMaxHeight)
    public static let toolPillRadius = CGFloat(FlashTokens.Ai.toolPillRadius)
    public static let tableCellPadH = CGFloat(FlashTokens.Ai.tableCellPadH)
    public static let tableCellPadV = CGFloat(FlashTokens.Ai.tableCellPadV)
    public static let presetSheetWidth = CGFloat(FlashTokens.Ai.presetSheetWidth)
    public static let providerIconRadius: CGFloat = 8
    public static let settingsDisabledOpacity: Double = 0.55
    public static let presetLines = 2
    public static let presetPromptMinLines = 4
    public static let presetPromptMaxLines = 10
    public static let personalizationMinLines = 3
    public static let personalizationMaxLines = 7
    public static let presetSlugWidth: CGFloat = 140
    public static let presetTempWidth: CGFloat = 110
    public static let customModelFieldWidth: CGFloat = 220
    public static let debounceNanoseconds: UInt64 = 550_000_000

    // Inline Quick AI, Selection Palette, Markdown Table, Composer & Chat metrics
    public static let inlineHeaderHeight: CGFloat = 38
    public static let inlineFooterHeight: CGFloat = 40
    public static let inlineFollowUpHeight: CGFloat = 34
    public static let inlineReplyMinHeight: CGFloat = 96
    public static let inlineChipGap: CGFloat = 5
    public static let selectionPaletteMinHeight: CGFloat = 320
    public static let selectionPreviewLines = 2
    public static let selectionPresetRowHeight: CGFloat = 34
    public static let selectionResultMaxHeight: CGFloat = 210
    public static let selectionListMaxHeight: CGFloat = 220
    public static let selectionKeyBadgeWidth: CGFloat = 18
    public static let tableBorderRadius: CGFloat = 8
    public static let tableMinColumnWidth: CGFloat = 88
    public static let tableMaxColumnWidth: CGFloat = 260
    public static let listIndentStep: CGFloat = 16
    public static let listMarkerMinWidth: CGFloat = 18
    public static let hrVerticalPad: CGFloat = 6
    public static let composerPopoverMaxHeight: CGFloat = 210
    public static let composerPopoverWidth: CGFloat = 280
    public static let composerThumbRadius: CGFloat = 8
    public static let composerRemoveBadgeSize: CGFloat = 16
    public static let composerMaxImagePixels = 1600
    public static let composerMaxAttachments = 6
    public static let hoverBarSpacing: CGFloat = 4
    public static let scrollJumpBottomPad: CGFloat = 12
    public static let toolDrawerMaxHeight: CGFloat = 160
    public static let toolPillPadH: CGFloat = 10
    public static let toolPillPadV: CGFloat = 5
    public static let mcpPopoverWidth: CGFloat = 250
    public static let mcpPopoverMaxHeight: CGFloat = 220
    public static let chatEditMinLines = 2
    public static let chatEditMaxLines = 6
    public static let recentNotesLimit = 8
    public static let recentLanguagesLimit = 3
    public static let quickStarterColumns = 2
    public static let selectionPromptMinLines = 1
    public static let selectionPromptMaxLines = 3
    public static let paletteAnchorOffsetY: CGFloat = 12
    public static let paletteScreenMargin: CGFloat = 16
    public static let dimmedOpacity: Double = 0.50
    public static let subtleOpacity: Double = 0.72
    public static let halfDivisor: CGFloat = 2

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
    public static let sidebarRowHeight: CGFloat = 36
    public static let sidebarRowActionSize: CGFloat = 22
    public static let heroIconSize: CGFloat = 44
    public static let heroIconRadius: CGFloat = 12
    public static let heroGlowRadius: CGFloat = 16
    public static let heroGlowY: CGFloat = 4
    public static let starterIconSize: CGFloat = 26
    public static let starterIconRadius: CGFloat = 7
    public static let activeBarWidth: CGFloat = 3
    public static let activeBarHeight: CGFloat = 16
    public static let starterColumnsCount = 2
    public static let starterMaxWidth: CGFloat = 480
    public static let starterCardPadH: CGFloat = 12
    public static let starterCardPadV: CGFloat = 10
    public static let microPillPadH: CGFloat = 8
    public static let microPillPadV: CGFloat = 3
    public static let microPillRadius: CGFloat = 6
    public static let composerPadH: CGFloat = 14
    public static let composerPadV: CGFloat = 12
    public static let composerInputMinHeight: CGFloat = 26
    public static let composerShadowRadius: CGFloat = 18
    public static let composerShadowY: CGFloat = 6
    public static let emptyStateTopPad: CGFloat = 72
    public static let bubblePadH: CGFloat = 14
    public static let bubblePadV: CGFloat = 9
    public static let messageSpacing: CGFloat = 22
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

    @MainActor
    public static func composerSurfaceFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Bg.card.swiftUIColor(dark: true)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false)
    }

    public static func sidebarSurfaceFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Bg.sidebar.swiftUIColor(dark: true)
            : FlashTokens.Color.Bg.sidebar.swiftUIColor(dark: false)
    }

    @MainActor
    public static func composerBorder(focused: Bool = false, dark: Bool) -> Color {
        if focused {
            return dark
                ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.26)
                : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 1.0)
        }
        return dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.13)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.85)
    }

    public static func composerShadow(dark: Bool) -> Color {
        FlashTokens.Color.Chrome.shadow.swiftUIColor(dark: dark, opacity: dark ? 0.40 : 0.08)
    }

    /// Calm, high-contrast elevated graphite user message bubble (hugs text cleanly, zero eye strain).
    @MainActor
    public static func userBubbleFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.10)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.92)
    }

    @MainActor
    public static func userBubbleBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.15)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.72)
    }

    @MainActor
    public static func accentBadgeFill(dark: Bool) -> Color {
        FlashStyle.accentFill.opacity(dark ? 0.14 : 0.10)
    }

    @MainActor
    public static func accentBadgeBorder(dark: Bool) -> Color {
        FlashStyle.accentFill.opacity(dark ? 0.30 : 0.24)
    }

    @MainActor
    public static func selectedThreadFill(dark: Bool) -> Color {
        FlashStyle.settingsSidebarSelection(dark: dark)
    }

    @MainActor
    public static func sendButtonIdleFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.09)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.80)
    }

    public static let jewelRimBorder: Color = FlashTokens.Color.Chrome.highlight.swiftUIColor(
        dark: true, opacity: 0.24)

    @MainActor
    public static func heroGlowColor(dark: Bool) -> Color {
        FlashTokens.Color.Ai.heroGlow.swiftUIColor(dark: dark, opacity: dark ? 0.24 : 0.16)
    }

    @MainActor
    public static func neutralBadgeFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.07)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.80)
    }

    @MainActor
    public static func neutralBadgeBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.12)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.70)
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

    @MainActor
    public static func starterCardFill(hovered: Bool, dark: Bool) -> Color {
        if hovered {
            return FlashStyle.accentFill.opacity(dark ? 0.12 : 0.08)
        }
        if dark {
            return FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.05)
        }
        return FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.82)
    }

    @MainActor
    public static func starterCardBorder(hovered: Bool, dark: Bool) -> Color {
        if hovered {
            return FlashStyle.accentFill.opacity(dark ? 0.42 : 0.36)
        }
        if dark {
            return FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.11)
        }
        return FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.65)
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
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.07)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.85)
    }

    public static func quietSurfaceFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.06)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.72)
    }

    // MARK: Code Syntax Highlighting Palette (Dark & Light)

    public static func syntaxKeyword(dark: Bool) -> Color {
        FlashTokens.Color.Code.keyword.swiftUIColor(dark: dark)
    }

    public static func syntaxType(dark: Bool) -> Color {
        FlashTokens.Color.Code.typeName.swiftUIColor(dark: dark)
    }

    public static func syntaxString(dark: Bool) -> Color {
        FlashTokens.Color.Code.stringLiteral.swiftUIColor(dark: dark)
    }

    public static func syntaxNumber(dark: Bool) -> Color {
        FlashTokens.Color.Code.number.swiftUIColor(dark: dark)
    }

    public static func syntaxAttribute(dark: Bool) -> Color {
        FlashTokens.Color.Code.attribute.swiftUIColor(dark: dark)
    }

    public static func syntaxComment(dark: Bool) -> Color {
        FlashTokens.Color.Code.comment.swiftUIColor(dark: dark)
    }

    @MainActor
    public static func providerCardFill(expanded: Bool, dark: Bool) -> Color {
        if expanded {
            return dark
                ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.055)
                : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.96)
        }
        return dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.03)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.72)
    }

    @MainActor
    public static func providerCardBorder(expanded: Bool, dark: Bool) -> Color {
        if expanded {
            return dark
                ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.16)
                : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.90)
        }
        return dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.08)
            : FlashTokens.Color.Stroke.divider.swiftUIColor(dark: false, opacity: 0.85)
    }

    public static func tableHeaderFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.07)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.78)
    }

    public static func tableStripeFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.025)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.34)
    }

    public static func inlineCodeFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.10)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.85)
    }

    @MainActor
    public static func popoverSurfaceFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Bg.elevated.swiftUIColor(dark: true)
            : FlashTokens.Color.Bg.elevated.swiftUIColor(dark: false)
    }
}
