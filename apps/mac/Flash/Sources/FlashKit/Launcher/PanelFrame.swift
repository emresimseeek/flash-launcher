import CoreGraphics
import FlashCore

/// A screen as the panel frame needs it; built from `NSScreen` by the caller, so the frame
/// function never reads AppKit.
public struct ScreenFrames: Equatable, Sendable {
    public var frame: CGRect
    public var visibleFrame: CGRect

    public init(frame: CGRect, visibleFrame: CGRect) {
        self.frame = frame
        self.visibleFrame = visibleFrame
    }
}

/// The panel's sizes, all from the design tokens (`design/components/launcher.md` draws them).
public enum PanelMetrics {
    public static let width = CGFloat(FlashTokens.Launcher.width)
    public static let cornerRadius = CGFloat(FlashTokens.Radius.window)
    /// The search row, without the divider under it.
    public static let searchRowHeight = CGFloat(FlashTokens.Launcher.searchHeight)
    public static let dividerWidth = CGFloat(FlashTokens.Launcher.dividerWidth)
    public static let rowHeight = PanelChromeMetrics.rowHeight
    public static let iconSize = CGFloat(FlashTokens.Launcher.rowIconSize)
    /// From the divider to the first header or row.
    public static let listTopPadding = CGFloat(FlashTokens.Launcher.listTopPadding)
    /// From the last row to the footer's divider; the tokens name no list-specific value, so the
    /// small spacing step keeps the rows off the divider.
    public static let listBottomPadding = CGFloat(FlashTokens.Space.s)
    public static let listSidePadding = CGFloat(FlashTokens.Launcher.rowInset)
    /// A section header's text line ("Results", "Pinned"); a header that follows rows also has the
    /// section gap above it.
    public static let headerHeight = CGFloat(FlashTokens.Launcher.sectionHeaderHeight)
    public static let sectionGap = CGFloat(FlashTokens.Launcher.sectionGap)
    public static let footerHeight = CGFloat(FlashTokens.Launcher.footerHeight)
    /// The launcher's fixed height in every state; the list scrolls inside it.
    public static let height = CGFloat(FlashTokens.Launcher.height)
    /// Full rows one screen of a one-section list shows at `panelHeight`, computed dynamically
    /// so taller monitors and studio presets show more rows without hardcoded heights.
    public static func visibleRows(forPanelHeight panelHeight: CGFloat) -> Int {
        let chrome =
            searchRowHeight + dividerWidth + listTopPadding + headerHeight
            + listBottomPadding + dividerWidth + footerHeight
        let available = max(panelHeight - chrome, rowHeight)
        return max(1, Int((available / rowHeight).rounded(.down)))
    }

