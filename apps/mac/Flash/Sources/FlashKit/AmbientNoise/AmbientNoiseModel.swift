import CoreGraphics
import Foundation
import Synchronization

/// Synthesized ambient sound layer (zero external audio files).
public enum AmbientLayer: String, Equatable, Sendable, CaseIterable {
    case brown
    case pink
    case rain
    case white

    /// Short display label in the mini mixer.
    public var title: String {
        switch self {
        case .brown: "Brown"
        case .pink: "Pink"
        case .rain: "Rain"
        case .white: "White"
        }
    }
}

/// Three studio focus sound profiles.
public enum AmbientPreset: String, Equatable, Sendable, CaseIterable {
    case deepFocus = "deep_focus"
    case rainyStudy = "rainy_study"
    case cabinRumble = "cabin_rumble"

    /// Human-readable preset title.
    public var title: String {
        switch self {
        case .deepFocus: "Deep Focus"
        case .rainyStudy: "Rainy Study"
        case .cabinRumble: "Cabin Rumble"
        }
    }

    /// Default 4-layer mix levels for this studio preset (`0...100%`).
    public func layerLevels(master: Int = AmbientNoiseMetrics.defaultMasterVolume) -> AmbientMixLevels {
        let clampedMaster = AmbientNoiseModel.clampVolume(master)
        switch self {
        case .deepFocus:
            return AmbientMixLevels(
                master: clampedMaster,
                brown: AmbientNoiseMetrics.deepFocusBrown,
                pink: AmbientNoiseMetrics.deepFocusPink,
                rain: AmbientNoiseMetrics.deepFocusRain,
                white: AmbientNoiseMetrics.deepFocusWhite
            )
        case .rainyStudy:
            return AmbientMixLevels(
                master: clampedMaster,
                brown: AmbientNoiseMetrics.rainyStudyBrown,
                pink: AmbientNoiseMetrics.rainyStudyPink,
                rain: AmbientNoiseMetrics.rainyStudyRain,
                white: AmbientNoiseMetrics.rainyStudyWhite
            )
        case .cabinRumble:
            return AmbientMixLevels(
                master: clampedMaster,
                brown: AmbientNoiseMetrics.cabinRumbleBrown,
                pink: AmbientNoiseMetrics.cabinRumblePink,
                rain: AmbientNoiseMetrics.cabinRumbleRain,
                white: AmbientNoiseMetrics.cabinRumbleWhite
            )
        }
    }
}

/// Optional automatic stop countdown duration.
public enum AmbientSleepTimer: Int, Equatable, Sendable, CaseIterable {
    case off = 0
    case minutes15 = 900
    case minutes30 = 1_800
    case minutes60 = 3_600

    /// Compact button title.
    public var title: String {
        switch self {
        case .off: "Off"
        case .minutes15: "15m"
        case .minutes30: "30m"
        case .minutes60: "60m"
        }
    }

    /// Duration in milliseconds (`0` when `.off`).
    public var durationMs: Int64 {
        Int64(rawValue) * AmbientNoiseMetrics.msPerSecond
    }
}

/// Integer percentage (`0...100`) levels for the master bus and all 4 synthesized layers.
public struct AmbientMixLevels: Equatable, Sendable {
    public var master: Int
    public var brown: Int
    public var pink: Int
    public var rain: Int
    public var white: Int

    public init(master: Int, brown: Int, pink: Int, rain: Int, white: Int) {
        self.master = AmbientNoiseModel.clampVolume(master)
        self.brown = AmbientNoiseModel.clampVolume(brown)
        self.pink = AmbientNoiseModel.clampVolume(pink)
        self.rain = AmbientNoiseModel.clampVolume(rain)
        self.white = AmbientNoiseModel.clampVolume(white)
    }

    public func volume(for layer: AmbientLayer) -> Int {
        switch layer {
        case .brown: brown
        case .pink: pink
        case .rain: rain
        case .white: white
        }
    }

    public mutating func setVolume(_ value: Int, for layer: AmbientLayer) {
        let clamped = AmbientNoiseModel.clampVolume(value)
        switch layer {
        case .brown: brown = clamped
        case .pink: pink = clamped
        case .rain: rain = clamped
        case .white: white = clamped
        }
    }
}

