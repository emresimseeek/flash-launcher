import Foundation
import Synchronization

/// Generation- and cancel-guarded state for a transient navigation scope (Switch Windows).
///
/// Leaving, hiding, or quitting closes the session and sends the empty feed inside the same lock
/// that gates background feeds, so an in-flight read can never land after the empty feed.
public final class NavigationSession<Table: Sendable>: Sendable {
    private struct State: Sendable {
        var generation: UInt64 = 0
        var isOpen = false
        var isCancelled = false
        var table: Table
    }

    private let state: Mutex<State>
    private let makeEmpty: @Sendable () -> Table

    public init(makeEmpty: @escaping @Sendable () -> Table) {
        self.makeEmpty = makeEmpty
        self.state = Mutex(State(table: makeEmpty()))
    }

    /// Opens a fresh scope session with a new generation and empty table.
    public func open() -> UInt64 {
        state.withLock { st in
            st.generation &+= 1
            st.isOpen = true
            st.isCancelled = false
            st.table = makeEmpty()
            return st.generation
        }
    }

    /// Starts a re-read inside the open session, keeping the existing token table and clearing
    /// the cancel flag. Returns `nil` if the session is closed.
    public func beginReRead() -> UInt64? {
        state.withLock { st in
            guard st.isOpen else { return nil }
            st.isCancelled = false
            return st.generation
        }
    }

    /// Signals any in-flight read to stop at its next round-trip check without closing the session.
    public func cancelRead() {
        state.withLock { st in
            st.isCancelled = true
        }
    }

    /// True when the read for `generation` should stop (closed, superseded, or cancelled).
    public func shouldStop(generation: UInt64) -> Bool {
        state.withLock { st in
            !st.isOpen || st.generation != generation || st.isCancelled
        }
    }

    /// Mutates the table and runs `feed` atomically inside the lock if `generation` is still active
    /// and uncancelled. Returns `false` if dropped.
    @discardableResult
    public func commitFeed(
        generation: UInt64,
        update: (inout Table) -> Void,
        feed: (Table) -> Void
    ) -> Bool {
        state.withLock { st in
            guard st.isOpen, st.generation == generation, !st.isCancelled else {
                return false
            }
            update(&st.table)
            feed(st.table)
            return true
        }
    }

    /// Reads the active table.
    public func readTable<T>(_ body: (Table) -> T) -> T {
        state.withLock { st in
            body(st.table)
        }
    }

    /// Closes the session, cancels any running read, drops the table, and runs `emptyFeed` inside
    /// the lock so no in-flight feed can land after it.
    public func close(emptyFeed: () -> Void) {
        state.withLock { st in
            let wasOpen = st.isOpen
            st.generation &+= 1
            st.isOpen = false
            st.isCancelled = true
            st.table = makeEmpty()
            if wasOpen {
                emptyFeed()
            }
        }
    }
}
