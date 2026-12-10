import CoreGraphics
import Foundation

/// Immutable state snapshot pushed to the floating teleprompter panel and `AppModel`.
public struct TeleprompterSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let isPlaying: Bool
    public let script: String
    public let wordCount: Int
    public let characterCount: Int
    public let speedPtPerSec: CGFloat
    public let fontSizePt: CGFloat
    public let opacity: CGFloat
    public let scrollOffsetPt: CGFloat
    public let maxScrollOffsetPt: CGFloat
    public let progress01: Double
    public let estimatedRemainingSeconds: Int
    public let estimatedRemainingFormatted: String
    public let justFinished: Bool

    public init(
        isShown: Bool,
        isPlaying: Bool,
        script: String,
        wordCount: Int,
        characterCount: Int,
        speedPtPerSec: CGFloat,
        fontSizePt: CGFloat,
        opacity: CGFloat,
        scrollOffsetPt: CGFloat,
        maxScrollOffsetPt: CGFloat,
        progress01: Double,
        estimatedRemainingSeconds: Int,
        estimatedRemainingFormatted: String,
        justFinished: Bool
    ) {
        self.isShown = isShown
        self.isPlaying = isPlaying
        self.script = script
        self.wordCount = wordCount
        self.characterCount = characterCount
        self.speedPtPerSec = speedPtPerSec
        self.fontSizePt = fontSizePt
        self.opacity = opacity
        self.scrollOffsetPt = scrollOffsetPt
        self.maxScrollOffsetPt = maxScrollOffsetPt
        self.progress01 = progress01
        self.estimatedRemainingSeconds = estimatedRemainingSeconds
        self.estimatedRemainingFormatted = estimatedRemainingFormatted
        self.justFinished = justFinished
    }
}

/// Platform driver seam for the top-center webcam-aligned teleprompter HUD and active-only scroll timer.
@MainActor
public protocol TeleprompterDriver: AnyObject {
    var isShown: Bool { get }
    var isScrollingTimerRunning: Bool { get }
    var onTick: (@MainActor () -> Void)? { get set }
    var onTogglePlayPause: (@MainActor () -> Void)? { get set }
    var onAdjustSpeed: (@MainActor (CGFloat) -> Void)? { get set }
    var onAdjustFontSize: (@MainActor (CGFloat) -> Void)? { get set }
    var onReset: (@MainActor () -> Void)? { get set }
    var onPasteScript: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }
    var onMetricsChanged: (@MainActor (_ contentHeightPt: CGFloat, _ viewportHeightPt: CGFloat) -> Void)? { get set }

    func showOrUpdate(snapshot: TeleprompterSnapshot)
    func hide()
    func tearDown()
}

/// Pure Swift teleprompter scrolling engine with monotonic ticks, strict speed/font/opacity clamps,
/// reading-time estimates, and concealed-clipboard detection. Never logs script content.
@MainActor
public final class TeleprompterModel {
    public private(set) var script = ""
    public private(set) var wordCount = 0
    public private(set) var characterCount = 0
    public private(set) var isPlaying = false
    public private(set) var speedPtPerSec: CGFloat = TeleprompterMetrics.defaultSpeedPtPerSec
    public private(set) var fontSizePt: CGFloat = TeleprompterMetrics.defaultFontSizePt
    public private(set) var opacity: CGFloat = TeleprompterMetrics.defaultOpacity
    public private(set) var scrollOffsetPt: CGFloat = 0
    public private(set) var contentHeightPt: CGFloat = 0
    public private(set) var viewportHeightPt: CGFloat = 0
    private var lastTickMs: Int64 = 0

    public init() {}

    /// Maximum scrollable vertical offset (`max(0, contentHeightPt - viewportHeightPt)`).
    public var maxScrollOffsetPt: CGFloat {
        max(0, contentHeightPt - viewportHeightPt)
    }

    /// Scroll progress clamped strictly to `0...1`.
    public var progress01: Double {
        let maxOffset = maxScrollOffsetPt
        guard maxOffset > 0 else { return TeleprompterMetrics.unitZero }
        return min(
            max(Double(scrollOffsetPt / maxOffset), TeleprompterMetrics.unitZero),
            TeleprompterMetrics.unitFull
        )
    }