/// Pure Swift offline real-time DSP synthesizer (zero audio files, zero heap allocations, deterministic
/// `xorshift64` PRNG). Generates `brown`, `pink`, `rain`, and `white` noise with soft `tanh` clipping
/// guaranteed finite within `[-1.0, 1.0]`.
public struct AmbientDspEngine: Sendable {
    private var rngState: UInt64
    private var brownState: Float = 0
    private var pinkB0: Float = 0
    private var pinkB1: Float = 0
    private var pinkB2: Float = 0
    private var pinkB3: Float = 0
    private var pinkB4: Float = 0
    private var pinkB5: Float = 0
    private var pinkB6: Float = 0
    private var rainLpState: Float = 0
    private var rainHpState: Float = 0
    private var rainLfoPhase: Float = 0

    public init(seed: UInt64 = AmbientNoiseMetrics.defaultSeed) {
        self.rngState = seed == 0 ? AmbientNoiseMetrics.defaultSeed : seed
    }

    /// Generates one uniform pseudo-random white noise sample in `[-1.0, 1.0]` via `xorshift64`.
    public mutating func nextRawUniform() -> Float {
        var x = rngState
        x ^= x << 13
        x ^= x >> 7
        x ^= x << 17
        rngState = x
        let top24 = UInt32((x >> 40) & 0x00FF_FFFF)
        let unit01 = Float(top24) * AmbientNoiseMetrics.uniformScale
        return unit01 * AmbientNoiseMetrics.uniformTwo - AmbientNoiseMetrics.uniformOne
    }

    /// Soft bright white noise sample clamped via `tanh` inside `[-1.0, 1.0]`.
    public mutating func nextWhiteSample() -> Float {
        Self.softClip(nextRawUniform() * AmbientNoiseMetrics.whiteGain)
    }

    /// Warm deep brown noise via leaky integrator (`brownState = brownState * leak + raw * step`).
    public mutating func nextBrownSample() -> Float {
        let raw = nextRawUniform()
        brownState = brownState * AmbientNoiseMetrics.brownLeak + raw * AmbientNoiseMetrics.brownStep
        brownState = min(max(brownState, -AmbientNoiseMetrics.brownClamp), AmbientNoiseMetrics.brownClamp)
        return Self.softClip(brownState * AmbientNoiseMetrics.brownGain)
    }

    /// Balanced focus pink noise via Paul Kellet's 7-pole IIR approximation.
    public mutating func nextPinkSample() -> Float {
        let white = nextRawUniform()
        pinkB0 = AmbientNoiseMetrics.pinkB0Coeff * pinkB0 + white * AmbientNoiseMetrics.pinkB0White
        pinkB1 = AmbientNoiseMetrics.pinkB1Coeff * pinkB1 + white * AmbientNoiseMetrics.pinkB1White
        pinkB2 = AmbientNoiseMetrics.pinkB2Coeff * pinkB2 + white * AmbientNoiseMetrics.pinkB2White
        pinkB3 = AmbientNoiseMetrics.pinkB3Coeff * pinkB3 + white * AmbientNoiseMetrics.pinkB3White
        pinkB4 = AmbientNoiseMetrics.pinkB4Coeff * pinkB4 + white * AmbientNoiseMetrics.pinkB4White
        pinkB5 = AmbientNoiseMetrics.pinkB5Coeff * pinkB5 + white * AmbientNoiseMetrics.pinkB5White
        let sum =
            pinkB0 + pinkB1 + pinkB2 + pinkB3 + pinkB4 + pinkB5 + pinkB6
            + white * AmbientNoiseMetrics.pinkWhiteMix
        pinkB6 = white * AmbientNoiseMetrics.pinkB6White
        return Self.softClip(sum * AmbientNoiseMetrics.pinkGain)
    }

