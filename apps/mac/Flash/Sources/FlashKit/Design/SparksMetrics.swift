import AppKit
import CoreGraphics
import Foundation
import SwiftUI

/// Token-backed sizes, spacing, radii, colors, and brand emblem art for the standalone Flash Sparks
/// desktop workspace, Menu Bar inbox, and opt-in Ambient Presence HUD.
public enum SparksMetrics {
    // Window & pane geometry (from `design/tokens/` -> `FlashTokens.Agents`)
    public static let windowWidth = CGFloat(FlashTokens.Agents.windowWidth)
    public static let windowHeight = CGFloat(FlashTokens.Agents.windowHeight)
    public static let windowMinWidth = CGFloat(FlashTokens.Agents.windowMinWidth)
    public static let windowMinHeight = CGFloat(FlashTokens.Agents.windowMinHeight)
    public static let sidebarWidth = CGFloat(FlashTokens.Agents.sidebarWidth)
    public static let inspectorWidth = CGFloat(FlashTokens.Agents.diffDrawerWidth)
    public static let composerMinHeight = CGFloat(FlashTokens.Agents.composerMinHeight)
    public static let composerMaxHeight = CGFloat(FlashTokens.Agents.composerMaxHeight)
    public static let pillHeight = CGFloat(FlashTokens.Agents.pillHeight)
    public static let pillMinWidth = CGFloat(FlashTokens.Agents.pillMinWidth)
    public static let pillMaxWidth = CGFloat(FlashTokens.Agents.pillMaxWidth)
    public static let toolbarHeight = SettingsSidebarMetrics.detailHeaderHeight
    public static let trafficLightClearance = SettingsSidebarMetrics.trafficLightClearance
    public static let sheetWidth: CGFloat = 520
    public static let sheetHeight: CGFloat = 480
    public static let machinesSheetWidth: CGFloat = 660
    public static let machinesSheetHeight: CGFloat = 640
    public static let handoffSheetWidth: CGFloat = 520
    public static let handoffPromptHeight: CGFloat = 96
    public static let compactPickerWidth: CGFloat = 170
    public static let fingerprintPrefixLength = 16
    public static let sasPollIntervalNanoseconds: UInt64 = 1_000_000_000
    public static let maxSasPollAttempts = 125

    // Spacing & radii
    public static let spaceTiny: CGFloat = 2
    public static let spaceXS = CGFloat(FlashTokens.Space.xs)
    public static let spaceS = CGFloat(FlashTokens.Space.s)
    public static let spaceM = CGFloat(FlashTokens.Space.m)
    public static let spaceL = CGFloat(FlashTokens.Space.l)
    public static let spaceXL = CGFloat(FlashTokens.Space.xl)
    public static let cardRadius = CGFloat(FlashTokens.Agents.cardRadius)
    public static let controlRadius = CGFloat(FlashTokens.Radius.control)
    public static let badgeRadius: CGFloat = 6
    public static let pillRadius: CGFloat = 17
    public static let dividerWidth = CGFloat(FlashTokens.Launcher.dividerWidth)

    // Component dimensions
    public static let emblemSize: CGFloat = 22
    public static let emblemHeroSize: CGFloat = 46
    public static let statusDotSize: CGFloat = 7
    public static let iconButtonSize: CGFloat = 28
    public static let childIndent: CGFloat = 18
    public static let terminalOutputHeight: CGFloat = 260
    public static let terminalOutputMaxBytes: Int = 64 * 1024
    public static let terminalReadChunkBytes: Int = 4096
    public static let terminalTimeoutNanoseconds: UInt64 = 60_000_000_000
    public static let secondsPerHour: UInt64 = 3600
    public static let diffListMaxHeight: CGFloat = 220
    public static let hudTopMargin: CGFloat = 12
    public static let singleLine = 1
    public static let twoLines = 2
    public static let threeLines = 3
    public static let maxExcerptLines = 4

    // Typography
    public static let titleFont = Font.system(size: 14, weight: .semibold)
    public static let subtitleFont = Font.system(size: 12, weight: .medium)
    public static let bodyFont = Font.system(size: 13, weight: .regular)
    public static let captionFont = Font.system(size: 11, weight: .medium)
    public static let microFont = Font.system(size: 10, weight: .semibold)
    public static let monoFont = Font.system(size: 11.5, weight: .regular, design: .monospaced)
    public static let monoBadgeFont = Font.system(size: 10.5, weight: .medium, design: .monospaced)
    public static let sasCodeFont = Font.system(size: 24, weight: .bold, design: .monospaced)

    // Opacities
    public static let cardFillOpacity: Double = 0.045
    public static let cardBorderOpacity: Double = 0.10
    public static let badgeFillOpacity: Double = 0.15
    public static let badgeBorderOpacity: Double = 0.32
    public static let selectedRowOpacity: Double = 0.14
    public static let hoverRowOpacity: Double = 0.07
    public static let subtleOpacity: Double = 0.68
    public static let hudShadowOpacity: Double = 0.34
    public static let hudShadowRadius: CGFloat = 14
    public static let hudShadowY: CGFloat = 6

    // Diff colors (directly from `FlashTokens.Color.Diff`)
    public static func diffAddedBg(dark: Bool) -> Color {
        FlashTokens.Color.Diff.addedBg.swiftUIColor(dark: dark)
    }

    public static func diffAddedText(dark: Bool) -> Color {
        FlashTokens.Color.Diff.addedText.swiftUIColor(dark: dark)
    }

