import Dispatch
import FlashCore
import Foundation

/// Seconds before a concealed password copy is automatically cleared if the clipboard still holds it.
public let secretClearSeconds = 90

/// Handle to a scheduled wall-clock timer; cancelled when replaced or on shutdown.
@MainActor
public protocol WallClockTimer: AnyObject {
    func cancel()
}

/// Factory for wall-clock timers so tests can drive deadlines deterministically without sleeping.
@MainActor
public protocol WallClockTimerFactory: AnyObject {
    func schedule(afterSeconds seconds: Int, handler: @MainActor @escaping () -> Void) -> any WallClockTimer
}

@MainActor
private final class DispatchWallClockTimer: WallClockTimer {
    private var source: DispatchSourceTimer?

    init(afterSeconds seconds: Int, handler: @MainActor @escaping () -> Void) {
        let timer = DispatchSource.makeTimerSource(queue: .main)
        // Wall-clock deadline keeps advancing while the Mac sleeps so secrets clear on wake.
        timer.schedule(wallDeadline: .now() + .seconds(seconds), repeating: .never)
        timer.setEventHandler {
            MainActor.assumeIsolated { handler() }
        }
        self.source = timer
        timer.resume()
    }

    func cancel() {
        source?.cancel()
        source = nil
    }
}

/// Production wall-clock timer factory backed by `DispatchSourceTimer` with `wallDeadline`.
@MainActor
public final class DispatchWallClockTimerFactory: WallClockTimerFactory {
    public init() {}

    public func schedule(
        afterSeconds seconds: Int, handler: @MainActor @escaping () -> Void
    ) -> any WallClockTimer {
        DispatchWallClockTimer(afterSeconds: seconds, handler: handler)
    }
}

/// Clears Flash's own concealed password copy after its timeout (or at quit) if and only
/// if the pasteboard's `changeCount` still matches the concealed write (or its restored copy).
@MainActor
public final class SecretClipboardClearer {
    private static let millisPerSecond: UInt32 = 1000
    private let pasteboard: PasteboardAccess
    private let timerFactory: any WallClockTimerFactory
    private let rememberOwnWrite: @MainActor (Int) -> Void
    private let log: LogSink
    private let probe: TimingProbe?

    /// Returns true while a temporary paste or copy route holds a saved copy of the pasteboard.
    public var isPasteboardHeld: @MainActor () -> Bool = { false }

    private var keptChangeCount: Int?
    private var activeTimer: (any WallClockTimer)?
    private var shouldClearOnQuit = true
    private var clearDueOnRestore = false
    private var isPasswordSecret = false

    public var hasActiveTimer: Bool { activeTimer != nil }

    public init(
        pasteboard: PasteboardAccess,
        timerFactory: any WallClockTimerFactory = DispatchWallClockTimerFactory(),
        rememberOwnWrite: @escaping @MainActor (Int) -> Void,
        log: LogSink,
        probe: TimingProbe? = nil
    ) {
        self.pasteboard = pasteboard
        self.timerFactory = timerFactory
        self.rememberOwnWrite = rememberOwnWrite
        self.log = log
        self.probe = probe
    }

    /// Writes a password-manager secret buffer concealed on this Mac only, wipes `buffer`, records
    /// the write as own, and arms the wall-clock clear timer (0 means never clear).
    public func copySecret(_ buffer: SecretBuffer, kind: SecretKind, clearAfterMs: UInt32) {
        let text = buffer.withBytes { buf in
            String(decoding: buf, as: UTF8.self)
        }
        buffer.wipe()
        let count = pasteboard.copyConcealed(text)
        rememberOwnWrite(count)
        let kindLabel = kind == .password ? "password" : "code"
        log.write(.info, "secret copy kind=\(kindLabel) outcome=copied")
        probe?.write("secret_copy kind=\(kindLabel) count=\(count)")
        let seconds: Int
        if clearAfterMs == 0 {
            seconds = 0
        } else {
            let (whole, rem) = clearAfterMs.quotientAndRemainder(dividingBy: Self.millisPerSecond)
            seconds = max(1, Int(whole) + (rem > 0 ? 1 : 0))
        }
        arm(changeCount: count, afterSeconds: seconds, isPasswordSecret: true)
    }