    /// Gentle band-filtered rain texture with subtle droplet amplitude modulation.
    public mutating func nextRainSample() -> Float {
        let raw = nextRawUniform()
        rainLpState += AmbientNoiseMetrics.rainLpAlpha * (raw - rainLpState)
        rainHpState += AmbientNoiseMetrics.rainHpAlpha * (rainLpState - rainHpState)
        let band = rainLpState - rainHpState
        rainLfoPhase += AmbientNoiseMetrics.rainLfoStep
        if rainLfoPhase >= Float.pi * AmbientNoiseMetrics.uniformTwo {
            rainLfoPhase -= Float.pi * AmbientNoiseMetrics.uniformTwo
        }
        let mod = AmbientNoiseMetrics.rainBaseMod + AmbientNoiseMetrics.rainDepthMod * sinf(rainLfoPhase)
        return Self.softClip(band * mod * AmbientNoiseMetrics.rainGain)
    }

    /// Generates one bounded sample for a single `AmbientLayer`.
    public mutating func nextSample(for layer: AmbientLayer) -> Float {
        switch layer {
        case .brown: nextBrownSample()
        case .pink: nextPinkSample()
        case .rain: nextRainSample()
        case .white: nextWhiteSample()
        }
    }

    /// Mixes all 4 layers using linear gains (`0...1`), applies `master`, and soft-clips to `[-1.0, 1.0]`.
    public mutating func nextMixedSample(
        master: Float,
        brown: Float,
        pink: Float,
        rain: Float,
        white: Float
    ) -> Float {
        let safeMaster = master.isFinite ? min(max(master, 0), AmbientNoiseMetrics.clipBound) : 0
        guard safeMaster > 0 else { return 0 }
        var sum: Float = 0
        if brown > 0 {
            sum += nextBrownSample() * min(brown, AmbientNoiseMetrics.clipBound)
        }
        if pink > 0 {
            sum += nextPinkSample() * min(pink, AmbientNoiseMetrics.clipBound)
        }
        if rain > 0 {
            sum += nextRainSample() * min(rain, AmbientNoiseMetrics.clipBound)
        }
        if white > 0 {
            sum += nextWhiteSample() * min(white, AmbientNoiseMetrics.clipBound)
        }
        return Self.softClip(sum * safeMaster * AmbientNoiseMetrics.softClipDrive)
    }

    /// Soft saturating limiter guaranteeing finite output strictly within `[-1.0, 1.0]`.
    public static func softClip(_ sample: Float) -> Float {
        guard sample.isFinite else { return 0 }
        let limited = tanhf(sample)
        return min(max(limited, -AmbientNoiseMetrics.clipBound), AmbientNoiseMetrics.clipBound)
    }
}

/// Lock-free atomic gain bridge shared between `@MainActor` UI sliders and CoreAudio's real-time thread.
public final class AmbientDspGainBridge: Sendable {
    private let masterBits = Atomic<UInt32>(0)
    private let brownBits = Atomic<UInt32>(0)
    private let pinkBits = Atomic<UInt32>(0)
    private let rainBits = Atomic<UInt32>(0)
    private let whiteBits = Atomic<UInt32>(0)

    public init(levels: AmbientMixLevels = AmbientPreset.deepFocus.layerLevels()) {
        update(levels: levels)
    }

    public func update(levels: AmbientMixLevels) {
        let scale = AmbientNoiseMetrics.volumeScaleFloat
        masterBits.store((Float(levels.master) / scale).bitPattern, ordering: .relaxed)
        brownBits.store((Float(levels.brown) / scale).bitPattern, ordering: .relaxed)
        pinkBits.store((Float(levels.pink) / scale).bitPattern, ordering: .relaxed)
        rainBits.store((Float(levels.rain) / scale).bitPattern, ordering: .relaxed)
        whiteBits.store((Float(levels.white) / scale).bitPattern, ordering: .relaxed)
    }

    public func readGains() -> (master: Float, brown: Float, pink: Float, rain: Float, white: Float) {
        (
            master: Float(bitPattern: masterBits.load(ordering: .relaxed)),
            brown: Float(bitPattern: brownBits.load(ordering: .relaxed)),
            pink: Float(bitPattern: pinkBits.load(ordering: .relaxed)),
            rain: Float(bitPattern: rainBits.load(ordering: .relaxed)),
            white: Float(bitPattern: whiteBits.load(ordering: .relaxed))
        )
    }
}

