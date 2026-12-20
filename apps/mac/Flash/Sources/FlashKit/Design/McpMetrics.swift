import AppKit
import CoreGraphics
import Foundation
import SwiftUI

/// Token-backed sizes, spacing, radii, and Liquid Glass visual constants for Flash MCP Hub windows,
/// Settings > MCP Hub, and the inline Flash AI `@mcp` Tool Approval Card.
public enum McpMetrics {
    public static let copyResetDelay: Duration = .milliseconds(1500)
    // Window geometry
    public static let windowWidth: CGFloat = 1000
    public static let windowHeight: CGFloat = 660
    public static let windowMinWidth: CGFloat = 780
    public static let windowMinHeight: CGFloat = 500
    public static let sidebarWidth: CGFloat = 212
    public static let serverListWidth = CGFloat(FlashTokens.Mcp.serverListWidth)
    public static let topBarHeight = CGFloat(FlashTokens.Mcp.topBarHeight)
    public static let inspectorPadding = CGFloat(FlashTokens.Mcp.inspectorPadding)
    public static let toolbarHeight = NotesMetrics.toolbarHeight
    public static let footerHeight = NotesMetrics.footerHeight
    public static let sheetWidth: CGFloat = 520
    public static let sheetHeight: CGFloat = 540
    public static let trafficLightLeadingClearance: CGFloat = 74

    // Spacing and radii
    public static let spaceExtraSmall = CGFloat(FlashTokens.Space.xs)
    public static let spaceSmall = CGFloat(FlashTokens.Space.s)
    public static let spaceMedium = CGFloat(FlashTokens.Space.m)
    public static let spaceLarge = CGFloat(FlashTokens.Space.l)
    public static let cardRadius = CGFloat(FlashTokens.Mcp.cardRadius)
    public static let controlRadius = CGFloat(FlashTokens.Radius.control)
    public static let pillRadius = NotesMetrics.pillRadius
    public static let pillHeight = NotesMetrics.pillHeight
    public static let pillPadH = NotesMetrics.pillPadH
    public static let badgePadH: CGFloat = 7
    public static let badgePadV: CGFloat = 2
    public static let badgeRadius: CGFloat = 5
    public static let dividerWidth = CGFloat(FlashTokens.Launcher.dividerWidth)

    // Component dimensions
    public static let statusDotSize = CGFloat(FlashTokens.Mcp.statusDotSize)
    public static let smallDotSize: CGFloat = 6
    public static let navRowHeight: CGFloat = 32
    public static let serverRowHeight: CGFloat = 46
    public static let iconTileSize: CGFloat = 28
    public static let iconTileRadius: CGFloat = 7
    public static let fieldHeight: CGFloat = 30
    public static let portFieldWidth: CGFloat = 88
    public static let hostFieldWidth: CGFloat = 152
    public static let cpmFieldWidth: CGFloat = 92
    public static let maxToolsFieldWidth: CGFloat = 88
    public static let filterFieldWidth: CGFloat = 150
    public static let searchFieldWidth: CGFloat = 170
    public static let timestampWidth: CGFloat = 68
    public static let segmentPadH: CGFloat = 10
    public static let segmentPadV: CGFloat = 5
    public static let segmentRadius: CGFloat = 8
    public static let segmentTrackPad: CGFloat = 3
    public static let codeEditorMinHeight: CGFloat = 68
    public static let codeEditorMaxHeight: CGFloat = 120
    public static let toolPreviewMaxHeight: CGFloat = 140
    public static let watchArgsMaxHeight: CGFloat = 110
    public static let singleLine = 1
    public static let twoLines = 2
    public static let threeLines = 3
    public static let watchDefaultLimit = 100
    public static let minPort = 1024
    public static let maxPort = 65535
    public static let defaultPort = 8137
    public static let hidden: Double = 0
    public static let mutedCardOpacity: Double = 0.72
    public static let fullOpacity: Double = 1.0

    // Latency thresholds for Live Watch badges
    public static let fastLatencyMs: UInt64 = 200
    public static let slowLatencyMs: UInt64 = 1000

    // Badge & glass opacities (kept inside Design/ for ui-values compliance)
    public static let badgeFillOpacity: Double = 0.16
    public static let cardRimOpacity: Double = 0.28
    public static let driftBannerFillOpacity: Double = 0.12
    public static let driftBannerBorderOpacity: Double = 0.34

    public static let monoSmallFont = Font.system(size: 11, weight: .medium, design: .monospaced)

    /// Soft tinted fill behind status, transport, and read/write badges.
    @MainActor
    public static func badgeFill(_ color: Color) -> Color {
        color.opacity(badgeFillOpacity)
    }

    /// Accent stroke around pending AI tool approval cards.
    @MainActor
    public static func approvalCardBorder(isMutating: Bool) -> Color {
        (isMutating ? FlashStyle.statusWarning : FlashStyle.accentText).opacity(cardRimOpacity)
    }

    /// Translucent Liquid Glass card fill for MCP Hub panes and cards.
    public static func glassCardFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.045)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.84)
    }

    /// Crisp 1px hairline border for MCP Hub glass cards.
    public static func glassCardBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.10)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.75)
    }

    /// Segmented control track background in the unified MCP Hub top bar.
    public static func segmentTrackFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.06)
            : FlashTokens.Color.Fill.control.swiftUIColor(dark: false, opacity: 0.75)
    }

    /// Active segment pill fill.
    public static func segmentActiveFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: 0.14)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.98)
    }

    /// Subtle code well fill for command / endpoint / redacted payload inspection.
    public static func codeWellFill(dark: Bool) -> Color {
        FlashTokens.Color.Fill.code.swiftUIColor(dark: dark)
    }

    /// Top bar Liquid Glass fill.
    @MainActor
    public static func topBarGlassFill(for view: NSView) -> CGColor {
        let isDark = FlashThemeStore.shared.isDarkTheme
        let base = FlashColor.cgColor(FlashColor.bgElevated, for: view)
        return base.copy(alpha: isDark ? 0.68 : 0.86) ?? base
    }
}
