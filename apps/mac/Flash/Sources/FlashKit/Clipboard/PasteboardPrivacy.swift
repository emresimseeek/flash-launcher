/// The raw `NSPasteboard.AccessBehavior` numbers ("Default", "Ask", "AlwaysAllow", "AlwaysDeny").
public enum PasteboardBehavior {
    public static let `default` = 0
    public static let ask = 1
    /// `NSPasteboard.AccessBehavior.alwaysAllow`: the only behaviour under which reading the
    /// clipboard to save it raises no alert.
    public static let alwaysAllow = 2
    public static let alwaysDeny = 3
}

/// What clipboard history may do now, shared by the watcher, the Clipboard page, the menu and the
/// permission sheet.
public enum PasteboardAccessState: Equatable, Sendable {
    /// Copies are read and recorded.
    case recording
    /// macOS asks before Flash may read: only the change count is watched, nothing is read.
    case countsOnly
    /// macOS denies every read.
    case stopped
    /// The setting changed while Flash runs; macOS applies it only after a relaunch.
    case relaunchNeeded
    /// Timing mode with `--watchers off`.
    case watchersOff

    public var statusCode: String? {
        switch self {
        case .recording, .watchersOff: return nil
        case .countsOnly: return "pb_paused"
        case .stopped: return "pb_off"
        case .relaunchNeeded: return "pb_relaunch"
        }
    }

    /// Whether the UI should offer opening the Paste from Other Apps pane.
    public var offersPane: Bool { self == .countsOnly || self == .stopped }
}

/// The pasteboard's access behaviour as Flash learns it in one launch. Under `.default` the first
/// content read of a launch (the watcher's first copy, or the paste service's first save, whichever
/// comes first) is the experiment: if the behaviour is still `.default` right after, reads are
/// silent on this system and save and restore may run under it for the rest of this launch; if it
/// moved, macOS showed its alert. Nothing is stored across launches, so the next launch tries again.
@MainActor
public final class PasteboardPrivacy {
    public private(set) var state: PasteboardAccessState = .recording
    public private(set) var isSilentReadProven = false
    public private(set) var hasRunExperiment = false
    public private(set) var lastBehavior: Int?
    /// The first Ask or Deny seen this launch, at start or later (an alert the experiment raised
    /// counts as Ask): a move away from it takes effect only after a quit.
    public private(set) var blockedBehavior: Int?
    /// Called with each new state, and with the experiment's numbers when it ran.
    public var onChange: (@MainActor (PasteboardAccessState) -> Void)?
    public var onExperiment: (@MainActor (_ before: Int, _ after: Int) -> Void)?
    public var onBehavior: (@MainActor (Int) -> Void)?

    static let blocked = [PasteboardBehavior.ask, PasteboardBehavior.alwaysDeny]

    public init() {}

    /// Applies a behaviour read at run time: at start and on every moved count.
    public func observe(_ behavior: Int) {
        if behavior != lastBehavior {
            lastBehavior = behavior
            onBehavior?(behavior)
        }
        let next: PasteboardAccessState
        if let blocked = blockedBehavior, behavior != blocked {
            // The pane's own strings say a change needs a quit: nothing is read until the relaunch.
            next = .relaunchNeeded
        } else if state == .relaunchNeeded {
            next = .relaunchNeeded
        } else if behavior == PasteboardBehavior.alwaysAllow {
            next = .recording
        } else if behavior == PasteboardBehavior.ask {
            next = .countsOnly
        } else if behavior == PasteboardBehavior.alwaysDeny {
            next = .stopped
        } else {
            // `.default`: recording until the experiment shows an alert.
            next = state == .countsOnly ? .countsOnly : .recording
        }
        if Self.blocked.contains(behavior), blockedBehavior == nil {
            blockedBehavior = behavior
        }
        set(next)
    }

    /// Records one content read made under `before`, with the behaviour read again right after.
    public func contentRead(before: Int, after: Int) {
        if before == PasteboardBehavior.default, !hasRunExperiment {
            hasRunExperiment = true
            onExperiment?(before, after)
            if after == PasteboardBehavior.default {
                isSilentReadProven = true
            } else {
                // The read raised the alert: history drops to counts only for this launch.
                if blockedBehavior == nil {
                    blockedBehavior = Self.blocked.contains(after) ? after : PasteboardBehavior.ask
                }
                set(.countsOnly)
                return
            }
        }
        observe(after)
    }

    /// Finishes the access-behaviour experiment after a content read: reads the behaviour again,
    /// records both values and writes the timing-probe lines. Returns the `after` behaviour.
    @discardableResult
    public func recordExperiment(before: Int, readAfter: () -> Int, probe: TimingProbe?) -> Int {
        let after = readAfter()
        contentRead(before: before, after: after)
        probe?.write("pasteboard access_before=\(before) access_after=\(after)")
        if isSilentReadProven { probe?.write("pasteboard silent_read=1") }
        return after
    }

    public func markWatchersOff() { set(.watchersOff) }

    /// Once Ask or Deny was seen this launch, no save reads until the relaunch, whatever the pane
    /// says now: the pane's own strings say a move away needs a quit, so a read before it may come
    /// back empty per type (and a restore would then write empty items over the user's clipboard) or
    /// raise the alert in the middle of an expansion. Checked before the watcher saw the move too,
    /// since a paste reads the behaviour itself.
    private var readsBlocked: Bool {
        blockedBehavior != nil || state == .countsOnly || state == .stopped || state == .relaunchNeeded
    }

    /// Whether a save may read the clipboard under `behavior` without an alert.
    public func allowsSilentRead(_ behavior: Int) -> Bool {
        guard !readsBlocked else { return false }
        return behavior == PasteboardBehavior.alwaysAllow
            || (behavior == PasteboardBehavior.default && isSilentReadProven)
    }

    /// Whether the next read under `behavior` would be the experiment.
    public func readIsExperiment(_ behavior: Int) -> Bool {
        !readsBlocked && behavior == PasteboardBehavior.default && !hasRunExperiment
    }

    /// The welcome window's deliberate read found reads silent.
    public func proveSilentRead() {
        hasRunExperiment = true
        isSilentReadProven = true
    }

    private func set(_ next: PasteboardAccessState) {
        guard next != state else { return }
        state = next
        onChange?(next)
    }
}
