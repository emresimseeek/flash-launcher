import Carbon.HIToolbox
import FlashCore
import Foundation

/// Metrics from the most recent copy-route attempt, for timing-mode probe lines only.
public struct CopyProbeMetrics: Equatable, Sendable {
    public var posted = false
    public var moves = 0
    public var settle = 0
    public var late = false
    public var restored = false
}

/// Reads the front app's selection by posting ⌘C, waiting for the pasteboard to settle, reading
/// plain text, and restoring the user's clipboard immediately while holding the clipboard watcher.
@MainActor
public final class CopySelectionReader {
    /// Poll interval while waiting for the front app's ⌘C write to settle.
    public static let copyPollInterval: Duration = .milliseconds(5)
    /// Maximum time after the ⌘C post before giving up and reporting `copyTimeout`.
    public static let copyDeadline: Duration = .milliseconds(250)
    /// Maximum time after the ⌘C post to keep the watcher held for a late copy so it is still
    /// restored over and never enters Flash's clipboard history.
    public static let copyHoldLimit: Duration = .seconds(1)

    private let pasteboard: PasteboardAccess
    private let guardState: PasteboardGuard
    private let poster: EventPoster
    private let layout: KeyLayout
    private let gate: PostEventGate
    private let scheduler: Scheduler
    private let isSecureInput: () -> Bool
    public var privacy: PasteboardPrivacy?
    public var beforeSave: (@MainActor () -> Void)?
    public var onMetrics: (@MainActor (CopyProbeMetrics) -> Void)?
    private var activePoll: ActivePoll?

    private final class ActivePoll {
        let saved: [SavedItem]
        let savedAt: Int?
        let holdToken: UInt64
        var work: (any ScheduledWork)?
        var finished = false
        init(saved: [SavedItem], savedAt: Int?, holdToken: UInt64) {
            self.saved = saved
            self.savedAt = savedAt
            self.holdToken = holdToken
        }
    }

    public init(
        pasteboard: PasteboardAccess,
        guardState: PasteboardGuard,
        poster: EventPoster,
        layout: KeyLayout,
        gate: PostEventGate,
        scheduler: Scheduler,
        isSecureInput: @escaping () -> Bool = { IsSecureEventInputEnabled() }
    ) {
        self.pasteboard = pasteboard
        self.guardState = guardState
        self.poster = poster
        self.layout = layout
        self.gate = gate
        self.scheduler = scheduler
        self.isSecureInput = isSecureInput
    }

    public func read(
        fallbackMiss: SelectionMiss = .unavailable,
        done: @escaping @MainActor (SelectionRead) -> Void
    ) {
        guard gate.access.isGranted else {
            done(.miss(fallbackMiss))
            return
        }
        if isSecureInput() {
            done(.miss(.secure))
            return
        }
        let behavior = pasteboard.accessBehavior
        let allowsSilent = privacy?.allowsSilentRead(behavior) ?? (behavior == PasteboardBehavior.alwaysAllow)
        let isExperiment = privacy?.readIsExperiment(behavior) == true
        guard allowsSilent, !isExperiment else {
            done(.miss(.readsBlocked))
            return
        }

        beforeSave?()
        // If an earlier copy-route poll is still in its late-copy hold window, supersede it and
        // carry over its saved user clipboard before acquiring our own hold so there is no gap.
        let earlierPoll = activePoll
        activePoll = nil
        earlierPoll?.work?.cancel()
        earlierPoll?.work = nil
        earlierPoll?.finished = true

        let saved: [SavedItem]
        let savedAt: Int?
        let waitForPost: Bool
        if let earlierPoll {
            saved = earlierPoll.saved
            savedAt = earlierPoll.savedAt
            waitForPost = false
        } else {
            switch guardState.takeOverInFlight() {
            case .tookOver(let s, let from, let wait):
                saved = s
                savedAt = from
                waitForPost = wait
            case .inFlightHadNoSave:
                done(.miss(fallbackMiss))
                return
            case .none:
                let countBeforeSave = pasteboard.changeCount
                guard let snap = pasteboard.items(keeping: snapshotKeeps, limit: EventPaster.snapshotLimit) else {
                    done(.miss(.clipboardTooBig))
                    return
                }
                saved = snap
                savedAt = countBeforeSave
                waitForPost = false
            }
        }

        let holdToken = guardState.acquireHold()
        if let earlierPoll {
            guardState.releaseHold(earlierPoll.holdToken)
        }
        let poll = ActivePoll(saved: saved, savedAt: savedAt, holdToken: holdToken)
        activePoll = poll

        let postCopy: @MainActor () -> Void = { [weak self] in
            guard let self, !poll.finished else { return }
            let startCount = self.pasteboard.changeCount
            let keys = PostedKey.press(keyCode: self.layout.copyKey(), flags: .maskCommand, tap: .cgSessionEventTap)
            postWhenModifiersAreUp(keys, poster: self.poster, scheduler: self.scheduler) { [weak self] in
                guard let self, !poll.finished else { return }
                self.pollAfterPost(poll: poll, startCount: startCount, done: done)
            }
        }
        if waitForPost {
            guardState.afterPendingPost(postCopy)
        } else {
            postCopy()
        }
    }

