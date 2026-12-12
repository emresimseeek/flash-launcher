import Carbon.HIToolbox
import CoreGraphics
import Foundation

/// How one paste ended.
public enum PasteOutcome: Equatable, Sendable {
    /// The text is on the clipboard and ⌘V is on its way.
    case started
    /// Post-events access is missing; nothing was pasted (no copy fallback either).
    case needsAccess
    /// The clip's file is gone, so nothing was written.
    case fileGone
}

/// Pastes text into the front app; a fake in the tests.
@MainActor
public protocol Paster: AnyObject {
    @discardableResult
    func paste(_ text: String, restore: Bool) -> PasteOutcome
    @discardableResult
    func paste(_ text: String, restore: Bool, afterPost: (@MainActor () -> Void)?) -> PasteOutcome
    /// Quit: a restore still pending is done now while the clipboard is still Flash's, else dropped.
    func finishPendingRestore()
    /// Saves the clipboard for an expansion's paste, before anything is erased; false when the
    /// clipboard could not be put back afterwards, so the expansion keeps its keyword instead.
    func prepareTemporaryPaste() -> Bool
    /// Enter on a clip: every format, unmarked, then ⌘V; the clip stays on the clipboard.
    @discardableResult
    func pasteClip(_ clip: ClipPayload) -> PasteOutcome
    /// Pastes a clip marked as transient/own so clipboard history neither records nor bumps it.
    @discardableResult
    func pasteClipUnrecorded(_ clip: ClipPayload) -> PasteOutcome
    /// Pastes one chosen format of a clip (`rtf`, `html`, `html_source`, `paths`).
    @discardableResult
    func pasteClipAs(_ clip: ClipPayload, format: String) -> PasteOutcome
    /// ⌘Enter on a clip: the same write without ⌘V; needs no permission.
    @discardableResult
    func copyClip(_ clip: ClipPayload) -> PasteOutcome
    /// Writes encoded image bytes transiently (`currentHostOnly` + transient/own markers), pastes,
    /// and restores the clipboard.
    @discardableResult
    func pasteImage(_ data: Data, typeIdentifier: String) -> PasteOutcome
}

extension Paster {
    @discardableResult
    public func pasteClipUnrecorded(_ clip: ClipPayload) -> PasteOutcome {
        pasteClip(clip)
    }

    @discardableResult
    public func pasteClipAs(_ clip: ClipPayload, format: String) -> PasteOutcome {
        pasteClip(clip)
    }
    @discardableResult
    public func paste(_ text: String, restore: Bool, afterPost: (@MainActor () -> Void)?) -> PasteOutcome {
        let outcome = paste(text, restore: restore)
        if outcome == .started { afterPost?() }
        return outcome
    }
}

/// Dependencies injected into `EventPaster`.
@MainActor
public struct PasteServices {
    public var pasteboard: PasteboardAccess
    public var poster: EventPoster
    public var layout: KeyLayout
    public var gate: PostEventGate
    public var scheduler: Scheduler
    public var probe: TimingProbe?
    public var log: LogSink

    public init(
        pasteboard: PasteboardAccess, poster: EventPoster, layout: KeyLayout, gate: PostEventGate,
        scheduler: Scheduler, probe: TimingProbe?, log: LogSink
    ) {
        self.pasteboard = pasteboard
        self.poster = poster
        self.layout = layout
        self.gate = gate
        self.scheduler = scheduler
        self.probe = probe
        self.log = log
    }
}

/// Puts the text on the clipboard, posts ⌘V for the current layout and, when asked and allowed,
/// puts the old clipboard back.
@MainActor
public final class EventPaster: Paster, OwnPasteboardWrites {
    /// How long the front app gets to read the pasted text before the old clipboard comes back.
    public static let restoreDelay: Duration = .milliseconds(300)
    /// Bigger snapshots are not taken: copying them could stall the paste.
    public static let snapshotLimit = 50 << 20
    private static let snapshotLimitMiB = snapshotLimit >> 20

    private let pasteboard: PasteboardAccess
    private let poster: EventPoster
    let layout: KeyLayout
    private let gate: PostEventGate
    private let scheduler: Scheduler
    private let probe: TimingProbe?
    private let log: LogSink
    /// The launch's pasteboard knowledge; nil keeps the rule of saving under "Allow" only.
    public var privacy: PasteboardPrivacy?
    /// The clipboard watcher's check, run right before a save: a copy made a moment before the paste
    /// still enters history before Flash's own write replaces it.
    public var beforeSave: (@MainActor () -> Void)?
    /// Shared coordinator for temporary pasteboard saves, restores, own-counts, and copy-route holds.
    public let guardState: PasteboardGuard
    /// A save `prepareTemporaryPaste` made for the next temporary paste.
    private var prepared: [SavedItem]??
    private var preparedAt: Int?
    /// Which paste keys the front app wants; nil is plain ⌘V.
    public var pasteModeResolver: (@MainActor () -> AppPasteMode)?
    /// Posts typed text for `.type`; nil makes `.type` fall back to ⌘V.
    public var typer: InjectorPoster?