    public static func diffRemovedBg(dark: Bool) -> Color {
        FlashTokens.Color.Diff.removedBg.swiftUIColor(dark: dark)
    }

    public static func diffRemovedText(dark: Bool) -> Color {
        FlashTokens.Color.Diff.removedText.swiftUIColor(dark: dark)
    }

    public static func diffHunkBg(dark: Bool) -> Color {
        FlashTokens.Color.Diff.hunkBg.swiftUIColor(dark: dark)
    }

    public static func diffHunkText(dark: Bool) -> Color {
        FlashTokens.Color.Diff.hunkText.swiftUIColor(dark: dark)
    }

    // Surface fills
    public static func cardFill(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: cardFillOpacity)
            : FlashTokens.Color.Bg.card.swiftUIColor(dark: false, opacity: 0.90)
    }

    public static func cardBorder(dark: Bool) -> Color {
        dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: cardBorderOpacity)
            : FlashTokens.Color.Stroke.control.swiftUIColor(dark: false, opacity: 0.78)
    }

    public static func rowFill(selected: Bool, dark: Bool) -> Color {
        guard selected else { return Color.clear }
        return dark
            ? FlashTokens.Color.Chrome.highlight.swiftUIColor(dark: true, opacity: selectedRowOpacity)
            : FlashTokens.Color.Fill.selected.swiftUIColor(dark: false)
    }

    public static func codeWellFill(dark: Bool) -> Color {
        FlashTokens.Color.Fill.code.swiftUIColor(dark: dark)
    }

    public static func badgeFill(_ tint: Color) -> Color {
        tint.opacity(badgeFillOpacity)
    }

    public static func badgeBorder(_ tint: Color) -> Color {
        tint.opacity(badgeBorderOpacity)
    }

    // Brand colors for the locked Flash Prism Prompt emblem (matches `design/icon/gen-sparks-svg.js`)
    public static let prismInk = Color(red: 0.086, green: 0.086, blue: 0.094)
    public static let prismFacetUpperStart = Color(red: 1.0, green: 0.976, blue: 0.922)
    public static let prismFacetUpperEnd = Color(red: 0.961, green: 0.620, blue: 0.043)
    public static let prismFacetLowerStart = Color(red: 0.992, green: 0.902, blue: 0.541)
    public static let prismFacetLowerEnd = Color(red: 0.918, green: 0.345, blue: 0.047)
    public static let prismSparkDot = Color(red: 1.0, green: 0.984, blue: 0.922)
}

/// Locked **Flash Prism Prompt** vector emblem for Flash Sparks (`design/icon/gen-sparks-svg.js`).
public struct SparksEmblemView: View {
    public let size: CGFloat

    public init(size: CGFloat = SparksMetrics.emblemSize) {
        self.size = size
    }

    public var body: some View {
        Canvas { ctx, canvasSize in
            let s = min(canvasSize.width, canvasSize.height)
            let scale = s / 1024.0
            let ox = (canvasSize.width - s) / 2.0
            let oy = (canvasSize.height - s) / 2.0
            func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
                CGPoint(x: ox + x * scale, y: oy + y * scale)
            }

            // Rounded Obsidian squircle backdrop
            let bgRect = CGRect(x: ox, y: oy, width: s, height: s)
            let bgPath = Path(roundedRect: bgRect, cornerRadius: s * 0.225, style: .continuous)
            ctx.fill(bgPath, with: .color(SparksMetrics.prismInk))
            ctx.stroke(
                bgPath,
                with: .color(SparksMetrics.prismFacetUpperEnd.opacity(0.28)),
                lineWidth: max(1.0, s * 0.028)
            )

            // Upper angled prism facet (chevron + bolt top)
            var upper = Path()
            upper.move(to: pt(268, 286))
            upper.addLine(to: pt(454, 286))
            upper.addLine(to: pt(652, 512))
            upper.addLine(to: pt(466, 512))
            upper.closeSubpath()
            ctx.fill(
                upper,
                with: .linearGradient(
                    Gradient(colors: [SparksMetrics.prismFacetUpperStart, SparksMetrics.prismFacetUpperEnd]),
                    startPoint: pt(268, 286),
                    endPoint: pt(652, 512)
                )
            )

            // Lower lightning return facet
            var lower = Path()
            lower.move(to: pt(466, 512))
            lower.addLine(to: pt(652, 512))
            lower.addLine(to: pt(454, 738))
            lower.addLine(to: pt(268, 738))
            lower.closeSubpath()
            ctx.fill(
                lower,
                with: .linearGradient(
                    Gradient(colors: [SparksMetrics.prismFacetLowerStart, SparksMetrics.prismFacetLowerEnd]),
                    startPoint: pt(652, 512),
                    endPoint: pt(268, 738)
                )
            )

            // Precision 4-point spark glyph beside the chevron tip
            var spark = Path()
            spark.move(to: pt(744, 344))
            spark.addQuadCurve(to: pt(828, 428), control: pt(758, 414))
            spark.addQuadCurve(to: pt(744, 512), control: pt(758, 442))
            spark.addQuadCurve(to: pt(660, 428), control: pt(730, 442))
            spark.addQuadCurve(to: pt(744, 344), control: pt(730, 414))
            spark.closeSubpath()
            ctx.fill(spark, with: .color(SparksMetrics.prismSparkDot))
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}
