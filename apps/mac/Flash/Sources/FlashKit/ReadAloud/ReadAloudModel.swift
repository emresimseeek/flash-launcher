import Foundation

/// Playback state of Native Offline Read Aloud.
public enum ReadAloudState: String, Equatable, Sendable {
    case idle
    case speaking
    case paused
}

/// Immutable value snapshot rendered by the floating HUD capsule and observed by `AppModel`.
/// Carries counts and state only, never spoken text.
public struct ReadAloudSnapshot: Equatable, Sendable {
    public let state: ReadAloudState
    public let rate: Double
    public let wordCount: Int
    public let characterCount: Int
    public let statusText: String
    public let rateLabel: String
    public let lastError: String?

    public var isActive: Bool {
        state == .speaking || state == .paused
    }

    public var isPaused: Bool {
        state == .paused
    }

    public init(
        state: ReadAloudState,
        rate: Double,
        wordCount: Int,
        characterCount: Int,
        statusText: String,
        rateLabel: String,
        lastError: String?
    ) {
        self.state = state
        self.rate = rate
        self.wordCount = wordCount
        self.characterCount = characterCount
        self.statusText = statusText
        self.rateLabel = rateLabel
        self.lastError = lastError
    }
}

/// Platform driver seam for offline macOS speech synthesis (`AVSpeechSynthesizer` in live builds,
/// `RecordingReadAloudDriver` in headless tests and `--system-runner record`).
@MainActor
public protocol ReadAloudDriver: AnyObject {
    @discardableResult
    func speak(text: String, rate: Double, onComplete: @escaping @MainActor () -> Void) -> Bool
    @discardableResult
    func pause() -> Bool
    @discardableResult
    func resume() -> Bool
    func stop()
}

/// Floating HUD capsule seam so headless tests can assert visibility, status, and button wiring without WindowServer.
@MainActor
public protocol ReadAloudHUD: AnyObject {
    var isShown: Bool { get }
    var onTogglePause: (@MainActor () -> Void)? { get set }
    var onCycleRate: (@MainActor () -> Void)? { get set }
    var onStop: (@MainActor () -> Void)? { get set }
    func show(snapshot: ReadAloudSnapshot)
    func update(snapshot: ReadAloudSnapshot)
    func hide()
}

/// Pure Swift `@MainActor` state machine, text sanitizer, and speaking-rate controller for Read Aloud.
/// Never logs spoken text; only counts, state, and rate are surfaced in status or logs.
@MainActor
public final class ReadAloudModel {
    public private(set) var state: ReadAloudState = .idle
    public private(set) var rate: Double = ReadAloudMetrics.defaultRate
    public private(set) var wordCount = 0
    public private(set) var characterCount = 0
    public private(set) var currentText = ""
    public private(set) var lastError: String?

    public var isActive: Bool {
        state == .speaking || state == .paused
    }

    public var isPaused: Bool {
        state == .paused
    }

    public init() {}

    /// Clamps a speaking rate multiplier into `ReadAloudMetrics.minRate ... ReadAloudMetrics.maxRate`
    /// rounded to two decimal places.
    public static func clampRate(_ value: Double) -> Double {
        guard value.isFinite else { return ReadAloudMetrics.defaultRate }
        let bounded = min(max(value, ReadAloudMetrics.minRate), ReadAloudMetrics.maxRate)
        let scale = ReadAloudMetrics.rateRoundingScale
        return (bounded * scale).rounded() / scale
    }

    /// Formats a speaking rate multiplier (`0.85x`, `1.0x`, `1.25x`, `1.5x`, `2.0x`).
    public static func formatRate(_ rate: Double) -> String {
        let clamped = clampRate(rate)
        let tenthScale = ReadAloudMetrics.rateTenthRoundingScale
        let roundedTenth = (clamped * tenthScale).rounded() / tenthScale
        if abs(clamped - roundedTenth) < ReadAloudMetrics.rateDecimalTolerance {
            return String(format: "%.1fx", clamped)
        }
        return String(format: "%.2fx", clamped)
    }

