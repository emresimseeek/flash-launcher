import Foundation

/// 24-bit sRGB colour value with `HEX`, `RGB`, `HSL`, CSS variable formatting, and safe hex parsing.
public struct RgbColor: Equatable, Hashable, Sendable {
    public let r: UInt8
    public let g: UInt8
    public let b: UInt8

    public static let defaultForeground = RgbColor(r: 245, g: 239, b: 228)
    public static let defaultBackground = RgbColor(r: 11, g: 11, b: 11)

    public init(r: UInt8, g: UInt8, b: UInt8) {
        self.r = r
        self.g = g
        self.b = b
    }

    /// Formats as uppercase hexadecimal (`#RRGGBB`).
    public func formatHex() -> String {
        String(format: "#%02X%02X%02X", r, g, b)
    }

    /// Formats as CSS `rgb(r, g, b)`.
    public func formatRgb() -> String {
        "rgb(\(r), \(g), \(b))"
    }

    /// Formats as CSS `hsl(h, s%, l%)`.
    public func formatHsl() -> String {
        let rf = Double(r) / ColorLoupeMetrics.channelMax
        let gf = Double(g) / ColorLoupeMetrics.channelMax
        let bf = Double(b) / ColorLoupeMetrics.channelMax
        let maxC = max(rf, max(gf, bf))
        let minC = min(rf, min(gf, bf))
        let delta = maxC - minC
        let lightness = (maxC + minC) / ColorLoupeMetrics.two

        var hue = 0.0
        var saturation = 0.0
        if delta > ColorLoupeMetrics.epsilon {
            saturation =
                lightness > ColorLoupeMetrics.half
                ? delta / (ColorLoupeMetrics.two - maxC - minC)
                : delta / (maxC + minC)
            if abs(maxC - rf) < ColorLoupeMetrics.epsilon {
                hue = ((gf - bf) / delta) + (gf < bf ? ColorLoupeMetrics.six : 0)
            } else if abs(maxC - gf) < ColorLoupeMetrics.epsilon {
                hue = ((bf - rf) / delta) + ColorLoupeMetrics.two
            } else {
                hue = ((rf - gf) / delta) + ColorLoupeMetrics.four
            }
            hue *= ColorLoupeMetrics.hueSectorDegrees
        }

        var hInt = Int(hue.rounded()) % ColorLoupeMetrics.hueFullCircle
        if hInt < 0 {
            hInt += ColorLoupeMetrics.hueFullCircle
        }
        let sInt = Int((saturation * ColorLoupeMetrics.percentScale).rounded())
        let lInt = Int((lightness * ColorLoupeMetrics.percentScale).rounded())
        return "hsl(\(hInt), \(sInt)%, \(lInt)%)"
    }

    /// Formats as a CSS custom property declaration (`--flash-color: #RRGGBB;`).
    public func formatCssVar(name: String = "flash-color") -> String {
        let cleanName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let token = cleanName.isEmpty ? "flash-color" : cleanName
        return "--\(token): \(formatHex());"
    }

    /// Safely parses `#RGB`, `RGB`, `#RRGGBB`, or `RRGGBB` into an `RgbColor`, returning `nil` on invalid input.
    public static func parseHex(_ raw: String) -> RgbColor? {
        var trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.hasPrefix("#") {
            trimmed.removeFirst()
        }
        let chars = Array(trimmed)
        let expanded: String
        if chars.count == 3 {
            expanded = String([chars[0], chars[0], chars[1], chars[1], chars[2], chars[2]])
        } else if chars.count == 6 {
            expanded = trimmed
        } else {
            return nil
        }
        guard expanded.allSatisfy({ $0.isHexDigit }), let value = UInt32(expanded, radix: 16) else {
            return nil
        }
        let r = UInt8((value >> 16) & 0xFF)
        let g = UInt8((value >> 8) & 0xFF)
        let b = UInt8(value & 0xFF)
        return RgbColor(r: r, g: g, b: b)
    }
}

/// Output copy/display format for sampled colours.
public enum ColorLoupeFormat: String, CaseIterable, Equatable, Sendable {
    case hex
    case rgb
    case hsl

    public var label: String {
        switch self {
        case .hex: "HEX"
        case .rgb: "RGB"
        case .hsl: "HSL"
        }
    }