/// Immutable state snapshot pushed to the mini mixer panel, audio driver, and `AppModel`.
public struct AmbientNoiseSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let isPlaying: Bool
    public let activePreset: AmbientPreset?
    public let levels: AmbientMixLevels
    public let sleepTimer: AmbientSleepTimer
    public let sleepRemainingMs: Int64
    public let sleepRemainingFormatted: String?
    public let justAutoStopped: Bool

    public init(
        isShown: Bool,
        isPlaying: Bool,
        activePreset: AmbientPreset?,
        levels: AmbientMixLevels,
        sleepTimer: AmbientSleepTimer,
        sleepRemainingMs: Int64,
        sleepRemainingFormatted: String?,
        justAutoStopped: Bool
    ) {
        self.isShown = isShown
        self.isPlaying = isPlaying
        self.activePreset = activePreset
        self.levels = levels
        self.sleepTimer = sleepTimer
        self.sleepRemainingMs = sleepRemainingMs
        self.sleepRemainingFormatted = sleepRemainingFormatted
        self.justAutoStopped = justAutoStopped
    }
}

/// Platform driver seam for lazy `AVAudioEngine` playback, sleep ticks, and mini mixer `NSPanel`.
@MainActor
public protocol AmbientNoiseDriver: AnyObject {
    var isShown: Bool { get }
    var isAudioRunning: Bool { get }
    var hasSleepTimer: Bool { get }
    var onTogglePlayPause: (@MainActor () -> Void)? { get set }
    var onSelectPreset: (@MainActor (AmbientPreset) -> Void)? { get set }
    var onSetLayerVolume: (@MainActor (AmbientLayer, Int) -> Void)? { get set }
    var onSetMasterVolume: (@MainActor (Int) -> Void)? { get set }
    var onSelectSleepTimer: (@MainActor (AmbientSleepTimer) -> Void)? { get set }
    var onSleepTick: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }
    /// Audio output stopped and could not be restarted; the controller turns playback off.
    var onAudioFailure: (@MainActor (AmbientAudioFailure) -> Void)? { get set }

    func showOrUpdate(snapshot: AmbientNoiseSnapshot)
    func hidePanel()
    func stopAudio()
    func tearDown()
}

/// Pure Swift Ambient Focus Noise mixer state, preset manager, and monotonic auto-stop sleep timer.
@MainActor
public final class AmbientNoiseModel {
    public private(set) var isPlaying = false
    public private(set) var activePreset: AmbientPreset? = .deepFocus
    public private(set) var levels: AmbientMixLevels = AmbientPreset.deepFocus.layerLevels()
    public private(set) var sleepTimer: AmbientSleepTimer = .off
    public private(set) var sleepRemainingMs: Int64 = 0
    private var lastTickMs: Int64 = 0

    public init() {}

    /// Concise status summary (e.g. `"Ambient · Deep Focus · 45%"` or `"Ambient · Off"`).
    public var summaryText: String {
        guard isPlaying else {
            return "Ambient \u{00B7} Off"
        }
        let label = activePreset?.title ?? "Custom"
        return "Ambient \u{00B7} \(label) \u{00B7} \(levels.master)%"
    }

    /// Clamps any volume percentage strictly into `0...100`.
    public nonisolated static func clampVolume(_ value: Int) -> Int {
        min(max(value, AmbientNoiseMetrics.minVolume), AmbientNoiseMetrics.maxVolume)
    }

    /// Formats positive remaining sleep milliseconds as `MM:SS`.
    public static func formatSleepRemaining(ms: Int64) -> String? {
        guard ms > 0 else { return nil }
        let wholeSeconds = Int(
            (ms + AmbientNoiseMetrics.msPerSecond - 1) / AmbientNoiseMetrics.msPerSecond
        )
        let mins = wholeSeconds / AmbientNoiseMetrics.secondsPerMinute
        let secs = wholeSeconds % AmbientNoiseMetrics.secondsPerMinute
        let minText = mins < 10 ? "0\(mins)" : "\(mins)"
        let secText = secs < 10 ? "0\(secs)" : "\(secs)"
        return "\(minText):\(secText)"
    }

