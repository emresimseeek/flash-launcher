import AppKit
import CoreGraphics

/// Design tokens, geometry, and colour ramps for API 1.14 composable native visual primitives.
/// Centralized under `Design/` so `cargo xtask ui-values` validates every literal cleanly.
public enum VisualPrimitiveMetrics {
    // MARK: - Translucent Glass Surface & Hairline System
    public static let glassRadius: CGFloat = 12
    public static let glassBorderWidth: CGFloat = 1
    public static let glassSelectedBorderWidth: CGFloat = 1.25
    public static let hairlineThickness: CGFloat = 1

    public static let glassFillDark = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.036)
    public static let glassFillLight = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.032)
    public static let glassFillSelectedDark = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.075)
    public static let glassFillSelectedLight = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.068)
    public static let glassBorderDark = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.085)
    public static let glassBorderLight = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.095)
    public static let glassBorderSelectedDark = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.24)
    public static let glassBorderSelectedLight = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.24)
    public static let glassHairlineDark = NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.075)
    public static let glassHairlineLight = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.085)

    public static func glassFill(dark: Bool, selected: Bool) -> NSColor {
        if selected { return dark ? glassFillSelectedDark : glassFillSelectedLight }
        return dark ? glassFillDark : glassFillLight
    }

    public static func glassBorder(dark: Bool, selected: Bool) -> NSColor {
        if selected { return dark ? glassBorderSelectedDark : glassBorderSelectedLight }
        return dark ? glassBorderDark : glassBorderLight
    }

    public static func glassHairline(dark: Bool) -> NSColor {
        dark ? glassHairlineDark : glassHairlineLight
    }

    // MARK: - Telemetry Strip (unified top metric bar)
    public static let telemetryStripHeight: CGFloat = 68
    public static let telemetryCellPadH: CGFloat = 14
    public static let telemetryCellPadV: CGFloat = 10
    public static let telemetryIconSize: CGFloat = 13
    public static let telemetryLabelGap: CGFloat = 5
    public static let telemetryValueGap: CGFloat = 4
    public static var telemetryLabelFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .medium) }
    public static var telemetryValueFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 19, weight: .semibold) }

    // MARK: - Atmospheric Borderless Hero (Apple Weather)
    public static let atmosphericHeroHeight: CGFloat = 86
    public static let atmosphericHeroPadH: CGFloat = 6
    public static let atmosphericHeroPadV: CGFloat = 6
    public static let atmosphericHeroIconSize: CGFloat = 38
    public static var atmosphericHeroCityFont: NSFont { NSFont.systemFont(ofSize: 22, weight: .semibold) }
    public static var atmosphericHeroSubFont: NSFont { NSFont.systemFont(ofSize: 13, weight: .regular) }
    public static var atmosphericHeroTempFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 46, weight: .light) }
    public static let atmosphericHeroTracking: CGFloat = -0.6

    // MARK: - Gauge (Ookla 1:1 240-degree precision speedometer)
    public static let gaugeWidth: CGFloat = 344
    public static let gaugeHeight: CGFloat = 256
    public static let gaugeCardHeight: CGFloat = 264
    public static let gaugeStrokeWidth: CGFloat = 13
    public static let gaugeGlowExtraWidth: CGFloat = 8
    public static let gaugeGlowAlpha: CGFloat = 0.22
    public static let gaugeStartAngleDeg: CGFloat = 210
    public static let gaugeSweepDeg: CGFloat = 240
    public static let gaugeRadiusInset: CGFloat = 18
    public static let gaugeCenterYOffset: CGFloat = 122
    public static let gaugeTickOuterInset: CGFloat = 12
    public static let gaugeTickMajorLength: CGFloat = 7
    public static let gaugeTickMinorLength: CGFloat = 4
    public static let gaugeTickMajorWidth: CGFloat = 1.5
    public static let gaugeTickMinorWidth: CGFloat = 1
    public static let gaugeTickMajorAlpha: CGFloat = 0.34
    public static let gaugeTickMinorAlpha: CGFloat = 0.14
    public static let gaugeMinorSubdivisions: Int = 3
    public static let gaugeLabelInset: CGFloat = 31
    public static let gaugeNeedleTipClearance: CGFloat = 44
    public static let gaugeNeedleBaseHalfWidth: CGFloat = 3.2
    public static let gaugeNeedleTipHalfWidth: CGFloat = 0.8
    public static let gaugeNeedleTailLength: CGFloat = 12
    public static let gaugeHubOuterRadius: CGFloat = 9
    public static let gaugeHubInnerRadius: CGFloat = 4.5
    public static let gaugeHubHaloAlpha: CGFloat = 0.28
    public static let gaugeSegments: Int = 120
    public static let gaugeSpeedTicks: [String] = ["0", "5", "10", "50", "100", "250", "500", "750", "1000"]
    public static var gaugeNumberFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 36, weight: .bold) }
    public static var gaugeUnitFont: NSFont { NSFont.systemFont(ofSize: 12.5, weight: .semibold) }
    public static var gaugeLabelFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .regular) }
    public static var gaugeTickFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .medium) }
    public static let gaugeNumberBottomY: CGFloat = 38
    public static let gaugeUnitBottomY: CGFloat = 21
    public static let gaugeCaptionBottomY: CGFloat = 3
    public static let gaugeNumberTracking: CGFloat = -0.8

    // MARK: - Range bar (Apple Weather temperature / UV capsule)
    public static let rangeTrackHeight: CGFloat = 5
    public static let rangeCornerRadius: CGFloat = 2.5
    public static let rangeLabelWidth: CGFloat = 34
    public static let rangeRowHeight: CGFloat = 32
    public static let rangeDayColumnWidth: CGFloat = 86
    public static let rangeIconSize: CGFloat = 18
    public static let rangePrecipWidth: CGFloat = 34
    public static var rangeLabelFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 12.5, weight: .medium) }
    public static var rangeDayFont: NSFont { NSFont.systemFont(ofSize: 13, weight: .medium) }
    public static var rangePrecipFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .semibold) }
    public static let rangeCardRowInsetH: CGFloat = 14
    public static let rangeCardRowInsetV: CGFloat = 3

    // MARK: - Compass (Apple Weather 360-degree wind rose)
    public static let compassSize: CGFloat = 104
    public static let compassCardHeight: CGFloat = 142
    public static let compassStrokeWidth: CGFloat = 1.5
    public static let compassTickCount: Int = 36
    public static let compassTickMajorStep: Int = 9
    public static let compassTickMajorLen: CGFloat = 6
    public static let compassTickMinorLen: CGFloat = 3
    public static let compassCardinalInset: CGFloat = 15
    public static let compassPointerSize: CGFloat = 7
    public static let compassPointerInset: CGFloat = 2
    public static var compassCardinalFont: NSFont { NSFont.systemFont(ofSize: 9.5, weight: .semibold) }
    public static var compassSpeedFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 15, weight: .bold) }
    public static var compassSublabelFont: NSFont { NSFont.systemFont(ofSize: 10.5, weight: .medium) }
    public static let compassCenterOffsetY: CGFloat = 7

    // MARK: - Semicircular Arc (UV Index spectrum gauge)
    public static let arcWidth: CGFloat = 146
    public static let arcHeight: CGFloat = 94
    public static let arcStrokeWidth: CGFloat = 7
    public static let arcSegments: Int = 48
    public static let arcDotRadius: CGFloat = 5.5
    public static let arcDotBorderWidth: CGFloat = 2
    public static let arcCenterBottomY: CGFloat = 14
    public static let arcTrackAlpha: CGFloat = 0.24
    public static var arcValueFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 24, weight: .bold) }
    public static var arcCategoryFont: NSFont { NSFont.systemFont(ofSize: 11, weight: .medium) }
    public static let arcValueBottomY: CGFloat = 26
    public static let arcCategoryBottomY: CGFloat = 10

    // MARK: - Horizontal Strip (Apple Weather hourly outlook)
    public static let stripHeight: CGFloat = 78
    public static let stripCardHeight: CGFloat = 106
    public static let stripItemMinWidth: CGFloat = 52
    public static let stripItemSpacing: CGFloat = 2
    public static let stripCornerRadius: CGFloat = 9
    public static let stripIconSize: CGFloat = 20
    public static let stripNowFillAlpha: CGFloat = 0.08
    public static var stripLabelFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .medium) }
    public static var stripNowLabelFont: NSFont { NSFont.systemFont(ofSize: 11.5, weight: .semibold) }
    public static var stripValueFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 13.5, weight: .semibold) }

    // MARK: - Block Progress Header & Visual Card Container
    public static let blockProgressHeight: CGFloat = 22
    public static let blockProgressBarHeight: CGFloat = 3.5
    public static let visualCardMinHeight: CGFloat = 134
    public static let backdropGradientHeight: CGFloat = 260
    public static let backdropStartPoint = CGPoint(x: 0.5, y: 1)
    public static let backdropEndPoint = CGPoint(x: 0.5, y: 0)
    public static var clearColor: NSColor { NSColor.clear }

    // MARK: - Contrast Preview Card
    public static let contrastHeight: CGFloat = 72
    public static let contrastCornerRadius: CGFloat = 10
    public static var contrastSampleFont: NSFont { NSFont.systemFont(ofSize: 24, weight: .bold) }
    public static var contrastRatioFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .semibold) }
    public static var contrastBadgeFont: NSFont { NSFont.systemFont(ofSize: 10, weight: .bold) }
    public static let contrastPadding: CGFloat = 10

    // MARK: - Timeline & Countdown
    public static let timelineHeight: CGFloat = 32
    public static let timelineTrackHeight: CGFloat = 5
    public static var countdownFont: NSFont { NSFont.monospacedDigitSystemFont(ofSize: 20, weight: .bold) }
    public static var countdownLabelFont: NSFont { NSFont.systemFont(ofSize: 11, weight: .medium) }

    // MARK: - Shared Spacing & Geometry Constants
    public static let insetXS: CGFloat = 4
    public static let insetS: CGFloat = 8
    public static let insetM: CGFloat = 12
    public static let dividerAlpha: CGFloat = 0.14
    public static let trackAlpha: CGFloat = 0.14
    public static let backdropTintAlpha: CGFloat = 0.26
    public static var trackColor: NSColor { FlashColor.textSecondary.withAlphaComponent(trackAlpha) }
    public static let arcStartDeg: CGFloat = 180
    public static let arcSweepDeg: CGFloat = 180
    public static let compassNorthDeg: CGFloat = 90
    public static let fullCircleDeg: CGFloat = 360
    public static let halfFraction: CGFloat = 0.5
    public static let permilleDenom: CGFloat = 1000
    public static let decidegDenom: CGFloat = 10
    public static let degToRad: CGFloat = .pi / 180.0
    public static let countdownRoundUpMs: Int64 = 999
    public static let msPerSecond: Int64 = 1000
    public static let secondsPerHour: Int64 = 3600
    public static let secondsPerMinute: Int64 = 60

    // MARK: - Semantic Palettes (tokenized hexes)
    public static let downloadCyan = NSColor(srgbRed: 0.133, green: 0.827, blue: 0.933, alpha: 1.0)  // #22D3EE
    public static let uploadViolet = NSColor(srgbRed: 0.659, green: 0.333, blue: 0.969, alpha: 1.0)  // #A855F7
    public static let rainSkyBlue = NSColor(srgbRed: 0.220, green: 0.741, blue: 0.973, alpha: 1.0)  // #38BDF8
    public static let sunGold = NSColor(srgbRed: 0.980, green: 0.800, blue: 0.082, alpha: 1.0)  // #FACC15
    public static let cloudSilver = NSColor(srgbRed: 0.886, green: 0.910, blue: 0.941, alpha: 1.0)  // #E2E8F0
    public static let nightIndigo = NSColor(srgbRed: 0.647, green: 0.706, blue: 0.988, alpha: 1.0)  // #A5B4FC
    public static let needleLight = NSColor(srgbRed: 0.973, green: 0.980, blue: 0.988, alpha: 0.96)

    public static let downloadRamp: [NSColor] = [
        NSColor(srgbRed: 0.055, green: 0.647, blue: 0.914, alpha: 1.0),  // #0EA5E9
        downloadCyan,
        NSColor(srgbRed: 0.290, green: 0.871, blue: 0.502, alpha: 1.0),  // #4ADE80
    ]

    public static let uploadRamp: [NSColor] = [
        NSColor(srgbRed: 0.486, green: 0.227, blue: 0.929, alpha: 1.0),  // #7C3AED
        uploadViolet,
        NSColor(srgbRed: 0.910, green: 0.475, blue: 0.976, alpha: 1.0),  // #E879F9
    ]

    public static let warmRamp: [NSColor] = [
        rainSkyBlue,
        sunGold,
        NSColor(srgbRed: 0.976, green: 0.451, blue: 0.086, alpha: 1.0),  // #F97316
    ]

    public static let uvSpectrum: [NSColor] = [
        NSColor(srgbRed: 0.290, green: 0.871, blue: 0.502, alpha: 1.0),  // Low green
        sunGold,  // Moderate yellow
        NSColor(srgbRed: 0.976, green: 0.451, blue: 0.086, alpha: 1.0),  // High orange
        NSColor(srgbRed: 0.937, green: 0.267, blue: 0.267, alpha: 1.0),  // Very High red
        uploadViolet,  // Extreme violet
    ]

    public static func rampColor(tone: UInt32, t: CGFloat) -> NSColor {
        let stops: [NSColor] =
            switch tone {
            case 5: uploadRamp
            case 3, 6: warmRamp
            default: downloadRamp
            }
        return sampleStops(stops, t: t)
    }

    public static func rampGlowColor(tone: UInt32, t: CGFloat) -> NSColor {
        rampColor(tone: tone, t: t).withAlphaComponent(gaugeGlowAlpha)
    }

    public static func hubHaloColor(tone: UInt32, t: CGFloat) -> NSColor {
        rampColor(tone: tone, t: t).withAlphaComponent(gaugeHubHaloAlpha)
    }

    public static func tickStrokeColor(isMajor: Bool) -> NSColor {
        FlashColor.textSecondary.withAlphaComponent(isMajor ? gaugeTickMajorAlpha : gaugeTickMinorAlpha)
    }

    public static func uvColor(t: CGFloat) -> NSColor {
        sampleStops(uvSpectrum, t: t)
    }

    public static func uvTrackColor(t: CGFloat) -> NSColor {
        uvColor(t: t).withAlphaComponent(arcTrackAlpha)
    }

    private static func sampleStops(_ stops: [NSColor], t: CGFloat) -> NSColor {
        guard stops.count >= 2 else { return stops.first ?? downloadCyan }
        let clamped = min(max(t, 0), 1)
        let scaled = clamped * CGFloat(stops.count - 1)
        let lo = min(Int(scaled), stops.count - 2)
        let frac = scaled - CGFloat(lo)
        return stops[lo].blended(withFraction: frac, of: stops[lo + 1]) ?? stops[lo + 1]
    }

    /// Semantic icon color matching domain meaning (cyan download, violet upload, multicolor weather).
    public static func telemetryAccentColor(icon: String, tone: UInt32, dark: Bool) -> NSColor {
        switch icon.lowercased() {
        case "download": downloadCyan
        case "upload": uploadViolet
        case "wind", "drop", "humidity": rainSkyBlue
        default:
            switch tone {
            case 5: uploadViolet
            case 2: downloadRamp[2]
            case 3, 6: sunGold
            default: FlashColor.textPrimary
            }
        }
    }

    /// Creates a crisp multicolor/palette SF Symbol image for weather and instrument icons.
    public static func styledSymbol(for token: String, pointSize: CGFloat, fallbackTint: NSColor) -> NSImage? {
        guard let name = RichUISymbols.symbolName(for: token),
            let base = NSImage(systemSymbolName: name, accessibilityDescription: nil)
        else { return nil }

        let sizeConfig = NSImage.SymbolConfiguration(pointSize: pointSize, weight: .medium)
        let lowered = token.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let colorConfig: NSImage.SymbolConfiguration
        switch lowered {
        case "sun", "clear", "clear-day":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [sunGold])
        case "moon", "clear-night":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [nightIndigo, sunGold])
        case "partly-cloudy", "cloud-sun":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [cloudSilver, sunGold])
        case "cloud", "cloudy", "fog":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [cloudSilver])
        case "drizzle", "rain":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [cloudSilver, rainSkyBlue])
        case "snow":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [cloudSilver, downloadCyan])
        case "storm", "thunder":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [cloudSilver, sunGold, rainSkyBlue])
        case "wind":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [rainSkyBlue])
        case "uv", "sun-uv":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [sunGold])
        case "drop", "humidity":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [rainSkyBlue])
        case "download":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [downloadCyan])
        case "upload":
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [uploadViolet])
        default:
            colorConfig = NSImage.SymbolConfiguration(paletteColors: [fallbackTint])
        }
        return base.withSymbolConfiguration(sizeConfig.applying(colorConfig)) ?? base
    }

    public static func backdropTint(tokenId: UInt32) -> NSColor? {
        switch tokenId {
        case 1: NSColor(srgbRed: 0.145, green: 0.560, blue: 0.920, alpha: backdropTintAlpha)  // clear-day
        case 2: NSColor(srgbRed: 0.140, green: 0.210, blue: 0.480, alpha: backdropTintAlpha)  // clear-night
        case 3: NSColor(srgbRed: 0.300, green: 0.420, blue: 0.560, alpha: backdropTintAlpha)  // cloudy
        case 4: NSColor(srgbRed: 0.150, green: 0.340, blue: 0.540, alpha: backdropTintAlpha)  // rain
        case 5: NSColor(srgbRed: 0.520, green: 0.720, blue: 0.900, alpha: backdropTintAlpha)  // snow
        case 6: NSColor(srgbRed: 0.310, green: 0.200, blue: 0.520, alpha: backdropTintAlpha)  // storm
        case 7: NSColor(srgbRed: 0.055, green: 0.420, blue: 0.560, alpha: 0.14)  // studio cyan vignette
        case 8: FlashColor.accentFill.withAlphaComponent(backdropTintAlpha)  // accent
        default: nil
        }
    }

    public static func parseHexColor(_ hex: String) -> NSColor? {
        let raw = hex.hasPrefix("#") ? String(hex.dropFirst()) : hex
        guard raw.count == 6, let rgb = UInt32(raw, radix: 16) else { return nil }
        let r = CGFloat((rgb >> 16) & 0xFF) / 255.0
        let g = CGFloat((rgb >> 8) & 0xFF) / 255.0
        let b = CGFloat(rgb & 0xFF) / 255.0
        return NSColor(srgbRed: r, green: g, blue: b, alpha: 1.0)
    }
}
