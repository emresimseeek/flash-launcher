import ApplicationServices
import CoreGraphics
import Foundation

/// The two permission checks, named by what they gate: posting (paste, lock, an expansion's keys)
/// and listening (the key tap). Nothing official says one switch sets both, so they are read and
/// asked for apart. One seam, so a later split of the privacy setting changes one place.
@MainActor
public protocol PostEventAccess: AnyObject {
    /// Whether this process may post events now; never prompts.
    var isGranted: Bool { get }
    /// Asks the system for the permission, which may show its prompt.
    @discardableResult
    func request() -> Bool
    /// Whether this process is a trusted accessibility client, which a tap needs to see keys.
    var canListen: Bool { get }
    /// Asks for accessibility trust with the system prompt. "Prompting occurs asynchronously and does
    /// not affect the return value."
    func requestListen()
}

extension PostEventAccess {
    public var canPost: Bool { isGranted }
}

/// `CGPreflightPostEventAccess` ("Checks whether the current process already has event
/// synthesizing access") and `CGRequestPostEventAccess` ("Requests event synthesizing access if
/// absent, potentially prompting").
@MainActor
public final class SystemPostEventAccess: PostEventAccess {
    public init() {}

    public var isGranted: Bool { CGPreflightPostEventAccess() }

    @discardableResult
    public func request() -> Bool { CGRequestPostEventAccess() }

    public var canListen: Bool { AXIsProcessTrusted() }

    public func requestListen() {
        promptForAccessibilityTrust()
    }
}

/// Both checks false whatever the system says (the real-app sheet tests on a Mac that holds the
/// grant). It never answers true without the real grant, and never prompts.
@MainActor
public final class DeniedAccess: PostEventAccess {
    public private(set) var requests = 0
    public private(set) var listenRequests = 0

    public init() {}

    public var isGranted: Bool { false }
    public var canListen: Bool { false }

    public func request() -> Bool {
        requests += 1
        return false
    }

    public func requestListen() { listenRequests += 1 }
}

/// Asks for the permission at the first action that needs it, never at launch, and only once per
/// launch: a second prompt in the same run would only nag, so later attempts show the line alone.
@MainActor
public final class PostEventGate {
    public static let missingText =
        "Flash needs accessibility access to paste and lock the screen. Allow Flash in System Settings > Privacy & Security."

    public let access: PostEventAccess
    public private(set) var hasRequested = false
    /// Set once the permission sheet exists: a missing grant then opens the sheet, which asks for the
    /// failing check itself, instead of the bare system prompt.
    public var onMissing: (@MainActor () -> Void)?

    public init(access: PostEventAccess) {
        self.access = access
    }

    /// True when the action may post now. False means it must not run; the caller shows
    /// `missingText`.
    public func allow() -> Bool {
        if access.isGranted { return true }
        if let onMissing {
            onMissing()
            return false
        }
        requestPostOnce()
        return false
    }

    /// The post-events prompt, at most once per launch: a second prompt in the same run would only
    /// nag. True when this call showed it.
    @discardableResult
    public func requestPostOnce() -> Bool {
        guard !hasRequested else { return false }
        hasRequested = true
        access.request()
        return true
    }
}

/// One posted keyboard event.
public struct PostedKey: Equatable, Sendable {
    public var keyCode: UInt16
    public var keyDown: Bool
    public var flags: CGEventFlags
    public var tap: CGEventTapLocation
    public var userData: Int64

    /// Builds the down/up pair for one synthetic key press tagged as Flash's own event.
    public static func press(
        keyCode: UInt16, flags: CGEventFlags, tap: CGEventTapLocation, userData: Int64 = OwnEventTag.userData
    ) -> [PostedKey] {
        [
            PostedKey(keyCode: keyCode, keyDown: true, flags: flags, tap: tap, userData: userData),
            PostedKey(keyCode: keyCode, keyDown: false, flags: flags, tap: tap, userData: userData),
        ]
    }
}

/// Posts keyboard events; a fake in the tests records them.
@MainActor
public protocol EventPoster: AnyObject {
    func post(_ key: PostedKey)
    func post(_ key: PostedMediaKey)
    /// The modifier keys the user holds right now.
    func heldModifiers() -> CGEventFlags
}

extension EventPoster {
    public func post(_ key: PostedMediaKey) {}
}

/// Posts through a combined-session event source: "If your program is posting events from within
/// a login session, you should use this source state". The private state is "for very
/// specialized applications such as remote control programs", so it is not used; explicit flags on
/// every event keep a held key from leaking into the posted one instead.
@MainActor
public final class SystemEventPoster: EventPoster {
    public init() {}

    public func post(_ key: PostedKey) {
        guard let source = CGEventSource(stateID: .combinedSessionState) else { return }
        source.userData = key.userData
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: key.keyCode, keyDown: key.keyDown) else {
            return
        }
        event.flags = key.flags
        event.post(tap: key.tap)
    }

    public func post(_ key: PostedMediaKey) {
        key.makeCGEvent()?.post(tap: key.tap)
    }

    public func heldModifiers() -> CGEventFlags {
        CGEventSource.flagsState(.hidSystemState).intersection(ModifierRelease.heldFlags)
    }
}

/// Interval between modifier-release checks on the main scheduler.
private let modifierPollStep: Duration = .milliseconds(10)

/// Waits (10 ms steps, at most 250 ms) until the user lets go of every modifier key, then posts
/// `keys` with their own explicit flags; after 250 ms it posts anyway. The ⌘ of ⌘Enter is usually
/// still down when an action starts.
@MainActor
func postWhenModifiersAreUp(
    _ keys: [PostedKey], poster: EventPoster, scheduler: Scheduler, waited: Duration = .zero,
    done: @escaping @MainActor () -> Void
) {
    if poster.heldModifiers().isEmpty || waited >= ModifierRelease.timeout {
        for key in keys {
            poster.post(key)
        }
        done()
        return
    }
    scheduler.schedule(after: modifierPollStep) {
        postWhenModifiersAreUp(
            keys, poster: poster, scheduler: scheduler, waited: waited + modifierPollStep, done: done)
    }
}
