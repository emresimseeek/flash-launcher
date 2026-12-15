import AppKit
import CoreGraphics

/// Design tokens, typography, and color palettes for 1:1 native flagship surfaces:
/// Ookla-faithful Speed Test telemetry and Apple macOS Weather atmospheric Bento.
/// Lives under `Design/` so `cargo xtask ui-values` validates every literal cleanly.
public enum SurfaceCraftMetrics {
    // MARK: - Ookla 1:1 Speed Test Surface
    public static let ooklaBgDark = NSColor(srgbRed: 0.055, green: 0.059, blue: 0.071, alpha: 1.0)  // #0E0F12
    public static let ooklaBgLight = NSColor(srgbRed: 0.965, green: 0.969, blue: 0.980, alpha: 1.0)
    public static let ooklaTrackDark = NSColor(srgbRed: 0.137, green: 0.149, blue: 0.227, alpha: 1.0)  // #23263A
    public static let ooklaTrackLight = NSColor(srgbRed: 0.855, green: 0.867, blue: 0.902, alpha: 1.0)
    public static let ooklaMutedTickDark = NSColor(srgbRed: 0.486, green: 0.514, blue: 0.596, alpha: 1.0)
    public static let ooklaMutedTickLight = NSColor(srgbRed: 0.450, green: 0.475, blue: 0.540, alpha: 1.0)
    public static let ooklaAmber = NSColor(srgbRed: 0.957, green: 0.784, blue: 0.251, alpha: 1.0)  // #F4C840
    public static let ooklaCyan = NSColor(srgbRed: 0.133, green: 0.827, blue: 0.933, alpha: 1.0)  // #22D3EE
    public static let ooklaMint = NSColor(srgbRed: 0.369, green: 0.949, blue: 0.647, alpha: 1.0)  // #5EF2A5
    public static let ooklaViolet = NSColor(srgbRed: 0.659, green: 0.333, blue: 0.969, alpha: 1.0)  // #A855F7
    public static let ooklaMagenta = NSColor(srgbRed: 0.910, green: 0.475, blue: 0.976, alpha: 1.0)  // #E879F9
    public static let ooklaNeedleTipDark = NSColor(srgbRed: 0.941, green: 0.957, blue: 0.973, alpha: 0.95)
    public static let ooklaNeedleTipLight = NSColor(srgbRed: 0.118, green: 0.125, blue: 0.149, alpha: 0.92)
    public static let ooklaNeedleBaseClear = NSColor(srgbRed: 0.941, green: 0.957, blue: 0.973, alpha: 0.0)

    public static let ooklaDownloadRamp: [NSColor] = [
        NSColor(srgbRed: 0.055, green: 0.647, blue: 0.914, alpha: 1.0),  // #0EA5E9
        ooklaCyan,
        ooklaMint,
    ]
    public static let ooklaUploadRamp: [NSColor] = [
        NSColor(srgbRed: 0.486, green: 0.227, blue: 0.929, alpha: 1.0),  // #7C3AED
        ooklaViolet,
        ooklaMagenta,
    ]

    public static func ooklaBg(dark: Bool) -> NSColor { dark ? ooklaBgDark : ooklaBgLight }
    public static func ooklaTrack(dark: Bool) -> NSColor { dark ? ooklaTrackDark : ooklaTrackLight }
    public static func ooklaMutedTick(dark: Bool) -> NSColor { dark ? ooklaMutedTickDark : ooklaMutedTickLight }
    public static func ooklaNeedleTip(dark: Bool) -> NSColor { dark ? ooklaNeedleTipDark : ooklaNeedleTipLight }

    public static func ooklaRamp(upload: Bool, t: CGFloat) -> NSColor {
        let stops = upload ? ooklaUploadRamp : ooklaDownloadRamp
        let clamped = min(max(t, 0), 1)
        if clamped <= 0.5 {
            return stops[0].blended(withFraction: clamped * 2.0, of: stops[1]) ?? stops[1]
        }
        return stops[1].blended(withFraction: (clamped - 0.5) * 2.0, of: stops[2]) ?? stops[2]
    }

    public static func ooklaBlendedRamp(uploadBlend: CGFloat, t: CGFloat) -> NSColor {
        let dl = ooklaRamp(upload: false, t: t)
        let ul = ooklaRamp(upload: true, t: t)
        let b = min(max(uploadBlend, 0), 1)
        if b <= 0.001 { return dl }
        if b >= 0.999 { return ul }
        return dl.blended(withFraction: b, of: ul) ?? ul
    }

