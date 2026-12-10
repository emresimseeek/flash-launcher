import CoreGraphics
import Foundation

/// The user data every event Flash posts carries (the paste's ⌘V, the lock keys, an expansion's
/// erase and text), so Flash's own key watcher recognises them and never feeds them to the core.
public enum OwnEventTag {
    /// "flash" and a version byte: "Each input event includes 64 bits of user-specified data".
    public static let userData: Int64 = 0x666C_6173_6801
}

/// Posts the injector's keys; a recording fake in the tests. Sendable: the typing run posts from the
/// injector queue, a paste-mode erase from the main thread.
public protocol InjectorPoster: AnyObject, Sendable {
    /// One key event with explicit flags; `unicode` replaces the string the key would type.
    func post(virtualKey: UInt16, keyDown: Bool, unicode: [UInt16]?, flags: CGEventFlags)
    /// The modifier keys down now, as the session sees them.
    func heldModifiers() -> CGEventFlags
    /// How long local keyboard events are held back after the next post.
    func setSuppressionInterval(_ seconds: TimeInterval)
}

/// One long-lived combined-session source: "If your program is posting events from within a login
/// session, you should use this source state". The suppression filter lives on the source and
/// "takes effect with the next Quartz event you post using this event source", so a source per
/// event (as the paste uses) could not hold the user's keys back.
/// Unchecked Sendable: the source is only touched under `lock`.
public final class TaggedEventSource: InjectorPoster, @unchecked Sendable {
    private let lock = NSLock()
    private var source: CGEventSource?

    public init() {}

    private func withSource(_ body: (CGEventSource) -> Void) {
        lock.lock()
        defer { lock.unlock() }
        if source == nil, let made = CGEventSource(stateID: .combinedSessionState) {
            made.userData = OwnEventTag.userData
            // Keyboard events are not permitted: the user's own keys wait while Flash types, so they
            // never land inside the expansion. Mouse and system events still pass.
            made.setLocalEventsFilterDuringSuppressionState(
                [.permitLocalMouseEvents, .permitSystemDefinedEvents], state: .eventSuppressionStateSuppressionInterval)
            source = made
        }
        if let source { body(source) }
    }

    public func post(virtualKey: UInt16, keyDown: Bool, unicode: [UInt16]?, flags: CGEventFlags) {
        withSource { source in
            guard let event = CGEvent(keyboardEventSource: source, virtualKey: virtualKey, keyDown: keyDown) else {
                return
            }
            if let unicode {
                unicode.withUnsafeBufferPointer { buffer in
                    event.keyboardSetUnicodeString(stringLength: buffer.count, unicodeString: buffer.baseAddress)
                }
            }
            event.flags = flags
            // "immediately before any event taps instantiated for that location": Flash's own tap sees
            // the event and drops it by its tag.
            event.post(tap: .cgSessionEventTap)
        }
    }

    public func heldModifiers() -> CGEventFlags {
        // The combined session state also sees modifiers another tool posted, not only the hardware.
        CGEventSource.flagsState(.combinedSessionState).intersection(ModifierRelease.heldFlags)
    }

    public func setSuppressionInterval(_ seconds: TimeInterval) {
        withSource { $0.localEventsSuppressionInterval = seconds }
    }
}