    /// Estimated remaining seconds based on remaining scroll distance or word count.
    public var estimatedRemainingSeconds: Int {
        let maxOffset = maxScrollOffsetPt
        if maxOffset > 0, speedPtPerSec > 0 {
            let remainingPt = Double(max(0, maxOffset - scrollOffsetPt))
            return Int(ceil(remainingPt / Double(speedPtPerSec)))
        }
        guard wordCount > 0 else { return 0 }
        let seconds =
            (Double(wordCount) * TeleprompterMetrics.secondsPerMinuteDouble)
            / TeleprompterMetrics.estimatedWordsPerMinute
        return max(1, Int(ceil(seconds)))
    }

    /// Concise status summary for the menu bar without ever exposing script text.
    public var summaryText: String {
        if isPlaying {
            return "Teleprompter \u{00B7} Playing"
        }
        if wordCount > 0 {
            let label = wordCount == 1 ? "1 word" : "\(wordCount) words"
            return "Teleprompter \u{00B7} \(label)"
        }
        return "Teleprompter \u{00B7} Ready"
    }

    /// Clamps scroll speed strictly to `20...200 pt/s`.
    public static func clampSpeed(_ value: CGFloat) -> CGFloat {
        guard value.isFinite else { return TeleprompterMetrics.defaultSpeedPtPerSec }
        return min(
            max(value, TeleprompterMetrics.minSpeedPtPerSec),
            TeleprompterMetrics.maxSpeedPtPerSec
        )
    }

    /// Clamps script font size strictly to `14...32 pt`.
    public static func clampFontSize(_ value: CGFloat) -> CGFloat {
        guard value.isFinite else { return TeleprompterMetrics.defaultFontSizePt }
        return min(
            max(value, TeleprompterMetrics.minFontSizePt),
            TeleprompterMetrics.maxFontSizePt
        )
    }

    /// Clamps HUD background opacity strictly to `0.65...0.98`.
    public static func clampOpacity(_ value: CGFloat) -> CGFloat {
        guard value.isFinite else { return TeleprompterMetrics.defaultOpacity }
        return min(
            max(value, TeleprompterMetrics.minOpacity),
            TeleprompterMetrics.maxOpacity
        )
    }

    /// Counts whitespace-delimited words in `text`.
    public static func countWords(_ text: String) -> Int {
        text.split(whereSeparator: \.isWhitespace).count
    }

    /// Formats non-negative seconds as `MM:SS`.
    public static func formatTime(seconds: Int) -> String {
        let safe = max(0, seconds)
        let mins = safe / TeleprompterMetrics.secondsPerMinute
        let secs = safe % TeleprompterMetrics.secondsPerMinute
        let minText = mins < 10 ? "0\(mins)" : "\(mins)"
        let secText = secs < 10 ? "0\(secs)" : "\(secs)"
        return "\(minText):\(secText)"
    }

    /// Returns true when pasteboard item types mark confidential or password-manager content
    /// (`org.nspasteboard.ConcealedType` or legacy secret markers via `ClipMarkers`).
    public static func isConcealedPasteboard(types: [String]) -> Bool {
        if types.contains(ClipMarkers.concealed) {
            return true
        }
        switch ClipMarkers.skipReason([types]) {
        case .concealed, .legacy:
            return true
        default:
            return false
        }
    }

    /// Computes a top-center webcam-aligned frame inside an AppKit `visibleFrame`.
    public static func topCenterCameraFrame(in visibleFrame: NSRect) -> NSRect {
        let width = min(
            TeleprompterMetrics.panelWidth,
            max(TeleprompterMetrics.minPanelWidth, visibleFrame.width - TeleprompterMetrics.horizontalMargin)
        )
        let height = TeleprompterMetrics.panelHeight
        let x =
            (visibleFrame.minX + ((visibleFrame.width - width) / TeleprompterMetrics.halfDivisor)).rounded()
        let y = (visibleFrame.maxY - height - TeleprompterMetrics.topCameraMargin).rounded()
        return NSRect(x: x, y: y, width: width.rounded(), height: height)
    }

    /// Builds an immutable snapshot for the HUD panel and `AppModel`.
    public func snapshot(isShown: Bool, justFinished: Bool = false) -> TeleprompterSnapshot {
        let remaining = estimatedRemainingSeconds
        return TeleprompterSnapshot(
            isShown: isShown,
            isPlaying: isPlaying,
            script: script,
            wordCount: wordCount,
            characterCount: characterCount,
            speedPtPerSec: speedPtPerSec,
            fontSizePt: fontSizePt,
            opacity: opacity,
            scrollOffsetPt: scrollOffsetPt,
            maxScrollOffsetPt: maxScrollOffsetPt,
            progress01: progress01,
            estimatedRemainingSeconds: remaining,
            estimatedRemainingFormatted: Self.formatTime(seconds: remaining),
            justFinished: justFinished
        )
    }