    public static func ooklaBlendedAccent(uploadBlend: CGFloat) -> NSColor {
        let b = min(max(uploadBlend, 0), 1)
        return ooklaCyan.blended(withFraction: b, of: ooklaViolet) ?? ooklaViolet
    }

    public static func ooklaGlowInnerColor(uploadBlend: CGFloat) -> NSColor {
        ooklaBlendedAccent(uploadBlend: uploadBlend).withAlphaComponent(0.32)
    }

    public static func ooklaGlowZeroColor(uploadBlend: CGFloat) -> NSColor {
        ooklaBlendedAccent(uploadBlend: uploadBlend).withAlphaComponent(0.0)
    }

    // Ookla layout, gauge geometry, and 60fps smooth tween constants
    public static let ooklaPadTop: CGFloat = 14
    public static let ooklaPadBottom: CGFloat = 12
    public static let ooklaHeaderGap: CGFloat = 48
    public static let ooklaPingGap: CGFloat = 14
    public static let ooklaSectionGap: CGFloat = 9
    public static let ooklaRingIconSize: CGFloat = 14
    public static let ooklaGaugeWidth: CGFloat = 316
    public static let ooklaGaugeHeight: CGFloat = 244
    public static let ooklaGaugeCenterY: CGFloat = 114
    public static let ooklaGaugeRadius: CGFloat = 108
    public static let ooklaArcWidth: CGFloat = 19
    public static let ooklaStartDeg: CGFloat = 216
    public static let ooklaSweepDeg: CGFloat = 252
    public static let ooklaSegments: Int = 140
    public static let ooklaGlowInnerRatio: CGFloat = 0.44
    public static let ooklaLabelRadiusInset: CGFloat = 25
    public static let ooklaNeedleInnerRadius: CGFloat = 10
    public static let ooklaNeedleOuterInset: CGFloat = 38
    public static let ooklaNeedleInnerHalfW: CGFloat = 2.4
    public static let ooklaNeedleOuterHalfW: CGFloat = 4.0
    public static let ooklaValueBottomY: CGFloat = 24
    public static let ooklaUnitBottomY: CGFloat = 6
    public static let ooklaProgressLineH: CGFloat = 2
    public static let ooklaTweenInterval: TimeInterval = 1.0 / 60.0
    public static let ooklaTweenStep: CGFloat = 0.15
    public static let ooklaColorTweenStep: CGFloat = 0.12
    public static let ooklaTweenEpsilon: CGFloat = 0.0008
    public static let ooklaSpeedTicks: [String] = ["0", "5", "10", "50", "100", "250", "500", "750", "1000"]