    public init(services: PasteServices, guardState: PasteboardGuard? = nil) {
        self.pasteboard = services.pasteboard
        self.poster = services.poster
        self.layout = services.layout
        self.gate = services.gate
        self.scheduler = services.scheduler
        self.probe = services.probe
        self.log = services.log
        self.guardState = guardState ?? PasteboardGuard(pasteboard: services.pasteboard)
    }

    @discardableResult
    public func paste(_ text: String, restore: Bool) -> PasteOutcome {
        paste(text, restore: restore, afterPost: nil)
    }

    @discardableResult
    public func paste(_ text: String, restore: Bool, afterPost: (@MainActor () -> Void)?) -> PasteOutcome {
        let enter = uptimeNanoseconds()
        // A save made for this paste is never kept past it: a later paste would put that old
        // clipboard back over a newer copy.
        defer {
            prepared = nil
            preparedAt = nil
        }
        guard gate.allow() else { return .needsAccess }
        if pasteMode() == .type, let typer, Self.canType(text) {
            typeDirectly(text, with: typer)
            afterPost?()
            return .started
        }
        // Read at run time, every paste: a save would read the clipboard, and under any behaviour
        // but "Allow" that read can raise the "Paste from Other Apps" alert.
        let behavior = pasteboard.accessBehavior
        let earlier = guardState.cancelAndTakeEarlierSave()
        var saved: [SavedItem]?
        var savedAt: Int?
        if restore {
            if let ready = prepared {
                saved = ready
                savedAt = preparedAt
            } else if earlier.hadEarlier {
                // The clipboard still holds Flash's own earlier text: saving it would give that
                // text back at the end, so the user's clipboard saved before it carries on.
                saved = earlier.saved
                savedAt = earlier.savedAt
            } else if allowsSilentRead(behavior) {
                beforeSave?()
                let beforeCount = pasteboard.changeCount
                saved = pasteboard.items(keeping: snapshotKeeps, limit: Self.snapshotLimit)
                if saved != nil {
                    savedAt = beforeCount
                } else {
                    log.write(.info, "paste: the clipboard is over \(Self.snapshotLimitMiB) MiB, so it is not restored")
                }
            } else {
                log.write(.info, "paste: clipboard behaviour \(behavior) allows no silent read; not restored")
            }
        }
        let owned = pasteboard.write(text, markers: [ClipMarkers.transient, ClipMarkers.own])
        guardState.beginTemporaryPaste(owned: owned, saved: saved, savedAt: savedAt)
        let keys = pasteKeys()
        postWhenModifiersAreUp(keys, poster: poster, scheduler: scheduler) { [weak self] in
            guard let self else { return }
            let posted = uptimeNanoseconds()
            let stillOwned = self.guardState.markPostDone(for: owned)
            afterPost?()
            // A later paste or copy route took over: it restores, once, after its own post.
            guard stillOwned, saved != nil else {
                self.probe?.write("paste \(enter) \(posted) behavior=\(behavior) restored=0")
                if stillOwned { self.guardState.clearInFlight(ifOwned: owned) }
                return
            }
            let work = self.scheduler.schedule(after: Self.restoreDelay) { [weak self] in
                guard let self else { return }
                let restored = self.guardState.restoreIfStillOurs()
                self.probe?.write("paste \(enter) \(posted) behavior=\(behavior) restored=\(restored ? 1 : 0)")
            }
            self.guardState.setRestoreWork(work, for: owned)
        }
        return .started
    }

    public func finishPendingRestore() {
        guardState.finishPendingRestore()
    }

    public func prepareTemporaryPaste() -> Bool {
        prepared = nil
        preparedAt = nil
        if let earlier = guardState.peekInFlightSave() {
            // A restore is still pending: the user's clipboard saved then is the one to bring back.
            guard let saved = earlier.saved else { return false }
            prepared = .some(saved)
            preparedAt = earlier.savedAt
            return true
        }
        guard mayRead(pasteboard.accessBehavior) else { return false }
        beforeSave?()
        // Read again: the watcher's check may have run the experiment itself, and if its read raised
        // the alert, nothing may be read now.
        let before = pasteboard.accessBehavior
        let experiment = privacy?.readIsExperiment(before) == true
        guard mayRead(before) else { return false }
        let beforeCount = pasteboard.changeCount
        let saved = pasteboard.items(keeping: snapshotKeeps, limit: Self.snapshotLimit)
        if experiment, let privacy {
            // The first content read of this launch under the default behaviour: still default
            // right after means the read raised no alert.
            let after = privacy.recordExperiment(
                before: before, readAfter: { pasteboard.accessBehavior }, probe: probe)
            guard after == PasteboardBehavior.default else { return false }
        }
        guard let saved else {
            log.write(
                .info, "paste: the clipboard is over \(Self.snapshotLimitMiB) MiB, so the expansion keeps its keyword")
            return false
        }
        prepared = .some(saved)
        preparedAt = beforeCount
        return true
    }