    /// Trims and loads a new script, updating word/character counts and resetting scroll to top.
    public func loadScript(_ raw: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        script = trimmed
        wordCount = Self.countWords(trimmed)
        characterCount = trimmed.count
        scrollOffsetPt = 0
        isPlaying = false
    }

    /// Updates laid-out text content height and viewport height, keeping `scrollOffsetPt` in range.
    public func setViewportMetrics(contentHeightPt: CGFloat, viewportHeightPt: CGFloat) {
        self.contentHeightPt = contentHeightPt.isFinite ? max(0, contentHeightPt) : 0
        self.viewportHeightPt = viewportHeightPt.isFinite ? max(0, viewportHeightPt) : 0
        scrollOffsetPt = min(max(0, scrollOffsetPt), maxScrollOffsetPt)
    }

    /// Toggles smooth auto-scrolling on or off. Replays from top if already at the bottom.
    @discardableResult
    public func togglePlayPause(nowMs: Int64) -> Bool {
        if isPlaying {
            isPlaying = false
            return false
        }
        if maxScrollOffsetPt > 0, scrollOffsetPt >= maxScrollOffsetPt {
            scrollOffsetPt = 0
        }
        isPlaying = true
        lastTickMs = nowMs
        return true
    }

    /// Explicitly sets playing state, anchoring monotonic `lastTickMs` when starting.
    public func setPlaying(_ playing: Bool, nowMs: Int64) {
        if playing, !isPlaying {
            lastTickMs = nowMs
        }
        isPlaying = playing
    }

    /// Resets scroll offset to the top and pauses scrolling.
    public func resetToTop() {
        scrollOffsetPt = 0
        isPlaying = false
    }

    /// Adjusts scroll speed by `delta` and clamps to `20...200 pt/s`.
    @discardableResult
    public func adjustSpeed(delta: CGFloat) -> CGFloat {
        speedPtPerSec = Self.clampSpeed(speedPtPerSec + delta)
        return speedPtPerSec
    }

    /// Sets scroll speed explicitly clamped to `20...200 pt/s`.
    @discardableResult
    public func setSpeed(_ value: CGFloat) -> CGFloat {
        speedPtPerSec = Self.clampSpeed(value)
        return speedPtPerSec
    }

    /// Adjusts script font size by `delta` and clamps to `14...32 pt`.
    @discardableResult
    public func adjustFontSize(delta: CGFloat) -> CGFloat {
        fontSizePt = Self.clampFontSize(fontSizePt + delta)
        return fontSizePt
    }

    /// Sets script font size explicitly clamped to `14...32 pt`.
    @discardableResult
    public func setFontSize(_ value: CGFloat) -> CGFloat {
        fontSizePt = Self.clampFontSize(value)
        return fontSizePt
    }

    /// Sets HUD background opacity explicitly clamped to `0.65...0.98`.
    @discardableResult
    public func setOpacity(_ value: CGFloat) -> CGFloat {
        opacity = Self.clampOpacity(value)
        return opacity
    }

    /// Advances scroll offset monotonically from `nowMs`, automatically pausing and emitting
    /// one-shot `justFinished = true` once the bottom (`maxScrollOffsetPt`) is reached.
    @discardableResult
    public func tick(nowMs: Int64, isShown: Bool = true) -> TeleprompterSnapshot {
        guard isPlaying else {
            return snapshot(isShown: isShown, justFinished: false)
        }
        let deltaMs = max(0, nowMs - lastTickMs)
        if nowMs > lastTickMs {
            lastTickMs = nowMs
        }
        let limit = maxScrollOffsetPt
        if limit <= 0 {
            isPlaying = false
            return snapshot(isShown: isShown, justFinished: true)
        }
        let deltaPt = CGFloat(Double(deltaMs) / TeleprompterMetrics.msPerSecondDouble) * speedPtPerSec
        scrollOffsetPt = min(limit, scrollOffsetPt + deltaPt)
        if scrollOffsetPt >= limit {
            isPlaying = false
            return snapshot(isShown: isShown, justFinished: true)
        }
        return snapshot(isShown: isShown, justFinished: false)
    }
}
