import Carbon.HIToolbox
import CoreGraphics
import FlashCore
import Foundation
import Synchronization

/// Types an expansion as key events: backspaces for the keyword, then one key down and up per
/// Unicode scalar with that scalar as the event's string. One scalar per event, because "application
/// frameworks may ignore the Unicode string in a keyboard event and do their own translation based on
/// the virtual keycode": a longer string is where that bites first. No sleeps between events.
public final class KeyInjector: Sendable {
    /// How long the run waits for the user to let go of the modifier keys.
    public static let modifierWait: Duration = ModifierRelease.timeout
    public static let modifierStep: Duration = .milliseconds(5)

    private let poster: InjectorPoster
    private let lane: KeyLane
    private let sleep: @Sendable (Duration) -> Void
    private let clock: @Sendable () -> UInt64

    public init(
        poster: InjectorPoster, lane: KeyLane,
        sleep: @escaping @Sendable (Duration) -> Void = { Thread.sleep(forTimeInterval: $0.timeInterval) },
        clock: @escaping @Sendable () -> UInt64 = uptimeNanoseconds
    ) {
        self.poster = poster
        self.lane = lane
        self.sleep = sleep
        self.clock = clock
    }

    /// Waits until Shift, Control, Option and Command are up, at most `modifierWait`; then posts
    /// anyway. A keyword finished with Shift still held would otherwise capitalise the first letters.
    public func waitForModifiers() {
        var waited: Duration = .zero
        while !poster.heldModifiers().isEmpty, waited < Self.modifierWait {
            sleep(Self.modifierStep)
            waited += Self.modifierStep
        }
    }

    public func setSuppression(_ seconds: TimeInterval) {
        poster.setSuppressionInterval(seconds)
    }

    /// `count` backspaces, without a string and with no flags.
    public func erase(_ count: Int) {
        for _ in 0..<max(0, count) {
            poster.post(virtualKey: UInt16(kVK_Delete), keyDown: true, unicode: nil, flags: [])
            poster.post(virtualKey: UInt16(kVK_Delete), keyDown: false, unicode: nil, flags: [])
        }
    }

    /// Types `text`; stops at once when a foreign click or an app switch moved the abort generation
    /// from `abortFrom`, leaving what was typed so far (undoing it could delete the user's own text).
    /// Returns how many scalars went out and whether the run stopped early.
    public func type(_ text: String, abortFrom: UInt64) -> (posted: Int, aborted: Bool) {
        var posted = 0
        for scalar in text.unicodeScalars {
            if lane.abortGeneration.load(ordering: .relaxed) != abortFrom {
                return (posted, true)
            }
            let units = Array(String(scalar).utf16)
            // Virtual key 0 carries only the string; explicit empty flags keep a held modifier out.
            poster.post(virtualKey: 0, keyDown: true, unicode: units, flags: [])
            poster.post(virtualKey: 0, keyDown: false, unicode: units, flags: [])
            posted += 1
        }
        return (posted, false)
    }

    /// Counts extended grapheme clusters (Swift `Character`s) after `cursorAt`: one Left Arrow
    /// press steps over one cluster.
    public static func caretStepCount(in text: String, from cursorAt: String.Index) -> Int {
        guard cursorAt < text.endIndex else { return 0 }
        return text[cursorAt...].count
    }

    /// Posts `count` Left Arrow key pairs with arrow modifier flags (`maskNumericPad`,
    /// `maskSecondaryFn`) and no selection modifiers.
    public func stepCaretLeft(_ count: Int) {
        let arrowFlags: CGEventFlags = [.maskNumericPad, .maskSecondaryFn]
        for _ in 0..<max(0, count) {
            poster.post(virtualKey: UInt16(kVK_LeftArrow), keyDown: true, unicode: nil, flags: arrowFlags)
            poster.post(virtualKey: UInt16(kVK_LeftArrow), keyDown: false, unicode: nil, flags: arrowFlags)
        }
    }

    public func now() -> UInt64 { clock() }
}

/// How long the user's keys are held back after a post: the longest of the last 20 measured
/// injections of a mode plus 20 ms, starting at the header's default of 0.25 s and never above it.
public final class SuppressionInterval: Sendable {
    public static let ceiling: Duration = .milliseconds(250)
    /// Added to the longest measured run, so the user's keys are held back just past the posts.
    public static let slack: Duration = .milliseconds(20)
    static let window = 20
    private let samples = Mutex<[ExpandMode: [Duration]]>([:])

    public init() {}

    public func seconds(for mode: ExpandMode) -> TimeInterval {
        let longest = samples.withLock { $0[mode]?.max() }
        guard let longest else { return Self.ceiling.timeInterval }
        return min(longest + Self.slack, Self.ceiling).timeInterval
    }

    public func record(_ nanoseconds: UInt64, for mode: ExpandMode) {
        samples.withLock { all in
            var list = all[mode] ?? []
            list.append(.nanoseconds(Int64(clamping: nanoseconds)))
            if list.count > Self.window { list.removeFirst(list.count - Self.window) }
            all[mode] = list
        }
    }
}
