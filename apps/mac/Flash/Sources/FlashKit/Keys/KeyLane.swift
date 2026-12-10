import Synchronization

/// Facts the main thread learns (an app came to the front, secure input ended, a Flash window is
/// key) that the key thread must act on. `flash_key_typed` may be called from one thread only, so
/// the main thread never calls the core: it writes here, and the key thread reads these before each
/// event it sees. Relaxed loads are enough: each value stands alone, and one seen a key late can only
/// prevent an expansion, never cause a wrong one.
public final class KeyLane: Sendable {
    /// Moved for every cause that ends a word; the key thread sends one OTHER before its next key
    /// when it differs from the value it last saw.
    public let otherGeneration = Atomic<UInt64>(0)
    /// Moved only by a foreign mouse-down or an app activation: a typing run that sees it move stops,
    /// because the caret may now be somewhere else.
    public let abortGeneration = Atomic<UInt64>(0)
    public let isFlashWindowKey = Atomic<Bool>(false)
    public let isUnlockFieldFocused = Atomic<Bool>(false)
    public let isInputMethodActive = Atomic<Bool>(false)
    public let isSecureInputOn = Atomic<Bool>(false)
    public let canPostNow = Atomic<Bool>(false)
    public let canListenNow = Atomic<Bool>(false)
    public let isQuitting = Atomic<Bool>(false)
    /// The token of the expansion waiting for its first post, 0 when none. Whoever clears it first
    /// decides: the injector by starting, or the key thread by cancelling it for a foreign event.
    public let pendingExpansion = Atomic<UInt64>(0)
    /// The current layout, for keys that reach the tap without a string.
    public let layout = LayoutSlot()
    private let nextToken = Atomic<UInt64>(0)

    /// Counts for the timing lines; numbers only.
    public let ownDropped = Atomic<Int>(0)
    public let ownByTag = Atomic<Int>(0)
    public let ownByPID = Atomic<Int>(0)
    public let expandCancelled = Atomic<Int>(0)
    public let tapReenabled = Atomic<Int>(0)
    /// Every event the key thread handled, and the characters it sent: counts for the timing log.
    public let eventsSeen = Atomic<Int>(0)
    public let charactersSent = Atomic<Int>(0)
    /// Key downs that carried no string (dead keys, or events whose string the system left empty).
    public let emptyKeys = Atomic<Int>(0)

    public init() {}

    /// One more reason to end the current word. `abort` also stops a typing run in progress.
    public func bumpOther(abort: Bool = false) {
        otherGeneration.wrappingAdd(1, ordering: .relaxed)
        if abort {
            abortGeneration.wrappingAdd(1, ordering: .relaxed)
        }
    }

    /// Marks a new expansion as pending and returns its token.
    public func markPending() -> UInt64 {
        let token = nextToken.wrappingAdd(1, ordering: .relaxed).newValue
        pendingExpansion.store(token, ordering: .relaxed)
        return token
    }

    /// The injector claims `token` before its first post; false when the key thread cancelled it.
    public func claim(_ token: UInt64) -> Bool {
        pendingExpansion.compareExchange(expected: token, desired: 0, ordering: .relaxed).exchanged
    }

    /// The key thread saw a foreign event: a pending expansion is cancelled. True when one was.
    public func cancelPending() -> Bool {
        let token = pendingExpansion.load(ordering: .relaxed)
        guard token != 0,
            pendingExpansion.compareExchange(expected: token, desired: 0, ordering: .relaxed).exchanged
        else { return false }
        expandCancelled.wrappingAdd(1, ordering: .relaxed)
        // The core armed an echo for the expansion that will never be posted; the next key disarms it.
        bumpOther()
        return true
    }

    /// The flags the mapper reads.
    public var mapperState: MapperState {
        MapperState(
            isInputMethodActive: isInputMethodActive.load(ordering: .relaxed),
            isFlashWindowKey: isFlashWindowKey.load(ordering: .relaxed),
            isUnlockFieldFocused: isUnlockFieldFocused.load(ordering: .relaxed))
    }
}