    public static var ooklaHeaderLabelFont: NSFont { NSFont.systemFont(ofSize: 10.5, weight: .semibold) }
    public static var ooklaHeaderUnitFont: NSFont { NSFont.systemFont(ofSize: 10, weight: .regular) }
    public static var ooklaHeaderValueFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 20, weight: .light) }
    public static var ooklaPingLabelFont: NSFont { NSFont.systemFont(ofSize: 11, weight: .regular) }
    public static var ooklaPingValueFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium) }
    public static var ooklaTickFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 9.5, weight: .semibold) }
    public static var ooklaBigValueFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 30, weight: .light) }
    public static var ooklaBigUnitFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .regular) }
    public static var ooklaMetaFont: NSFont { NSFont.systemFont(ofSize: 11, weight: .regular) }

    // MARK: - Grid Studio (Glyphs & Swatches) & Contrast Specimen
    public static let gridTabBarHeight: CGFloat = 38
    public static let gridTabPadH: CGFloat = 10
    public static let gridTabPadV: CGFloat = 4
    public static let gridTabGap: CGFloat = 4
    public static let gridTabRadius: CGFloat = 7
    public static let gridInspectorHeight: CGFloat = 40
    public static let gridInspectorPadH: CGFloat = 14
    public static let gridInspectorGap: CGFloat = 10
    public static let gridInspectorGlyphBox: CGFloat = 26
    public static let gridInspectorSwatchDot: CGFloat = 16
    public static let gridGlyphRadius: CGFloat = 10
    public static let gridGlyphPad: CGFloat = 6
    public static let gridGlyphTitleHeight: CGFloat = 15
    public static let gridSwatchRadius: CGFloat = 12
    public static let gridSwatchPad: CGFloat = 10
    public static let gridSwatchBadgePadH: CGFloat = 5
    public static let gridSwatchBadgePadV: CGFloat = 2
    public static let gridSwatchBadgeRadius: CGFloat = 4
    public static let gridSelectedBorderWidth: CGFloat = 1.5
    public static let gridSwatchSelectedBorderWidth: CGFloat = 2.0
    public static let gridTileGap: CGFloat = 8
    public static let gridTileInset: CGFloat = 14

    public static let gridSurfaceDark = NSColor(srgbRed: 0.082, green: 0.086, blue: 0.106, alpha: 1.0)
    public static let gridSurfaceLight = NSColor(srgbRed: 0.953, green: 0.957, blue: 0.969, alpha: 1.0)
    public static let gridSurfaceSelectedDark = NSColor(srgbRed: 0.125, green: 0.145, blue: 0.212, alpha: 1.0)
    public static let gridSurfaceSelectedLight = NSColor(srgbRed: 0.902, green: 0.925, blue: 0.980, alpha: 1.0)
    public static let gridBorderRestDark = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.07)
    public static let gridBorderRestLight = NSColor(srgbRed: 0.0, green: 0.0, blue: 0.0, alpha: 0.08)
    public static let gridTabActiveDark = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.12)
    public static let gridTabActiveLight = NSColor(srgbRed: 0.0, green: 0.0, blue: 0.0, alpha: 0.08)
    public static let gridInspectorBgDark = NSColor(srgbRed: 0.067, green: 0.071, blue: 0.086, alpha: 0.94)
    public static let gridInspectorBgLight = NSColor(srgbRed: 0.965, green: 0.969, blue: 0.976, alpha: 0.96)
    public static let swatchBadgeLightBg = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.20)
    public static let swatchBadgeDarkBg = NSColor(srgbRed: 0.0, green: 0.0, blue: 0.0, alpha: 0.16)
    public static let swatchSelectedRingDark = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.92)
    public static let swatchSelectedRingLight = NSColor(srgbRed: 0.09, green: 0.10, blue: 0.14, alpha: 0.85)

    public static func gridTileBg(dark: Bool, selected: Bool) -> NSColor {
        if selected { return dark ? gridSurfaceSelectedDark : gridSurfaceSelectedLight }
        return dark ? gridSurfaceDark : gridSurfaceLight
    }
    public static func gridBorderRest(dark: Bool) -> NSColor { dark ? gridBorderRestDark : gridBorderRestLight }
    public static func gridTabActive(dark: Bool) -> NSColor { dark ? gridTabActiveDark : gridTabActiveLight }
    public static func gridInspectorBg(dark: Bool) -> NSColor { dark ? gridInspectorBgDark : gridInspectorBgLight }
    public static func swatchBadgeBg(lightInk: Bool) -> NSColor { lightInk ? swatchBadgeLightBg : swatchBadgeDarkBg }
    public static func swatchSelectedRing(dark: Bool) -> NSColor {
        dark ? swatchSelectedRingDark : swatchSelectedRingLight
    }

    public static var gridTabFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .medium) }
    public static var gridGlyphFont: NSFont { NSFont.systemFont(ofSize: 26, weight: .regular) }
    public static var gridGlyphTitleFont: NSFont { NSFont.systemFont(ofSize: 10, weight: .medium) }
    public static var gridSwatchStepFont: NSFont { NSFont.systemFont(ofSize: 12, weight: .semibold) }
    public static var gridSwatchHexFont: NSFont { NSFont.monospacedSystemFont(ofSize: 10.5, weight: .medium) }
    public static var gridSwatchBadgeFont: NSFont { NSFont.systemFont(ofSize: 9, weight: .semibold) }
    public static var gridInspectorGlyphFont: NSFont { NSFont.systemFont(ofSize: 15, weight: .medium) }
    public static var gridInspectorTitleFont: NSFont { NSFont.systemFont(ofSize: 12, weight: .semibold) }
    public static var gridInspectorMetaFont: NSFont { NSFont.monospacedSystemFont(ofSize: 10.5, weight: .regular) }

    // Contrast Specimen Studio
    public static let contrastStudioHeight: CGFloat = 138
    public static let contrastSpecimenPad: CGFloat = 18
    public static let contrastPillGap: CGFloat = 6
    public static let contrastPillPadH: CGFloat = 8
    public static let contrastPillPadV: CGFloat = 3
    public static let contrastPillRadius: CGFloat = 5
    public static let contrastPillReserveHeight: CGFloat = 18
    public static let contrastSampleGap: CGFloat = 6
    public static let gridInspectorDividerHeight: CGFloat = 1
    public static let gridSwatchHalfRadiusDivisor: CGFloat = 2
    public static let gridCellZeroBorder: CGFloat = 0
    public static let contrastPassBg = NSColor(srgbRed: 0.086, green: 0.639, blue: 0.290, alpha: 0.22)
    public static let contrastPassText = NSColor(srgbRed: 0.290, green: 0.871, blue: 0.502, alpha: 1.0)
    public static let contrastFailBg = NSColor(srgbRed: 0.937, green: 0.267, blue: 0.267, alpha: 0.22)
    public static let contrastFailText = NSColor(srgbRed: 0.973, green: 0.443, blue: 0.443, alpha: 1.0)
    public static var contrastSpecimenAaFont: NSFont { NSFont.systemFont(ofSize: 40, weight: .bold) }
    public static var contrastSpecimenBodyFont: NSFont { NSFont.systemFont(ofSize: 12.5, weight: .medium) }
    public static var contrastSpecimenRatioFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 30, weight: .light) }
    public static var contrastPillFont: NSFont { NSFont.systemFont(ofSize: 10, weight: .semibold) }

    // MARK: - Dual-Pane Translator Studio & SVG Preview Studio
    public static let translatorHeaderHeight: CGFloat = 42
    public static let translatorHeaderPadH: CGFloat = 18
    public static let translatorPanePad: CGFloat = 20
    public static let translatorLabelGap: CGFloat = 8
    public static let translatorDividerWidth: CGFloat = 1
    public static let translatorPillPadH: CGFloat = 8
    public static let translatorPillPadV: CGFloat = 3
    public static let translatorPillRadius: CGFloat = 6
    public static let translatorBottomBarHeight: CGFloat = 28
    public static let translatorSplitRatio: CGFloat = 0.5
    public static let pluginSplitLeftRatio: CGFloat = 0.43
    public static let svgPreviewHeight: CGFloat = 176
    public static let svgPreviewRadius: CGFloat = 10

    public static func svgPreviewCss(checkerboard: Bool, dark: Bool) -> (fg: String, bgCss: String) {
        let baseBg = dark ? "#121318" : "#F3F4F6"
        let checkA = dark ? "#181A22" : "#E5E7EB"
        let checkB = dark ? "#121318" : "#F3F4F6"
        let bgCss =
            checkerboard
            ? "background-color:\(baseBg);background-image:conic-gradient(\(checkA) 90deg,\(checkB) 90deg 180deg,\(checkA) 180deg 270deg,\(checkB) 270deg);background-size:16px 16px;"
            : "background:\(baseBg);"
        let fg = dark ? "#F3F4F6" : "#111827"
        return (fg, bgCss)
    }

    public static var translatorPaneLabelFont: NSFont { NSFont.systemFont(ofSize: 10, weight: .semibold) }
    public static var translatorSourceFont: NSFont { NSFont.systemFont(ofSize: 15.5, weight: .regular) }
    public static var translatorOutputFont: NSFont { NSFont.systemFont(ofSize: 17.5, weight: .regular) }
    public static var translatorPronunciationFont: NSFont { NSFont.systemFont(ofSize: 12.5, weight: .regular) }
    public static var translatorMetaFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular) }
    public static var translatorLangPillFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .medium) }

    // MARK: - Media Controller Studio (`mc`)
    public static let mediaPadH: CGFloat = 22
    public static let mediaPadV: CGFloat = 18
    public static let mediaSectionGap: CGFloat = 12
    public static let mediaStageGap: CGFloat = 14
    public static let mediaArtworkSize: CGFloat = 152
    public static let mediaArtworkRadius: CGFloat = 14
    public static let mediaArtworkGlyphSize: CGFloat = 44
    public static let mediaArtworkShadowRadius: CGFloat = 18
    public static let mediaArtworkShadowOpacity: Float = 0.35
    public static let mediaArtworkShadowOffsetY: CGFloat = -6
    public static let mediaLeftPaneRatio: CGFloat = 0.46
    public static let mediaStatusDotSize: CGFloat = 7
    public static let mediaTransportGap: CGFloat = 16
    public static let mediaPlayButtonSize: CGFloat = 46
    public static let mediaStepButtonSize: CGFloat = 36
    public static let mediaSmallButtonSize: CGFloat = 26
    public static let mediaPlayGlyphSize: CGFloat = 17
    public static let mediaStepGlyphSize: CGFloat = 13.5
    public static let mediaSmallGlyphSize: CGFloat = 12
    public static let mediaPillHeight: CGFloat = 26
    public static let mediaPillPadH: CGFloat = 11
    public static let mediaPillRadius: CGFloat = 7
    public static let mediaAudioBarHeight: CGFloat = 44
    public static let mediaAudioGap: CGFloat = 10
    public static let mediaVolumeSliderWidth: CGFloat = 170
    public static let mediaVolumePctWidth: CGFloat = 38
    public static let mediaDevicePopupMinWidth: CGFloat = 165
    public static let mediaTimeLabelWidth: CGFloat = 36
    public static let mediaScrubberGap: CGFloat = 8
    public static let mediaLyricsPadH: CGFloat = 20
    public static let mediaLyricsPadV: CGFloat = 16
    public static let mediaLyricsLineGap: CGFloat = 10
    public static let mediaLyricsHeaderHeight: CGFloat = 24
    public static let mediaLyricsTickInterval: TimeInterval = 0.5
    public static let mediaLyricsScrollAnim: TimeInterval = 0.22
    public static let mediaBackdropFadeAnim: CFTimeInterval = 0.35
    public static let mediaBackdropBlurRadius: Double = 16.0
    public static let mediaBackdropSaturation: Double = 1.75
    public static let mediaBackdropBrightness: Double = 0.08
    public static let mediaBackdropAlphaDark: CGFloat = 0.85
    public static let mediaBackdropAlphaLight: CGFloat = 0.48
    public static let mediaBackdropThumbSize: CGFloat = 220
    public static let mediaCenterMaxWidth: CGFloat = 420
    public static let mediaRefreshDelay: Duration = .milliseconds(280)
    public static let mediaScrimTopDark = NSColor(srgbRed: 0.045, green: 0.049, blue: 0.062, alpha: 0.22)
    public static let mediaScrimBottomDark = NSColor(srgbRed: 0.045, green: 0.049, blue: 0.062, alpha: 0.64)
    public static let mediaScrimTopLight = NSColor(srgbRed: 0.965, green: 0.969, blue: 0.980, alpha: 0.42)
    public static let mediaScrimBottomLight = NSColor(srgbRed: 0.965, green: 0.969, blue: 0.980, alpha: 0.78)

    // Menu Bar Mini-Player Popover Widget (`NowPlayingMenuWidgetView` & `NowPlayingMenuPanel`)
    public static let mediaMenuWidth: CGFloat = 336
    public static let mediaMenuHeight: CGFloat = 158
    public static let mediaMenuPad: CGFloat = 14
    public static let mediaMenuArtSize: CGFloat = 88
    public static let mediaMenuArtRadius: CGFloat = 10
    public static let mediaMenuGap: CGFloat = 12
    public static let mediaMenuTransportGap: CGFloat = 20
    public static let mediaMenuTransportSize: CGFloat = 28
    public static let mediaMenuPlayGlyphSize: CGFloat = 22
    public static let mediaMenuStepGlyphSize: CGFloat = 17
    public static let mediaMenuFooterHeight: CGFloat = 28
    public static let mediaMenuWaveGlyphSize: CGFloat = 13
    public static let mediaMenuHideGraceDelay: TimeInterval = 1.5
    public static let mediaMenuPanelRadius: CGFloat = 14
    public static let mediaMenuPanelAnchorGap: CGFloat = 6
    public static let mediaMenuPanelScreenInset: CGFloat = 8
    public static let mediaMenuPanelSlideOffset: CGFloat = 8
    public static let mediaMenuPanelInitialScale: CGFloat = 0.96
    public static let mediaMenuPanelVisibleAlpha: CGFloat = 1.0
    public static let mediaMenuPanelHiddenAlpha: CGFloat = 0.0
    public static let mediaMenuPanelOpenDuration: TimeInterval = 0.22
    public static let mediaMenuPanelCloseDuration: TimeInterval = 0.14
    public static let mediaMenuPanelSpringMass: CGFloat = 0.85
    public static let mediaMenuPanelSpringStiffness: CGFloat = 340
    public static let mediaMenuPanelSpringDamping: CGFloat = 26
    public static let mediaMenuArtCrossfade: CFTimeInterval = 0.22
    public static let mediaMenuPanelBorderDark = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.12)
    public static let mediaMenuPanelBorderLight = NSColor(srgbRed: 0.0, green: 0.0, blue: 0.0, alpha: 0.12)
    public static func mediaMenuPanelBorder(dark: Bool) -> NSColor {
        dark ? mediaMenuPanelBorderDark : mediaMenuPanelBorderLight
    }
    public static let mediaEqBarCount: Int = 5
    public static let mediaEqWidth: CGFloat = 18
    public static let mediaEqHeight: CGFloat = 14
    public static let mediaEqBarWidth: CGFloat = 2.2
    public static let mediaEqBarGap: CGFloat = 1.75
    public static let mediaEqBarRadius: CGFloat = 1.1
    public static let mediaEqAnchorPoint = CGPoint(x: 0.5, y: 0.0)
    public static let mediaEqMinRatio: CGFloat = 0.22
    public static let mediaEqPausedRatios: [CGFloat] = [0.30, 0.55, 0.40, 0.65, 0.35]
    public static let mediaEqActiveRatios: [CGFloat] = [0.68, 1.0, 0.78, 0.92, 0.58]
    public static let mediaEqBarDurations: [CFTimeInterval] = [0.46, 0.38, 0.52, 0.41, 0.49]
    public static let mediaEqBarPhaseOffsets: [CFTimeInterval] = [0.0, 0.11, 0.24, 0.07, 0.18]
    public static var mediaMenuTitleFont: NSFont { NSFont.systemFont(ofSize: 13.5, weight: .bold) }
    public static var mediaMenuSubFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .regular) }
    public static var mediaMenuFooterFont: NSFont { NSFont.systemFont(ofSize: 11, weight: .medium) }

    public static func mediaBackdropAlpha(dark: Bool) -> CGFloat {
        dark ? mediaBackdropAlphaDark : mediaBackdropAlphaLight
    }

    public static func mediaScrimColors(dark: Bool) -> [CGColor] {
        dark
            ? [mediaScrimTopDark.cgColor, mediaScrimBottomDark.cgColor]
            : [mediaScrimTopLight.cgColor, mediaScrimBottomLight.cgColor]
    }
    public static let mediaVolumePercentScale: Double = 100.0
    public static let mediaZeroBorderWidth: CGFloat = 0
    public static let mediaHalfRadiusDivisor: CGFloat = 2
    public static let mediaSecondsPerMinute: Int = 60

    public static let mediaPlayingDot = NSColor(srgbRed: 0.220, green: 0.820, blue: 0.455, alpha: 1.0)
    public static let mediaPausedDot = NSColor(srgbRed: 0.960, green: 0.720, blue: 0.220, alpha: 1.0)
    public static let mediaIdleDot = NSColor(srgbRed: 0.520, green: 0.545, blue: 0.610, alpha: 0.65)
    public static let mediaFavoriteActive = NSColor(srgbRed: 0.960, green: 0.300, blue: 0.450, alpha: 1.0)
    public static let mediaPlayFillDark = NSColor(srgbRed: 0.953, green: 0.961, blue: 0.976, alpha: 1.0)
    public static let mediaPlayFillLight = NSColor(srgbRed: 0.086, green: 0.094, blue: 0.118, alpha: 1.0)
    public static let mediaPlayIconDark = NSColor(srgbRed: 0.055, green: 0.059, blue: 0.071, alpha: 1.0)
    public static let mediaPlayIconLight = NSColor(srgbRed: 0.980, green: 0.984, blue: 0.992, alpha: 1.0)
    public static let mediaArtworkShadowColor = NSColor(srgbRed: 0.0, green: 0.0, blue: 0.0, alpha: 1.0)

    public static func mediaPlayFill(dark: Bool) -> NSColor { dark ? mediaPlayFillDark : mediaPlayFillLight }
    public static func mediaPlayIcon(dark: Bool) -> NSColor { dark ? mediaPlayIconDark : mediaPlayIconLight }

    public static var mediaEyebrowFont: NSFont { NSFont.systemFont(ofSize: 10, weight: .semibold) }
    public static var mediaTitleFont: NSFont { NSFont.systemFont(ofSize: 17, weight: .semibold) }
    public static var mediaSubtitleFont: NSFont { NSFont.systemFont(ofSize: 12.5, weight: .regular) }
    public static var mediaHintFont: NSFont { NSFont.systemFont(ofSize: 10.5, weight: .regular) }
    public static var mediaPillFont: NSFont { NSFont.systemFont(ofSize: 11, weight: .medium) }
    public static var mediaVolumeFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .medium) }
    public static var mediaTimeFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 10.5, weight: .medium) }
    public static var mediaLyricsActiveFont: NSFont { NSFont.systemFont(ofSize: 15, weight: .semibold) }
    public static var mediaLyricsInactiveFont: NSFont { NSFont.systemFont(ofSize: 13.5, weight: .medium) }
    public static var mediaLyricsPlainFont: NSFont { NSFont.systemFont(ofSize: 13, weight: .regular) }

    public static func mediaSymbolConfig(pointSize: CGFloat, bold: Bool = true) -> NSImage.SymbolConfiguration {
        NSImage.SymbolConfiguration(pointSize: pointSize, weight: bold ? .semibold : .medium)
    }

    public static func countdownPillFill(tone: UInt32, dark: Bool) -> NSColor {
        RichUIColors.badgeForeground(tone: tone, dark: dark).withAlphaComponent(VisualPrimitiveMetrics.gaugeGlowAlpha)
    }

    // MARK: - Live Countdown Visual Primitive (API 1.14)
    public static let countdownCardHeight: CGFloat = 104
    public static let countdownBarHeight: CGFloat = 5
    public static let countdownBarRadius: CGFloat = 2.5
    public static let countdownTickInterval: TimeInterval = 1.0
    public static let countdownStackGap: CGFloat = 8
    public static let countdownHeaderGap: CGFloat = 6
    public static let countdownBadgePadH: CGFloat = 8
    public static let countdownBadgePadV: CGFloat = 3
    public static let countdownBadgeRadius: CGFloat = 5
    public static var countdownDigitFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 34, weight: .light) }
    public static var countdownTitleFont: NSFont { NSFont.systemFont(ofSize: 13.5, weight: .semibold) }
    public static var countdownSubFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .regular) }
    public static var countdownPillFont: NSFont { NSFont.systemFont(ofSize: 10, weight: .semibold) }

    // MARK: - PDF Studio (`pdf`)
    public static let pdfToolbarHeight: CGFloat = 46
    public static let pdfToolbarPadH: CGFloat = 14
    public static let pdfToolbarGap: CGFloat = 6
    public static let pdfSubBarHeight: CGFloat = 42
    public static let pdfThumbRailWidth: CGFloat = 148
    public static let pdfThumbCardWidth: CGFloat = 112
    public static let pdfThumbImageHeight: CGFloat = 142
    public static let pdfThumbPad: CGFloat = 12
    public static let pdfThumbGap: CGFloat = 10
    public static let pdfThumbRadius: CGFloat = 8
    public static let pdfButtonHeight: CGFloat = 28
    public static let pdfButtonRadius: CGFloat = 7
    public static let pdfButtonGlyphSize: CGFloat = 12.5
    public static let pdfDropZoneWidth: CGFloat = 460
    public static let pdfDropZoneHeight: CGFloat = 250
    public static let pdfDropZoneRadius: CGFloat = 16
    public static let pdfDropIconSize: CGFloat = 42
    public static let pdfDropBorderWidth: CGFloat = 1.5
    public static let pdfZoomStep: CGFloat = 1.2
    public static let pdfMinZoom: CGFloat = 0.25
    public static let pdfMaxZoom: CGFloat = 4.0
    public static let pdfRotateStepDegrees: Int = 90
    public static let pdfFullCircleDegrees: Int = 360
    public static let pdfStampFontSize: CGFloat = 40
    public static let pdfStampInsetX: CGFloat = 32
    public static let pdfStampBoxHeight: CGFloat = 64
    public static let pdfStampColor = NSColor(srgbRed: 0.90, green: 0.22, blue: 0.22, alpha: 0.36)
    public static let pdfCanvasDark = NSColor(srgbRed: 0.082, green: 0.086, blue: 0.106, alpha: 1.0)
    public static let pdfCanvasLight = NSColor(srgbRed: 0.910, green: 0.918, blue: 0.933, alpha: 1.0)
    public static let pdfDropFillDark = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.03)
    public static let pdfDropFillLight = NSColor(srgbRed: 0.0, green: 0.0, blue: 0.0, alpha: 0.03)
    public static let pdfDropBorderDark = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.14)
    public static let pdfDropBorderLight = NSColor(srgbRed: 0.0, green: 0.0, blue: 0.0, alpha: 0.14)
    public static func pdfPrimaryBtnText(dark: Bool) -> NSColor { mediaPlayIcon(dark: dark) }
    public static let pdfPrimaryBtnText = NSColor(srgbRed: 0.055, green: 0.059, blue: 0.071, alpha: 1.0)
    public static let pdfStampFieldWidth: CGFloat = 190
    public static let pdfMetaFieldWidth: CGFloat = 148

    public static func pdfCanvas(dark: Bool) -> NSColor { dark ? pdfCanvasDark : pdfCanvasLight }
    public static func pdfDropFill(dark: Bool) -> NSColor { dark ? pdfDropFillDark : pdfDropFillLight }
    public static func pdfDropBorder(dark: Bool) -> NSColor { dark ? pdfDropBorderDark : pdfDropBorderLight }

    public static var pdfToolbarFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .medium) }
    public static var pdfPageBadgeFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 11.5, weight: .semibold) }
    public static var pdfThumbNumberFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 10.5, weight: .medium) }
    public static var pdfDropTitleFont: NSFont { NSFont.systemFont(ofSize: 16, weight: .semibold) }
    public static var pdfDropSubFont: NSFont { NSFont.systemFont(ofSize: 12, weight: .regular) }
    public static var pdfStampFont: NSFont { NSFont.systemFont(ofSize: pdfStampFontSize, weight: .bold) }

    public static let pdfRecentRowHeight: CGFloat = 46
    public static let pdfRecentIconSize: CGFloat = 20
    public static let pdfRecentPadH: CGFloat = 12
    public static let pdfRecentRadius: CGFloat = 8
    public static let pdfRecentMaxItems: Int = 18
    public static let pdfRecentLeftRatio: CGFloat = 0.58
    public static let pdfPreviewThumbWidth: CGFloat = 220
    public static let pdfPreviewThumbHeight: CGFloat = 284
    public static let pdfExportScale: CGFloat = 2.0
    public static let pdfRangeFieldWidth: CGFloat = 180
    public static let pdfGoToFieldWidth: CGFloat = 96
    public static let pdfEmptyPad: CGFloat = 18
    public static let pdfPreviewCardPad: CGFloat = 16
    public static let pdfRecentScanDepth: Int = 2
    public static let pdfRecentDividerWidth: CGFloat = 1
    public static var pdfRecentHeaderFont: NSFont { NSFont.systemFont(ofSize: 10.5, weight: .semibold) }
    public static var pdfRecentTitleFont: NSFont { NSFont.systemFont(ofSize: 13, weight: .medium) }
    public static var pdfRecentSubFont: NSFont { NSFont.systemFont(ofSize: 11, weight: .regular) }
    public static var pdfRecentBadgeFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .medium) }
    public static var pdfSearchMatchFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .medium) }

    // MARK: - Mini Browser (`WebPanel`) Chrome
    public static let webNavBtnSize: CGFloat = 26
    public static let webNavBtnRadius: CGFloat = 6
    public static let webNavGap: CGFloat = 4
    public static let webNavGlyphSize: CGFloat = 12
    public static let webAddressMinWidth: CGFloat = 210
    public static let webAddressMaxWidth: CGFloat = 310
    public static let webAddressEditingWidth: CGFloat = 480
    public static let webNavDisabledAlpha: CGFloat = 0.34
    public static let webNavEnabledAlpha: CGFloat = 1.0
    public static let webZoomStep: CGFloat = 0.1
    public static let webMinZoom: CGFloat = 0.5
    public static let webMaxZoom: CGFloat = 2.0
    public static let webDefaultZoom: CGFloat = 1.0
    public static let webZoomPercentScale: CGFloat = 100.0
    public static let webZoomEpsilon: CGFloat = 0.01

    // MARK: - Native Plugin Connect Surface (e.g. Notion 1-Click OAuth & Inline Token)
    public static let connectMaxWidth: CGFloat = 360
    public static let connectIconBoxSize: CGFloat = 44
    public static let connectIconBoxRadius: CGFloat = 11
    public static let connectIconGlyphSize: CGFloat = 20
    public static let connectStackGap: CGFloat = 14
    public static let connectHeaderGap: CGFloat = 6
    public static let connectSectionGap: CGFloat = 20
    public static let connectButtonHeight: CGFloat = 36
    public static let connectButtonRadius: CGFloat = 9
    public static let connectFieldHeight: CGFloat = 34
    public static let connectFieldRadius: CGFloat = 9
    public static let connectFieldPadH: CGFloat = 11
    public static let connectInlineBtnHeight: CGFloat = 26
    public static let connectInlineBtnWidth: CGFloat = 58
    public static let connectInlineBtnRadius: CGFloat = 6
    public static let connectInlineBtnInset: CGFloat = 4
    public static let connectLinksGap: CGFloat = 14
    public static var connectMonogramFont: NSFont {
        NSFont(name: "Georgia-Bold", size: 22) ?? NSFont.systemFont(ofSize: 22, weight: .bold)
    }
    public static var connectTitleFont: NSFont { NSFont.systemFont(ofSize: 17, weight: .semibold) }
    public static var connectSubtitleFont: NSFont { NSFont.systemFont(ofSize: 12.5, weight: .regular) }
    public static var connectButtonFont: NSFont { NSFont.systemFont(ofSize: 13, weight: .semibold) }
    public static var connectInlineBtnFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .medium) }
    public static var connectCaptionFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .regular) }
}