    /// Full rows one screen of a one-section list shows, aligned with the design token.
    public static let maxVisibleRows = Int(FlashTokens.Launcher.maxVisibleRows)
    /// Space kept free on each side of a narrow screen.
    public static let screenMargin = CGFloat(FlashTokens.Space.l)
    /// The top edge sits this share of the visible height below the visible top.
    public static let topOffsetShare = CGFloat(FlashTokens.Launcher.topFraction)
    /// Where the list area starts: under the search row and its divider, after the top padding.
    public static var listTop: CGFloat { searchRowHeight + dividerWidth + listTopPadding }
    /// The footer's buttons (the Enter action, Actions).
    public static let footerButtonHeight = CGFloat(FlashTokens.Launcher.footerButtonHeight)
    public static let controlRadius = CGFloat(FlashTokens.Radius.control)
    /// The icon files' raster in pixels: the token is a physical-pixel size.
    public static let iconRasterPixels = Int(FlashTokens.Icon.rasterSize)
    /// The same raster in points at the 2x scale of every display this Mac app targets, so a file
    /// is sharp on Retina and twice the needed pixels elsewhere.
    public static let iconRasterPoints = CGFloat(FlashTokens.Icon.rasterSize) / 2
    /// Image clip thumbnail size in pixels (2x row icon size).
    public static let thumbnailPixels = Int(iconSize * 2)
    /// Maximum share of the footer width reserved for the primary action button (`width / divisor`).
    public static let footerActionShareDivisor = 3
    /// Height of the live System Monitor Bento card strip above the monitor rows.
    public static let bentoHeight = rowHeight + rowHeight + rowHeight
    /// Horizontal gap between Bento cards.
    public static let bentoGap = CGFloat(FlashTokens.Space.s)
    /// Bottom gap separating the Bento strip from the rows table.
    public static let bentoBottomGap = CGFloat(FlashTokens.Space.s)
    /// Inner padding inside each Bento card.
    public static let bentoCardPadding = CGFloat(FlashTokens.Space.s)
    /// Vertical gap between labels and live graph inside a Bento card.
    public static let bentoInnerGap = CGFloat(FlashTokens.Space.xs)
    /// Sparkline stroke width inside Bento live graphs.
    public static let bentoStrokeWidth = dividerWidth + dividerWidth
    /// Donut ring and bar thickness inside Bento cards.
    public static let bentoRingWidth = CGFloat(FlashTokens.Space.xs)
    /// Spacing steps from the shared design tokens.
    public static let spaceXS = CGFloat(FlashTokens.Space.xs)
    public static let spaceS = CGFloat(FlashTokens.Space.s)
    public static let spaceM = CGFloat(FlashTokens.Space.m)
    public static let spaceL = CGFloat(FlashTokens.Space.l)
    /// Store Marketplace & Source layout metrics from design tokens.
    public static let storeDetailWidth = CGFloat(FlashTokens.Launcher.storeDetailWidth)
    public static let sourceListWidth = CGFloat(FlashTokens.Launcher.sourceListWidth)
    public static let storeCardRadius = CGFloat(FlashTokens.Launcher.storeCardRadius)
    public static let storeCardPadding = CGFloat(FlashTokens.Launcher.storeCardPadding)
    public static let storeGridGap = CGFloat(FlashTokens.Launcher.storeGridGap)
    public static let storeIconSize = CGFloat(FlashTokens.Launcher.storeIconSize)
    public static let storeHeroIconSize = CGFloat(FlashTokens.Launcher.storeHeroIconSize)
    public static let storeDrawerIconSize = CGFloat(FlashTokens.Launcher.storeDrawerIconSize)
    public static let storePillRadius = CGFloat(FlashTokens.Launcher.storePillRadius)
    public static let storePillHeight = CGFloat(FlashTokens.Launcher.storePillHeight)
    public static let storePillPadH = CGFloat(FlashTokens.Launcher.storePillPadH)
    public static let storeDrawerPadding = CGFloat(FlashTokens.Launcher.storeDrawerPadding)
    /// Web panel search-row host cap and progress bar thickness from design tokens.
    public static let webHostMaxWidth = CGFloat(FlashTokens.Web.hostMaxWidth)
    public static let webProgressHeight = CGFloat(FlashTokens.Web.progressHeight)
}

/// What the panel shows under the search row.
public enum PanelContent: Equatable, Sendable {
    /// The empty query in compact mode: the search row alone.
    case searchOnly
    /// One non-selectable line ("No results" or an error), under the scope's fixed header label
    /// in a scope and with none at the root.
    case message
    /// The list: lines that carry their own section headers and scroll with the rows (the empty
    /// window with, on a cold start, its hint line; a root search in its parts; a scope's rows).
    case list
}

/// The panel's height: the search row alone while compact mode has not grown, otherwise the fixed
/// launcher height for `size`. It never depends on what the list shows, so no block, scope,
/// message or ⌘K change resizes the window.
public func panelHeight(for size: FlashLauncherSize, compact: Bool, grown: Bool) -> CGFloat {
    compact && !grown ? PanelMetrics.searchRowHeight : size.panelHeight
}

public func panelHeight(compact: Bool, grown: Bool) -> CGFloat {
    panelHeight(for: .default, compact: compact, grown: grown)
}

/// The screen the panel opens on: the one under the mouse, else the main screen ("Screen with
/// key window"), else the first screen.
public func panelScreen(screens: [ScreenFrames], mouse: CGPoint, mainScreen: ScreenFrames?) -> ScreenFrames? {
    screens.first { $0.frame.contains(mouse) } ?? mainScreen ?? screens.first
}

/// The panel frame on `screen` for a panel of preset `size` and height `height`. The top edge
/// sits 25 % of the visible height below its top and moves up only when the work area below it is
/// too short for the whole height; a work area shorter than the height gets that work area's height.
public func panelFrame(on screen: ScreenFrames, size: FlashLauncherSize, height: CGFloat) -> CGRect {
    let visible = screen.visibleFrame
    let width = min(size.panelWidth, max(visible.width - 2 * PanelMetrics.screenMargin, 0))
    let top = (visible.maxY - visible.height * PanelMetrics.topOffsetShare).rounded()
    let tall = min(height, visible.height).rounded(.down)
    let bottom = max(top - tall, visible.minY)
    let x = (visible.midX - width / 2).rounded()
    return CGRect(x: x, y: bottom, width: width, height: tall)
}

public func panelFrame(on screen: ScreenFrames, height: CGFloat) -> CGRect {
    panelFrame(on: screen, size: .default, height: height)
}

/// Scale multiplier for the user's `[ui] window_size` preference applied on top of the
/// display-proportional base size.
public func responsiveScaleFactor(for size: FlashLauncherSize) -> CGFloat {
    switch size {
    case .compact: ResponsiveWindowMetrics.compactScale
    case .default: ResponsiveWindowMetrics.defaultScale
    case .large: ResponsiveWindowMetrics.largeScale
    }
}