    /// Arms (or replaces) the wall-clock clear for a concealed copy written at `changeCount`.
    /// Passing `afterSeconds == 0` disables the timer and quit clear while still tracking the count.
    public func arm(changeCount: Int, afterSeconds: Int = secretClearSeconds, isPasswordSecret: Bool = false) {
        activeTimer?.cancel()
        activeTimer = nil
        keptChangeCount = changeCount
        clearDueOnRestore = false
        self.isPasswordSecret = isPasswordSecret
        self.shouldClearOnQuit = afterSeconds > 0
        guard afterSeconds > 0 else { return }
        activeTimer = timerFactory.schedule(afterSeconds: afterSeconds) { [weak self] in
            self?.timerFired()
        }
    }

    /// Called right before a temporary paste or copy-route restore writes saved items back:
    /// if the auto-clear deadline already fired for `fromCount`, clears the pasteboard directly
    /// and returns `true` so the expired secret is never written back onto `NSPasteboard`.
    public func clearInsteadOfRestore(from oldCount: Int) -> Bool {
        guard clearDueOnRestore, keptChangeCount == oldCount else { return false }
        activeTimer?.cancel()
        activeTimer = nil
        clearDueOnRestore = false
        keptChangeCount = nil
        let isPassword = isPasswordSecret
        let clearedCount = pasteboard.clearContents()
        rememberOwnWrite(clearedCount)
        if isPassword {
            log.write(.info, "secret clear done")
            probe?.write("secret_clear done")
        } else {
            log.write(.info, "devtools clear result=done")
            probe?.write("devtools clear result=done")
        }
        return true
    }

    /// Follows a temporary paste's restore: if the snapshot was taken while our concealed copy was
    /// on the clipboard (`oldCount`), either clear immediately if the deadline already passed, or
    /// track the restored pasteboard's `newCount`.
    public func noteRestored(from oldCount: Int, to newCount: Int) {
        guard keptChangeCount == oldCount else { return }
        if clearDueOnRestore {
            clearDueOnRestore = false
            keptChangeCount = newCount
            clearIfStillOurs()
        } else {
            keptChangeCount = newCount
        }
    }

    /// Runs the ownership check at app quit so a live password copy is not left behind.
    public func clearOnQuit() {
        activeTimer?.cancel()
        activeTimer = nil
        guard shouldClearOnQuit, keptChangeCount != nil else {
            keptChangeCount = nil
            clearDueOnRestore = false
            return
        }
        clearIfStillOurs()
    }

    /// Cancels any pending timer without touching the pasteboard.
    public func cancel() {
        activeTimer?.cancel()
        activeTimer = nil
        keptChangeCount = nil
        clearDueOnRestore = false
    }

    private func timerFired() {
        activeTimer?.cancel()
        activeTimer = nil
        guard let kept = keptChangeCount else { return }
        if pasteboard.changeCount != kept && isPasteboardHeld() {
            // A temporary paste currently owns the pasteboard; defer the clear to its restore.
            clearDueOnRestore = true
            return
        }
        clearIfStillOurs()
    }

    private func clearIfStillOurs() {
        activeTimer?.cancel()
        activeTimer = nil
        clearDueOnRestore = false
        guard let kept = keptChangeCount else { return }
        keptChangeCount = nil
        let isPassword = isPasswordSecret
        if pasteboard.changeCount == kept {
            let clearedCount = pasteboard.clearContents()
            rememberOwnWrite(clearedCount)
            if isPassword {
                log.write(.info, "secret clear done")
                probe?.write("secret_clear done")
            } else {
                log.write(.info, "devtools clear result=done")
                probe?.write("devtools clear result=done")
            }
        } else {
            if isPassword {
                log.write(.info, "secret clear skipped")
                probe?.write("secret_clear skipped")
            } else {
                log.write(.info, "devtools clear result=skipped")
                probe?.write("devtools clear result=skipped")
            }
        }
    }
}