    /// Cleans markdown, fenced code blocks, URLs, and excess whitespace for natural offline speech,
    /// capped at `ReadAloudMetrics.maxCharacters` characters on a word boundary when possible.
    public static func sanitizeForSpeech(_ raw: String?) -> String {
        guard let raw, !raw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return ""
        }
        var text = replaceFencedCodeBlocks(in: raw)
        text = replaceURLs(in: text)
        text = stripMarkdownDecoration(in: text)
        text = collapseWhitespace(text)

        let limit = ReadAloudMetrics.maxCharacters
        if text.count > limit {
            let cutIndex = text.index(text.startIndex, offsetBy: limit)
            let prefix = text[..<cutIndex]
            if let lastSpace = prefix.lastIndex(of: " "),
                text.distance(from: text.startIndex, to: lastSpace) > limit / 2
            {
                text = String(prefix[..<lastSpace]).trimmingCharacters(in: .whitespacesAndNewlines)
            } else {
                text = String(prefix).trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        return text
    }

    /// Counts whitespace-delimited words in `text`.
    public static func countWords(_ text: String) -> Int {
        var count = 0
        var inWord = false
        for scalar in text.unicodeScalars {
            if CharacterSet.whitespacesAndNewlines.contains(scalar) {
                inWord = false
            } else if !inWord {
                inWord = true
                count += 1
            }
        }
        return count
    }

    /// Concise status line for the HUD capsule and transient launcher banner
    /// (for example `"Speaking · 1.25x · 12 words"` or `"Paused · 1.0x · 12 words"`).
    public func formatStatus() -> String {
        switch state {
        case .idle:
            return lastError ?? "Idle"
        case .speaking:
            return formatActiveStatus(prefix: "Speaking")
        case .paused:
            return formatActiveStatus(prefix: "Paused")
        }
    }

    /// Returns an immutable snapshot of the current playback state.
    public func snapshot() -> ReadAloudSnapshot {
        ReadAloudSnapshot(
            state: state,
            rate: rate,
            wordCount: wordCount,
            characterCount: characterCount,
            statusText: formatStatus(),
            rateLabel: Self.formatRate(rate),
            lastError: lastError
        )
    }

    /// Sanitizes `rawText` and starts offline speech playback via `driver`.
    @discardableResult
    public func speak(
        text rawText: String?,
        driver: any ReadAloudDriver,
        hud: (any ReadAloudHUD)? = nil,
        onComplete: (@MainActor () -> Void)? = nil
    ) -> Bool {
        let clean = Self.sanitizeForSpeech(rawText)
        guard !clean.isEmpty else {
            driver.stop()
            state = .idle
            wordCount = 0
            characterCount = 0
            currentText = ""
            lastError = "Nothing to read"
            hud?.hide()
            return false
        }

        driver.stop()
        currentText = clean
        wordCount = Self.countWords(clean)
        characterCount = clean.count
        lastError = nil
        state = .speaking
        let startedSnapshot = snapshot()
        hud?.show(snapshot: startedSnapshot)

        let started = driver.speak(text: clean, rate: rate) { [weak self] in
            self?.handlePlaybackCompleted(hud: hud)
            onComplete?()
        }
        if !started {
            state = .idle
            wordCount = 0
            characterCount = 0
            currentText = ""
            lastError = "Speech synthesis unavailable"
            hud?.hide()
            return false
        }
        return true
    }

    /// Toggles between `.speaking` and `.paused` when playback is active.
    @discardableResult
    public func togglePause(driver: any ReadAloudDriver, hud: (any ReadAloudHUD)? = nil) -> Bool {
        switch state {
        case .speaking:
            guard driver.pause() else { return false }
            state = .paused
            hud?.update(snapshot: snapshot())
            return true
        case .paused:
            guard driver.resume() else { return false }
            state = .speaking
            hud?.update(snapshot: snapshot())
            return true
        case .idle:
            return false
        }
    }

    /// Stops playback immediately, resets state to `.idle`, and hides the HUD.
    public func stop(driver: any ReadAloudDriver, hud: (any ReadAloudHUD)? = nil) {
        driver.stop()
        state = .idle
        wordCount = 0
        characterCount = 0
        currentText = ""
        lastError = nil
        hud?.hide()
    }

    /// Sets the speaking rate (clamped) and refreshes the HUD if active.
    @discardableResult
    public func setRate(_ value: Double, hud: (any ReadAloudHUD)? = nil) -> Double {
        rate = Self.clampRate(value)
        if isActive {
            hud?.update(snapshot: snapshot())
        }
        return rate
    }

    /// Cycles through `ReadAloudMetrics.ratePresets` (`0.85x -> 1.0x -> 1.25x -> 1.5x -> 2.0x`).
    @discardableResult
    public func cycleRate(hud: (any ReadAloudHUD)? = nil) -> Double {
        let presets = ReadAloudMetrics.ratePresets
        var nextIndex = 0
        for (index, preset) in presets.enumerated() {
            if abs(preset - rate) < ReadAloudMetrics.rateMatchTolerance {
                nextIndex = (index + 1) % presets.count
                break
            }
        }
        return setRate(presets[nextIndex], hud: hud)
    }

    /// Handles natural end or cancellation of the active utterance from the speech driver.
    public func handlePlaybackCompleted(hud: (any ReadAloudHUD)? = nil) {
        state = .idle
        wordCount = 0
        characterCount = 0
        currentText = ""
        hud?.hide()
    }

    private func formatActiveStatus(prefix: String) -> String {
        let rateText = Self.formatRate(rate)
        if wordCount > 0 {
            let noun = wordCount == 1 ? "word" : "words"
            return "\(prefix) \u{00B7} \(rateText) \u{00B7} \(wordCount) \(noun)"
        }
        return "\(prefix) \u{00B7} \(rateText)"
    }

    private static func replaceFencedCodeBlocks(in text: String) -> String {
        guard let regex = try? NSRegularExpression(pattern: "```[\\s\\S]*?```") else {
            return text
        }
        let range = NSRange(text.startIndex..., in: text)
        return regex.stringByReplacingMatches(in: text, range: range, withTemplate: " code block ")
    }

    private static func replaceURLs(in text: String) -> String {
        guard let regex = try? NSRegularExpression(pattern: "https?://[^\\s)\\]>]+", options: .caseInsensitive) else {
            return text
        }
        let nsText = text as NSString
        let matches = regex.matches(in: text, range: NSRange(location: 0, length: nsText.length))
        guard !matches.isEmpty else { return text }

        var result = text
        for match in matches.reversed() {
            guard let swiftRange = Range(match.range, in: result) else { continue }
            let rawURL = String(result[swiftRange])
            let replacement: String
            if let host = URL(string: rawURL)?.host, !host.isEmpty {
                replacement = " link to \(host) "
            } else {
                replacement = " link "
            }
            result.replaceSubrange(swiftRange, with: replacement)
        }
        return result
    }

    private static func stripMarkdownDecoration(in text: String) -> String {
        let decor = CharacterSet(charactersIn: "`*_~#>")
        var scalars = String.UnicodeScalarView()
        scalars.reserveCapacity(text.unicodeScalars.count)
        for scalar in text.unicodeScalars {
            if decor.contains(scalar) {
                scalars.append(" ")
            } else {
                scalars.append(scalar)
            }
        }
        return String(scalars)
    }

    private static func collapseWhitespace(_ input: String) -> String {
        var result = String()
        result.reserveCapacity(min(input.count, ReadAloudMetrics.maxCharacters))
        var inSpace = true
        for scalar in input.unicodeScalars {
            if CharacterSet.whitespacesAndNewlines.contains(scalar) {
                if !inSpace {
                    result.append(" ")
                    inSpace = true
                }
            } else {
                result.unicodeScalars.append(scalar)
                inSpace = false
            }
        }
        if result.last == " " {
            result.removeLast()
        }
        return result
    }
}