    private func pollAfterPost(
        poll: ActivePoll,
        startCount: Int,
        done: @escaping @MainActor (SelectionRead) -> Void
    ) {
        var metrics = CopyProbeMetrics(posted: true)
        onMetrics?(metrics)
        var lastCount = startCount
        var stablePolls = 0
        var firstMovePoll: Int?
        var pollIndex = 0
        var delivered = false
        let deadlinePolls = max(1, Int(Self.copyDeadline.wholeMilliseconds / Self.copyPollInterval.wholeMilliseconds))
        let holdPolls = max(
            deadlinePolls, Int(Self.copyHoldLimit.wholeMilliseconds / Self.copyPollInterval.wholeMilliseconds))

        func finish(restore: Bool, result: SelectionRead?) {
            guard !poll.finished else { return }
            poll.finished = true
            poll.work?.cancel()
            poll.work = nil
            if activePoll === poll {
                activePoll = nil
            }
            if restore {
                guardState.restoreSaved(poll.saved, savedAt: poll.savedAt)
                metrics.restored = true
            }
            guardState.releaseHold(poll.holdToken)
            onMetrics?(metrics)
            if !delivered, let result {
                delivered = true
                done(result)
            }
        }

        func step() {
            guard !poll.finished else { return }
            pollIndex += 1
            let current = pasteboard.changeCount
            if current != lastCount {
                metrics.moves += 1
                if firstMovePoll == nil { firstMovePoll = pollIndex }
                lastCount = current
                stablePolls = 0
            } else if current != startCount, pasteboard.hasAnyItemWithTypes() {
                stablePolls += 1
            }

            // Settled: count moved, items with types exist, and count held steady for two polls.
            if current != startCount, stablePolls >= 2 {
                if let first = firstMovePoll {
                    metrics.settle = pollIndex - first
                }
                if !delivered {
                    let outcome = readCopiedText()
                    finish(restore: true, result: outcome)
                } else {
                    metrics.late = true
                    finish(restore: true, result: nil)
                }
                return
            }

            if !delivered, pollIndex >= deadlinePolls {
                delivered = true
                onMetrics?(metrics)
                done(.miss(.copyTimeout))
            }

            if pollIndex >= holdPolls {
                let moved = current != startCount
                if moved { metrics.late = true }
                finish(restore: moved, result: nil)
                return
            }

            poll.work = scheduler.schedule(after: Self.copyPollInterval) {
                step()
            }
        }

        poll.work = scheduler.schedule(after: Self.copyPollInterval) {
            step()
        }
    }

    private func readCopiedText() -> SelectionRead {
        let (text, types) = pasteboard.readPlainTextAndTypes()
        if ClipMarkers.skipReason([types]) != nil {
            return .miss(.secure)
        }
        guard let text, !text.isEmpty else {
            return .miss(.noText)
        }
        if text.utf8.count > CoreLimits.textInputMaxBytes {
            return .miss(.tooLong)
        }
        return .text(text, route: .copy, editable: nil)
    }
}