    public var next: ColorLoupeFormat {
        switch self {
        case .hex: .rgb
        case .rgb: .hsl
        case .hsl: .hex
        }
    }
}

/// W3C WCAG 2.1 contrast conformance grade.
public enum WcagLevel: String, Equatable, Sendable {
    case fail
    case aaLarge
    case aa
    case aaa

    public var badgeText: String {
        switch self {
        case .aaa: "AAA"
        case .aa: "AA"
        case .aaLarge: "AA Large"
        case .fail: "Fail"
        }
    }
}

/// Computed WCAG 2.1 contrast ratio (`1.00...21.00`) and conformance level.
public struct WcagContrastResult: Equatable, Sendable {
    public let ratio: Double
    public let level: WcagLevel

    public var badgeText: String {
        level.badgeText
    }

    public init(ratio: Double, level: WcagLevel) {
        self.ratio = ratio
        self.level = level
    }

    /// Formats as `"21.00:1 AAA"`.
    public func formatLine() -> String {
        String(format: "%.2f:1 %@", ratio, badgeText)
    }
}

/// Which slot receives the next sampled screen colour.
public enum ColorLoupePickTarget: String, Equatable, Sendable {
    case active
    case foreground
    case background
}

/// Immutable value snapshot rendered by the floating Color Loupe panel and observed by `AppModel`.
public struct ColorLoupeSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let format: ColorLoupeFormat
    public let activeColor: RgbColor
    public let formattedActiveColor: String
    public let foreground: RgbColor
    public let background: RgbColor
    public let contrast: WcagContrastResult
    public let history: [RgbColor]

    public init(
        isShown: Bool,
        format: ColorLoupeFormat,
        activeColor: RgbColor,
        formattedActiveColor: String,
        foreground: RgbColor,
        background: RgbColor,
        contrast: WcagContrastResult,
        history: [RgbColor]
    ) {
        self.isShown = isShown
        self.format = format
        self.activeColor = activeColor
        self.formattedActiveColor = formattedActiveColor
        self.foreground = foreground
        self.background = background
        self.contrast = contrast
        self.history = history
    }
}

/// Platform driver seam for the floating Space Black Matte contrast panel and zero-permission `NSColorSampler`.
@MainActor
public protocol ColorLoupeDriver: AnyObject {
    var isShown: Bool { get }
    var onPickTarget: (@MainActor (ColorLoupePickTarget) -> Void)? { get set }
    var onCopyActive: (@MainActor () -> Void)? { get set }
    var onCycleFormat: (@MainActor () -> Void)? { get set }
    var onSwapPair: (@MainActor () -> Void)? { get set }
    var onSelectHistory: (@MainActor (RgbColor) -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func show(snapshot: ColorLoupeSnapshot)
    func update(snapshot: ColorLoupeSnapshot)
    func hide()
    func sampleScreenColor(completion: @escaping @MainActor (RgbColor?) -> Void)
}

/// Pure Swift `@MainActor` colour formatter, W3C WCAG 2.1 contrast calculator, and RAM-only history model.
@MainActor
public final class ColorLoupeModel {
    public private(set) var format: ColorLoupeFormat = .hex
    public private(set) var activeColor: RgbColor = RgbColor.defaultForeground
    public private(set) var foreground: RgbColor = RgbColor.defaultForeground
    public private(set) var background: RgbColor = RgbColor.defaultBackground
    public private(set) var history: [RgbColor] = []

    public init() {}

    /// Computes W3C WCAG 2.1 relative luminance (`0...1`) for an sRGB colour.
    public static func relativeLuminance(_ color: RgbColor) -> Double {
        let r = linearize(channel: color.r)
        let g = linearize(channel: color.g)
        let b = linearize(channel: color.b)
        return ColorLoupeMetrics.lumWeightR * r
            + ColorLoupeMetrics.lumWeightG * g
            + ColorLoupeMetrics.lumWeightB * b
    }

    /// Computes W3C WCAG 2.1 contrast ratio (`1.00...21.00`) between two sRGB colours.
    public static func contrastRatio(foreground: RgbColor, background: RgbColor) -> Double {
        let l1 = relativeLuminance(foreground)
        let l2 = relativeLuminance(background)
        let lighter = max(l1, l2)
        let darker = min(l1, l2)
        return (lighter + ColorLoupeMetrics.contrastOffset) / (darker + ColorLoupeMetrics.contrastOffset)
    }

