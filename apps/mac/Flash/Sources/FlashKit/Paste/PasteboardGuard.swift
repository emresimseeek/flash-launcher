import Foundation

/// Outcome of taking over an in-flight temporary paste's save for a selection copy route.
public enum InFlightTakeOver: Equatable {
    /// No temporary paste is currently in flight (or the pasteboard moved since its write).
    case none
    /// A temporary paste is in flight, its count is still ours, and its save was taken over.
    /// `waitForPost` is true when its ⌘V has not finished posting yet.
    case tookOver(saved: [SavedItem], savedAt: Int?, waitForPost: Bool)
    /// A temporary paste is in flight and still owns the pasteboard, but it saved nothing.
    case inFlightHadNoSave
}

/// Shared coordinator for temporary pasteboard ownership: saves, take-over of in-flight restores,
/// post ordering, own-count tracking, marked restores, and watcher hold during copy-route reads.
@MainActor
public final class PasteboardGuard: OwnPasteboardWrites {
    /// More than enough for writes still in flight; older counts can never come back.
    public static let rememberedWrites = 8

    private let pasteboard: PasteboardAccess
    private var inFlight: InFlight?
    private var ownCounts: [Int] = []
    private var stayingOwnCounts: [Int] = []
    private var afterPostCallbacks: [@MainActor () -> Void] = []
    private var nextHoldToken: UInt64 = 0
    private var activeHoldTokens: Set<UInt64> = []
    public var holdsPasteboard: Bool { !activeHoldTokens.isEmpty }
    /// True while a temporary paste owns the pasteboard and has not restored yet.
    public var hasTemporaryPasteInFlight: Bool {
        guard let inFlight else { return false }
        return pasteboard.changeCount == inFlight.owned
    }
    /// Called before a restore writes saved items back (`fromCount`); returning `true` means an
    /// expired secret was cleared directly and the saved items must not be re-written.
    public var onBeforeRestore: (@MainActor (_ fromCount: Int) -> Bool)?
    /// Called after a restore writes saved items back (`fromCount` -> `toCount`) so secret auto-clear
    /// can continue tracking a concealed copy that survived a temporary paste.
    public var onRestored: (@MainActor (_ fromCount: Int, _ toCount: Int) -> Void)?

    private struct InFlight {
        var saved: [SavedItem]?
        var savedAt: Int?
        var owned: Int
        var restore: (any ScheduledWork)?
        var posted: Bool
    }

    public init(pasteboard: PasteboardAccess) {
        self.pasteboard = pasteboard
    }

    public func isOwnWrite(_ changeCount: Int) -> Bool {
        ownCounts.contains(changeCount)
    }

    public func isStayingOwnWrite(_ changeCount: Int) -> Bool {
        stayingOwnCounts.contains(changeCount)
    }

    /// Remembers a change count produced by Flash's own temporary write or restore.
    public func remember(_ count: Int) {
        ownCounts.append(count)
        if ownCounts.count > Self.rememberedWrites {
            ownCounts.removeFirst(ownCounts.count - Self.rememberedWrites)
        }
    }

    /// Remembers a change count produced by an own write that stays on the clipboard (such as a
    /// concealed password copy or its clear) so the watcher skips it and marks the clipboard
    /// unrecorded.
    public func rememberStaying(_ count: Int) {
        stayingOwnCounts.append(count)
        if stayingOwnCounts.count > Self.rememberedWrites {
            stayingOwnCounts.removeFirst(stayingOwnCounts.count - Self.rememberedWrites)
        }
        remember(count)
    }

    /// Acquires a tokened watcher hold during a selection copy route so an older cancelled poll can
    /// never release a newer read's hold.
    public func acquireHold() -> UInt64 {
        nextHoldToken &+= 1
        let token = nextHoldToken
        activeHoldTokens.insert(token)
        return token
    }

    /// Releases a previously acquired watcher hold token.
    public func releaseHold(_ token: UInt64) {
        activeHoldTokens.remove(token)
    }

    /// Returns the saved items and original pasteboard count of an in-flight paste if its write
    /// still owns the pasteboard, without cancelling it (used by `prepareTemporaryPaste`).
    public func peekInFlightSave() -> (saved: [SavedItem]?, savedAt: Int?)? {
        guard let earlier = inFlight, pasteboard.changeCount == earlier.owned else { return nil }
        return (earlier.saved, earlier.savedAt)
    }