    /// Computes a top-right docked AppKit frame inside `visibleFrame`.
    public static func topRightFrame(in visibleFrame: NSRect) -> NSRect {
        let width = min(
            AmbientNoiseMetrics.panelWidth,
            max(visibleFrame.width - AmbientNoiseMetrics.screenMargin, AmbientNoiseMetrics.minDockWidth)
        )
        let height = AmbientNoiseMetrics.panelHeight
        let x = (visibleFrame.maxX - width - AmbientNoiseMetrics.screenMargin).rounded()
        let y = (visibleFrame.maxY - height - AmbientNoiseMetrics.screenMargin).rounded()
        return NSRect(x: x, y: y, width: width.rounded(), height: height)
    }

    /// Builds an immutable state snapshot for the panel and audio driver.
    public func snapshot(isShown: Bool, justAutoStopped: Bool = false) -> AmbientNoiseSnapshot {
        let formatted = (isPlaying && sleepTimer != .off) ? Self.formatSleepRemaining(ms: sleepRemainingMs) : nil
        return AmbientNoiseSnapshot(
            isShown: isShown,
            isPlaying: isPlaying,
            activePreset: activePreset,
            levels: levels,
            sleepTimer: sleepTimer,
            sleepRemainingMs: sleepRemainingMs,
            sleepRemainingFormatted: formatted,
            justAutoStopped: justAutoStopped
        )
    }

    /// Applies one of the 3 studio presets while preserving current master volume.
    public func applyPreset(_ preset: AmbientPreset) {
        activePreset = preset
        levels = preset.layerLevels(master: levels.master)
    }

    /// Updates a single layer's volume (`0...100%`) and reconciles `activePreset`.
    public func setLayerVolume(_ layer: AmbientLayer, volume: Int) {
        levels.setVolume(volume, for: layer)
        activePreset = AmbientPreset.allCases.first { preset in
            let expected = preset.layerLevels(master: levels.master)
            return expected == levels
        }
    }

    /// Updates master output volume (`0...100%`).
    public func setMasterVolume(_ volume: Int) {
        levels.master = Self.clampVolume(volume)
    }

    /// Selects an optional auto-stop sleep timer (`Off`, `15m`, `30m`, `60m`).
    public func setSleepTimer(_ timer: AmbientSleepTimer, nowMs: Int64) {
        sleepTimer = timer
        sleepRemainingMs = timer.durationMs
        lastTickMs = nowMs
    }

    /// Toggles playback on or off; arms the sleep countdown if a sleep timer is selected.
    @discardableResult
    public func togglePlayPause(nowMs: Int64) -> Bool {
        setPlaying(!isPlaying, nowMs: nowMs)
        return isPlaying
    }

    /// Explicitly starts or stops playback.
    public func setPlaying(_ playing: Bool, nowMs: Int64) {
        if playing {
            if !isPlaying, sleepTimer != .off, sleepRemainingMs <= 0 {
                sleepRemainingMs = sleepTimer.durationMs
            }
            lastTickMs = nowMs
        }
        isPlaying = playing
    }

    /// Monotonically advances the optional auto-stop sleep timer, stopping playback with one-shot
    /// `justAutoStopped = true` when the countdown expires.
    @discardableResult
    public func tick(nowMs: Int64, isShown: Bool) -> AmbientNoiseSnapshot {
        guard isPlaying, sleepTimer != .off else {
            return snapshot(isShown: isShown, justAutoStopped: false)
        }
        let delta = max(0, nowMs - lastTickMs)
        if nowMs > lastTickMs {
            lastTickMs = nowMs
        }
        sleepRemainingMs = max(0, sleepRemainingMs - delta)
        if sleepRemainingMs == 0 {
            isPlaying = false
            return snapshot(isShown: isShown, justAutoStopped: true)
        }
        return snapshot(isShown: isShown, justAutoStopped: false)
    }
}