    /// Evaluates WCAG 2.1 conformance (`AAA`, `AA`, `AA Large`, `Fail`) between `foreground` and `background`.
    public static func evaluateWcag(foreground: RgbColor, background: RgbColor) -> WcagContrastResult {
        let ratio = contrastRatio(foreground: foreground, background: background)
        let level: WcagLevel
        if ratio >= ColorLoupeMetrics.wcagAaaMin {
            level = .aaa
        } else if ratio >= ColorLoupeMetrics.wcagAaMin {
            level = .aa
        } else if ratio >= ColorLoupeMetrics.wcagAaLargeMin {
            level = .aaLarge
        } else {
            level = .fail
        }
        return WcagContrastResult(ratio: ratio, level: level)
    }

    /// Formats `color` according to `format`.
    public static func formatColor(_ color: RgbColor, format: ColorLoupeFormat) -> String {
        switch format {
        case .hex: color.formatHex()
        case .rgb: color.formatRgb()
        case .hsl: color.formatHsl()
        }
    }

    /// Active colour formatted in the selected display/copy format.
    public var formattedActiveColor: String {
        Self.formatColor(activeColor, format: format)
    }

    /// Live WCAG 2.1 contrast result for the pinned Foreground / Background pair.
    public var contrast: WcagContrastResult {
        Self.evaluateWcag(foreground: foreground, background: background)
    }

    /// Concise status summary (`"#F5EFE4 · 17.56:1 AAA"`).
    public var summaryText: String {
        "\(formattedActiveColor) \u{00B7} \(contrast.formatLine())"
    }

    /// Returns an immutable snapshot of the current model state.
    public func snapshot(isShown: Bool) -> ColorLoupeSnapshot {
        ColorLoupeSnapshot(
            isShown: isShown,
            format: format,
            activeColor: activeColor,
            formattedActiveColor: formattedActiveColor,
            foreground: foreground,
            background: background,
            contrast: contrast,
            history: history
        )
    }

    /// Records a sampled colour into the active slot (and optionally pins FG/BG) and updates RAM history.
    public func pickColor(_ color: RgbColor, target: ColorLoupePickTarget = .active) {
        activeColor = color
        switch target {
        case .active:
            break
        case .foreground:
            foreground = color
        case .background:
            background = color
        }
        recordHistory(color)
    }

    /// Pins `color` as the contrast foreground and records it in history.
    public func pinForeground(_ color: RgbColor) {
        foreground = color
        activeColor = color
        recordHistory(color)
    }

    /// Pins `color` as the contrast background and records it in history.
    public func pinBackground(_ color: RgbColor) {
        background = color
        activeColor = color
        recordHistory(color)
    }

    /// Swaps the pinned foreground and background colours.
    public func swapContrastPair() {
        let oldForeground = foreground
        foreground = background
        background = oldForeground
    }

    /// Cycles the active output format (`HEX -> RGB -> HSL -> HEX`).
    @discardableResult
    public func cycleFormat() -> ColorLoupeFormat {
        format = format.next
        return format
    }

    /// Sets the active output format explicitly.
    public func setFormat(_ newFormat: ColorLoupeFormat) {
        format = newFormat
    }

    /// Inserts `color` at the front of the deduplicated RAM-only history, capped at `8` entries.
    public func recordHistory(_ color: RgbColor) {
        history.removeAll { $0 == color }
        history.insert(color, at: 0)
        if history.count > ColorLoupeMetrics.maxHistory {
            history.removeLast(history.count - ColorLoupeMetrics.maxHistory)
        }
    }

    private static func linearize(channel: UInt8) -> Double {
        let s = Double(channel) / ColorLoupeMetrics.channelMax
        if s <= ColorLoupeMetrics.srgbLinearThreshold {
            return s / ColorLoupeMetrics.srgbLinearDivisor
        }
        return pow(
            (s + ColorLoupeMetrics.srgbGammaOffset) / ColorLoupeMetrics.srgbGammaDivisor,
            ColorLoupeMetrics.srgbGammaExponent
        )
    }
}