/// Base monitor-responsive size in logical points before preset expansion.
public func responsiveBaseSize(for visible: CGRect, size: FlashLauncherSize = .default) -> CGSize {
    let rawW = (visible.width * ResponsiveWindowMetrics.baseWidthRatio).rounded()
    let rawH = (visible.height * ResponsiveWindowMetrics.baseHeightRatio).rounded()
    let clampedW = min(max(rawW, ResponsiveWindowMetrics.baseMinWidth), ResponsiveWindowMetrics.baseMaxWidth)
    let clampedH = min(max(rawH, ResponsiveWindowMetrics.baseMinHeight), ResponsiveWindowMetrics.baseMaxHeight)
    let scale = responsiveScaleFactor(for: size)
    return CGSize(width: (clampedW * scale).rounded(), height: (clampedH * scale).rounded())
}

/// Effective logical size for `preset` on `visible`, capped at 90 % of the visible work area.
public func responsivePresetSize(
    for visible: CGRect, size: FlashLauncherSize = .default, preset: WindowPreset = .default
) -> CGSize {
    let base = responsiveBaseSize(for: visible, size: size)
    let targetW: CGFloat
    let targetH: CGFloat
    switch preset {
    case .default:
        targetW = base.width
        targetH = base.height
    case .studio:
        let studioW = min(
            max(
                (visible.width * ResponsiveWindowMetrics.studioWidthRatio).rounded(),
                ResponsiveWindowMetrics.studioMinWidth),
            ResponsiveWindowMetrics.studioMaxWidth)
        let studioH = min(
            max(
                (visible.height * ResponsiveWindowMetrics.studioHeightRatio).rounded(),
                ResponsiveWindowMetrics.studioMinHeight),
            ResponsiveWindowMetrics.studioMaxHeight)
        targetW = max(base.width, studioW)
        targetH = max(base.height, studioH)
    case .browser:
        let browserW = min(
            max(
                (visible.width * ResponsiveWindowMetrics.browserWidthRatio).rounded(),
                ResponsiveWindowMetrics.browserMinWidth),
            ResponsiveWindowMetrics.browserMaxWidth)
        let browserH = min(
            max(
                (visible.height * ResponsiveWindowMetrics.browserHeightRatio).rounded(),
                ResponsiveWindowMetrics.browserMinHeight),
            ResponsiveWindowMetrics.browserMaxHeight)
        targetW = max(base.width, browserW)
        targetH = max(base.height, browserH)
    }
    let capW = min(
        (visible.width * ResponsiveWindowMetrics.maxWorkAreaFraction).rounded(.down),
        max(visible.width - 2 * PanelMetrics.screenMargin, 0))
    let capH = (visible.height * ResponsiveWindowMetrics.maxWorkAreaFraction).rounded(.down)
    return CGSize(width: min(targetW, capW), height: min(targetH, capH))
}

/// Monitor-responsive panel frame centered horizontally with a fixed top anchor. Compact empty root
/// keeps the slim search bar height while preserving the responsive base width.
public func responsivePanelFrame(
    on screen: ScreenFrames,
    size: FlashLauncherSize = .default,
    preset: WindowPreset = .default,
    compact: Bool = false,
    grown: Bool = true
) -> CGRect {
    let visible = screen.visibleFrame
    let effective = responsivePresetSize(for: visible, size: size, preset: preset)
    let height: CGFloat =
        (compact && !grown && preset == .default)
        ? PanelMetrics.searchRowHeight
        : effective.height
    let tall = min(height, visible.height).rounded(.down)
    let bottom: CGFloat
    if preset == .browser {
        bottom = max(min((visible.midY - tall / 2).rounded(), visible.maxY - tall), visible.minY)
    } else {
        let top = (visible.maxY - visible.height * PanelMetrics.topOffsetShare).rounded()
        bottom = max(top - tall, visible.minY)
    }
    let x = (visible.midX - effective.width / 2).rounded()
    return CGRect(x: x, y: bottom, width: effective.width, height: tall)
}

/// `rect` cut into `count` bands stacked edge to edge, each at most a `count`-th of its height
/// rounded up to a whole point; none for an empty rect.
public func warmUpBands(_ rect: CGRect, count: Int) -> [CGRect] {
    guard count > 0, rect.height > 0, rect.width > 0 else { return [] }
    let step = (rect.height / CGFloat(count)).rounded(.up)
    var bands: [CGRect] = []
    var y = rect.minY
    while y < rect.maxY {
        bands.append(CGRect(x: rect.minX, y: y, width: rect.width, height: min(step, rect.maxY - y)))
        y += step
    }
    return bands
}