    public func pasteClip(_ clip: ClipPayload) -> PasteOutcome {
        guard gate.allow() else { return .needsAccess }
        dropPendingRestore()
        guard pasteboard.writeClip(clip) != nil else { return .fileGone }
        let keys = pasteKeys()
        postWhenModifiersAreUp(keys, poster: poster, scheduler: scheduler) {}
        return .started
    }

    public func pasteClipUnrecorded(_ clip: ClipPayload) -> PasteOutcome {
        pasteTemporaryClip { pasteboard.writeClipUnrecorded(clip) }
    }

    public func pasteClipAs(_ clip: ClipPayload, format: String) -> PasteOutcome {
        pasteTemporaryClip { pasteboard.writeClipAs(clip, format: format) }
    }

    public func pasteImage(_ data: Data, typeIdentifier: String) -> PasteOutcome {
        pasteTemporaryClip {
            pasteboard.writeImageData(
                data, typeIdentifier: typeIdentifier, markers: [ClipMarkers.transient, ClipMarkers.own])
        }
    }

    private func pasteTemporaryClip(_ write: () -> Int?) -> PasteOutcome {
        guard gate.allow() else { return .needsAccess }
        let behavior = pasteboard.accessBehavior
        let earlier = guardState.cancelAndTakeEarlierSave()
        var saved: [SavedItem]?
        var savedAt: Int?
        if earlier.hadEarlier {
            saved = earlier.saved
            savedAt = earlier.savedAt
        } else if allowsSilentRead(behavior) {
            beforeSave?()
            let beforeCount = pasteboard.changeCount
            saved = pasteboard.items(keeping: snapshotKeeps, limit: Self.snapshotLimit)
            if saved != nil {
                savedAt = beforeCount
            }
        }
        guard let owned = write() else { return .fileGone }
        guardState.beginTemporaryPaste(owned: owned, saved: saved, savedAt: savedAt)
        let keys = pasteKeys()
        postWhenModifiersAreUp(keys, poster: poster, scheduler: scheduler) { [weak self] in
            guard let self else { return }
            let stillOwned = self.guardState.markPostDone(for: owned)
            guard stillOwned, saved != nil else {
                if stillOwned { self.guardState.clearInFlight(ifOwned: owned) }
                return
            }
            let work = self.scheduler.schedule(after: Self.restoreDelay) { [weak self] in
                _ = self?.guardState.restoreIfStillOurs()
            }
            self.guardState.setRestoreWork(work, for: owned)
        }
        return .started
    }

    public func copyClip(_ clip: ClipPayload) -> PasteOutcome {
        dropPendingRestore()
        return pasteboard.writeClip(clip) == nil ? .fileGone : .started
    }

    public func isOwnWrite(_ changeCount: Int) -> Bool {
        guardState.isOwnWrite(changeCount)
    }

    public func isStayingOwnWrite(_ changeCount: Int) -> Bool {
        guardState.isStayingOwnWrite(changeCount)
    }

    public var holdsPasteboard: Bool {
        guardState.holdsPasteboard
    }

    private func allowsSilentRead(_ behavior: Int) -> Bool {
        privacy?.allowsSilentRead(behavior) ?? (behavior == PasteboardBehavior.alwaysAllow)
    }

    /// Whether a save may read under `behavior`: silently, or as this launch's experiment.
    private func mayRead(_ behavior: Int) -> Bool {
        allowsSilentRead(behavior) || privacy?.readIsExperiment(behavior) == true
    }

    /// More than enough for the writes still in flight; older counts can never come back.
    static let rememberedWrites = PasteboardGuard.rememberedWrites

    /// A clip written over a pending restore wins: the user picked it, so the old clipboard must not
    /// come back over it.
    private func dropPendingRestore() {
        guardState.dropPendingRestore()
    }
}

/// Locks the screen with ⌃⌘Q ("Control-Command-Q: Lock your screen"), the Q found in the current
/// layout, posted at the HID tap where Flash's own hotkey proof showed the system answers posted
/// keys. Nothing reports that the screen locked, so the caller only learns the keys went out.
@MainActor
public func postLockKeys(
    poster: EventPoster, layout: KeyLayout, scheduler: Scheduler, done: @escaping @MainActor () -> Void
) {
    let keys = PostedKey.press(
        keyCode: layout.lockKey(), flags: [.maskControl, .maskCommand], tap: .cghidEventTap)
    postWhenModifiersAreUp(keys, poster: poster, scheduler: scheduler, done: done)
}

extension EventPaster: ExpansionPasting {
    public func allowPost() -> Bool { gate.allow() }
    public func pasteKeyCode() -> UInt16 { layout.pasteKey() }
}
