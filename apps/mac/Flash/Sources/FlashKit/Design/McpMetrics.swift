import CoreGraphics
import Foundation
import SwiftUI

/// Token-backed sizes, spacing, radii, and visual constants for Flash MCP Hub windows,
/// Settings > MCP Hub, and the inline Flash AI `@mcp` Tool Approval Card.
public enum McpMetrics {
    // Window geometry
    public static let windowWidth: CGFloat = 940
    public static let windowHeight: CGFloat = 640
    public static let windowMinWidth: CGFloat = 720
    public static let windowMinHeight: CGFloat = 480
    public static let sidebarWidth: CGFloat = 212
    public static let toolbarHeight = NotesMetrics.toolbarHeight
    public static let footerHeight = NotesMetrics.footerHeight
    public static let sheetWidth: CGFloat = 520
    public static let sheetHeight: CGFloat = 540

    // Spacing and radii
    public static let spaceExtraSmall = CGFloat(FlashTokens.Space.xs)
    public static let spaceSmall = CGFloat(FlashTokens.Space.s)
    public static let spaceMedium = CGFloat(FlashTokens.Space.m)
    public static let spaceLarge = CGFloat(FlashTokens.Space.l)
    public static let cardRadius = SettingsMetrics.cardRadius
    public static let controlRadius = CGFloat(FlashTokens.Radius.control)
    public static let pillRadius = NotesMetrics.pillRadius
    public static let pillHeight = NotesMetrics.pillHeight
    public static let pillPadH = NotesMetrics.pillPadH
    public static let badgePadH: CGFloat = 7
    public static let badgePadV: CGFloat = 2
    public static let badgeRadius: CGFloat = 5
    public static let dividerWidth = CGFloat(FlashTokens.Launcher.dividerWidth)

    // Component dimensions
    public static let statusDotSize: CGFloat = 8
    public static let smallDotSize: CGFloat = 6
    public static let navRowHeight: CGFloat = 32
    public static let iconTileSize: CGFloat = 28
    public static let iconTileRadius: CGFloat = 7
    public static let fieldHeight: CGFloat = 30
    public static let portFieldWidth: CGFloat = 88
    public static let hostFieldWidth: CGFloat = 152
    public static let cpmFieldWidth: CGFloat = 92
    public static let maxToolsFieldWidth: CGFloat = 88
    public static let filterFieldWidth: CGFloat = 150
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

    // Badge fill opacities (kept inside Design/ for ui-values compliance)
    public static let badgeFillOpacity: Double = 0.16
    public static let cardRimOpacity: Double = 0.28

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
}