    /// Begins a temporary paste, cancelling any earlier pending restore and carrying over its save
    /// when the pasteboard still holds that earlier paste's own write.
    public func beginTemporaryPaste(
        owned: Int,
        saved: [SavedItem]?,
        savedAt: Int? = nil
    ) {
        inFlight?.restore?.cancel()
        remember(owned)
        inFlight = InFlight(saved: saved, savedAt: savedAt, owned: owned, restore: nil, posted: false)
    }

    /// Cancels and returns any earlier in-flight paste's saved items if its count is still current.
    public func cancelAndTakeEarlierSave() -> (hadEarlier: Bool, saved: [SavedItem]?, savedAt: Int?) {
        let earlier = inFlight
        earlier?.restore?.cancel()
        inFlight = nil
        guard let earlier, pasteboard.changeCount == earlier.owned else {
            return (false, nil, nil)
        }
        return (true, earlier.saved, earlier.savedAt)
    }

    /// Attaches a scheduled restore handle to the current in-flight paste if `owned` still matches.
    public func setRestoreWork(_ work: any ScheduledWork, for owned: Int) {
        guard inFlight?.owned == owned else {
            work.cancel()
            return
        }
        inFlight?.restore = work
    }

    /// Marks the in-flight paste's ⌘V as posted and runs any deferred copy-route post callbacks.
    public func markPostDone(for owned: Int) -> Bool {
        let callbacks = afterPostCallbacks
        afterPostCallbacks.removeAll()
        if inFlight?.owned == owned {
            inFlight?.posted = true
        }
        for cb in callbacks {
            cb()
        }
        return inFlight?.owned == owned
    }

    /// Clears the in-flight entry if `owned` still matches.
    public func clearInFlight(ifOwned owned: Int) {
        if inFlight?.owned == owned {
            inFlight = nil
        }
    }

    /// Drops any pending restore (e.g., when the user explicitly copies or pastes a clip).
    public func dropPendingRestore() {
        inFlight?.restore?.cancel()
        inFlight = nil
    }

    /// Finishes any pending restore immediately while the clipboard is still ours.
    public func finishPendingRestore() {
        guard let pending = inFlight else { return }
        pending.restore?.cancel()
        _ = restoreIfStillOurs()
    }

    /// Puts the saved items back unless the user copied something meanwhile.
    public func restoreIfStillOurs() -> Bool {
        guard let pending = inFlight else { return false }
        inFlight = nil
        guard let saved = pending.saved, pasteboard.changeCount == pending.owned else { return false }
        restoreSaved(saved, savedAt: pending.savedAt)
        return true
    }

    /// Restores `saved` items from `savedAt` unless an expired secret clear intercepts and clears
    /// the pasteboard directly, then notifies `onRestored`.
    public func restoreSaved(_ saved: [SavedItem], savedAt: Int?) {
        if let from = savedAt, onBeforeRestore?(from) == true {
            return
        }
        let restoredCount = restoreMarked(saved)
        if let from = savedAt {
            onRestored?(from, restoredCount)
        }
    }

    /// Takes over an in-flight temporary paste's save for a selection copy route.
    public func takeOverInFlight() -> InFlightTakeOver {
        guard let pending = inFlight, pasteboard.changeCount == pending.owned else {
            return .none
        }
        guard let saved = pending.saved else {
            return .inFlightHadNoSave
        }
        pending.restore?.cancel()
        let waitForPost = !pending.posted
        let savedAt = pending.savedAt
        inFlight = nil
        return .tookOver(saved: saved, savedAt: savedAt, waitForPost: waitForPost)
    }

    /// Runs `work` immediately if no earlier ⌘V post is still waiting on modifiers, or right after
    /// that post completes so ⌘C never overtakes ⌘V.
    public func afterPendingPost(_ work: @escaping @MainActor () -> Void) {
        afterPostCallbacks.append(work)
    }

    /// Restores `saved` items with `ClipMarkers.own` attached and remembers the resulting change count.
    @discardableResult
    public func restoreMarked(_ saved: [SavedItem]) -> Int {
        let marked = saved.map { item -> SavedItem in
            guard !item.entries.contains(where: { $0.type == ClipMarkers.own }) else { return item }
            return SavedItem(entries: item.entries + [(ClipMarkers.own, Data())])
        }
        let count = pasteboard.restore(marked)
        remember(count)
        return count
    }
}
