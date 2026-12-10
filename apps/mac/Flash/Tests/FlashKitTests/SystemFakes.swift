import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

/// Records every route the system runner takes; answers from `statuses`.
final class FakePlatform: SystemPlatform, AppleEventPlatform, @unchecked Sendable {
    struct HiddenStartRecord: Equatable, Sendable {
        let bundleID: String
        let activates: Bool
        let hides: Bool
        let addsToRecentItems: Bool
    }

    struct Recorded: Sendable {
        var calls: [String] = []
        var events: [AppleEventRequest] = []
        var tools: [(String, [String])] = []
        var ejected: [URL] = []
        var opened: [String] = []
        var startedHidden: [String] = []
        var startedHiddenOptions: [HiddenStartRecord] = []
        var permissionCalls: [(AppleEventRequest, Bool)] = []
        var mainThread: [String: Bool] = [:]
    }

    let state = Mutex(Recorded())
    let status = Mutex<Int32>(0)
    /// Optional scripted responder evaluated before `sendReplies` and `status`.
    let sendHandler = Mutex<(@Sendable (AppleEventRequest) -> AppleEventReply)?>(nil)
    /// Optional per-event semaphores signalled/waited inside `send` (used to test serial vs separate lanes).
    let sendEntered = Mutex<[String: DispatchSemaphore]>([:])
    let sendGate = Mutex<[String: DispatchSemaphore]>([:])
    /// Optional per-event send replies (checked before `status`).
    let sendReplies = Mutex<[AEEventID: AppleEventReply]>([:])
    /// Per-event permission status returned by `automationPermission`; defaults to `-1744`.
    let permissionStatuses = Mutex<[AEEventID: Int32]>([:])
    /// Bundles treated as running; `nil` means every bundle is running (default for existing tests).
    let runningBundles = Mutex<Set<String>?>(nil)
    /// Whether `startHidden` succeeds and marks the bundle as running.
    let startHiddenSucceeds = Mutex<Bool>(true)
    /// When true, `startHidden` does not invoke its completion until `completeStartHidden` is called.
    let deferStartHidden = Mutex<Bool>(false)
    private let pendingStartHidden = Mutex<[@MainActor (Bool) -> Void]>([])
    /// When non-nil, `automationPermission` blocks on this semaphore until signalled.
    let permissionGate = Mutex<DispatchSemaphore?>(nil)
    /// Signalled as soon as `automationPermission` enters the blocking call.
    let permissionEntered = Mutex<DispatchSemaphore?>(nil)
    let volumes = Mutex<[MountedVolume]>([])
    /// Volumes that are gone once another one was ejected (two partitions of one device).
    let goneAfterEject = Mutex<Set<URL>>([])
    let failEject = Mutex<Set<URL>>([])

    private func record(_ name: String) {
        let main = Thread.isMainThread
        state.withLock {
            $0.calls.append(name)
            $0.mainThread[name] = main
        }
    }

    func sleepSystem() -> Int32 {
        record("sleep")
        return status.withLock { $0 }
    }

    func send(_ request: AppleEventRequest) -> AppleEventReply {
        record("send")
        state.withLock { $0.events.append(request) }
        if let bundle = request.target.bundleID {
            if let entered = sendEntered.withLock({ $0[bundle] }) {
                entered.signal()
            }
            if let gate = sendGate.withLock({ $0[bundle] }) {
                gate.wait()
            }
        }
        if let handler = sendHandler.withLock({ $0 }) {
            return handler(request)
        }
        if let reply = sendReplies.withLock({ $0[request.eventID] }) {
            return reply
        }
        return AppleEventReply(status: status.withLock { $0 })
    }

    func automationPermission(_ request: AppleEventRequest, askUserIfNeeded: Bool) -> Int32 {
        record("permission")
        state.withLock { $0.permissionCalls.append((request, askUserIfNeeded)) }
        if let entered = permissionEntered.withLock({ $0 }) {
            entered.signal()
        }
        if let gate = permissionGate.withLock({ $0 }) {
            gate.wait()
        }
        return permissionStatuses.withLock { $0[request.eventID] } ?? Int32(errAEEventWouldRequireUserConsent)
    }

    func isRunning(bundleID: String) -> Bool {
        guard let set = runningBundles.withLock({ $0 }) else { return true }
        return set.contains(bundleID)
    }

    func startHidden(
        bundleID: String, hides: Bool, addsToRecentItems: Bool, done: @escaping @MainActor (Bool) -> Void
    ) {
        let config = MacAppleEventPlatform.hiddenOpenConfiguration(
            hides: hides, addsToRecentItems: addsToRecentItems)
        let optionRecord = HiddenStartRecord(
            bundleID: bundleID,
            activates: config.activates,
            hides: config.hides,
            addsToRecentItems: config.addsToRecentItems)
        state.withLock {
            $0.startedHidden.append(bundleID)
            $0.startedHiddenOptions.append(optionRecord)
        }
        if deferStartHidden.withLock({ $0 }) {
            pendingStartHidden.withLock { $0.append(done) }
            return
        }
        let ok = startHiddenSucceeds.withLock { $0 }
        if ok {
            runningBundles.withLock {
                if $0 != nil { $0?.insert(bundleID) }
            }
        }
        Task { @MainActor in done(ok) }
    }

    @MainActor
    func completeStartHidden(started: Bool) {
        let callbacks = pendingStartHidden.withLock { list -> [@MainActor (Bool) -> Void] in
            let copy = list
            list.removeAll()
            return copy
        }
        for callback in callbacks {
            callback(started)
        }
    }

    func runTool(_ path: String, arguments: [String]) -> Int32 {
        record("tool")
        state.withLock { $0.tools.append((path, arguments)) }
        return status.withLock { $0 }
    }

    func mountedVolumes() -> [MountedVolume] {
        record("volumes")
        return volumes.withLock { $0 }
    }

    func isMounted(_ url: URL) -> Bool {
        let ejected = state.withLock { $0.ejected }
        let gone = goneAfterEject.withLock { $0 }
        return !ejected.contains(url) && !(gone.contains(url) && !ejected.isEmpty)
    }

    func eject(_ url: URL) -> Int? {
        record("eject")
        if failEject.withLock({ $0.contains(url) }) { return Int(EBUSY) }
        state.withLock { $0.ejected.append(url) }
        return nil
    }

    @MainActor
    func openApplication(at path: String, completion: @escaping @MainActor (Bool) -> Void) {
        state.withLock { $0.opened.append(path) }
        completion(true)
    }

    var recorded: Recorded { state.withLock { $0 } }
}

@MainActor
final class FakeAccess: PostEventAccess {
    var granted: Bool
    /// The listen check; follows `granted` unless a test sets it apart.
    var listen: Bool?
    private(set) var requests = 0
    private(set) var listenRequests = 0

    init(granted: Bool, listen: Bool? = nil) {
        self.granted = granted
        self.listen = listen
    }
    var isGranted: Bool { granted }
    var canListen: Bool { listen ?? granted }
    func request() -> Bool {
        requests += 1
        return granted
    }
    func requestListen() { listenRequests += 1 }
}

@MainActor
final class FakePoster: EventPoster {
    private(set) var posted: [(key: PostedKey, at: Duration)] = []
    private(set) var postedMedia: [PostedMediaKey] = []
    /// Modifiers held until the clock passes this time.
    var heldUntil: Duration = .zero
    var held: CGEventFlags = .maskCommand
    var clock: (() -> Duration)?

    func post(_ key: PostedKey) {
        posted.append((key, clock?() ?? .zero))
    }

    func post(_ key: PostedMediaKey) {
        postedMedia.append(key)
    }

    func heldModifiers() -> CGEventFlags {
        (clock?() ?? .zero) < heldUntil ? held : []
    }
}

@MainActor
final class FakePasteboard: PasteboardAccess {
    var accessBehavior = PasteboardBehavior.alwaysAllow
    var changeCount = 1
    var items: [SavedItem] = [SavedItem(entries: [("public.utf8-plain-text", Data("old".utf8))])]
    private(set) var writes: [(text: String, markers: [String])] = []
    private(set) var restored: [[SavedItem]] = []
    private(set) var copies: [String] = []
    private(set) var markedCopies: [String] = []
    private(set) var reads = 0
    var isTooLarge = false
    /// Called on each restore, to order it against other teardown work.
    var onRestore: (() -> Void)?

    func items(keeping keep: (String) -> Bool, limit: Int) -> [SavedItem]? {
        reads += 1
        if isTooLarge { return nil }
        return items.map { SavedItem(entries: $0.entries.filter { keep($0.type) }) }
    }

    func write(_ text: String, markers: [String]) -> Int {
        writes.append((text, markers))
        // What the real pasteboard then holds, so a later save reads Flash's own write.
        items = [SavedItem(entries: [("public.utf8-plain-text", Data(text.utf8))] + markers.map { ($0, Data()) })]
        changeCount += 1
        return changeCount
    }

    func restore(_ items: [SavedItem]) -> Int {
        restored.append(items)
        onRestore?()
        self.items = items
        changeCount += 1
        return changeCount
    }

    func copy(_ text: String) {
        copies.append(text)
        changeCount += 1
    }

    func copyMarked(_ text: String) {
        markedCopies.append(text)
        writes.append((text, [ClipMarkers.own]))
        changeCount += 1
    }

    private(set) var clipWrites: [ClipPayload] = []
    private(set) var imageCopies: [(data: Data, typeIdentifier: String)] = []
    private(set) var imageWrites: [(data: Data, typeIdentifier: String, markers: [String])] = []
    /// A clip whose file is gone writes nothing.
    var isClipFileGone = false

    func copyImageData(_ data: Data, typeIdentifier: String) {
        imageCopies.append((data, typeIdentifier))
        changeCount += 1
    }

    func writeImageData(_ data: Data, typeIdentifier: String, markers: [String]) -> Int {
        imageWrites.append((data, typeIdentifier, markers))
        items = [SavedItem(entries: [(typeIdentifier, data)] + markers.map { ($0, Data()) })]
        changeCount += 1
        return changeCount
    }

    func writeClip(_ clip: ClipPayload) -> Int? {
        guard !isClipFileGone else { return nil }
        clipWrites.append(clip)
        items = [SavedItem(entries: [("public.utf8-plain-text", Data(clip.text.utf8))])]
        changeCount += 1
        return changeCount
    }
}

@MainActor
final class FakeActivator: AppActivator {
    private(set) var calls: [String] = []
    /// Called on every activation attempt with the step name ("activate" or "ignoring").
    var onAttempt: ((String) -> Void)?

    func activate() {
        calls.append("activate")
        onAttempt?("activate")
    }

    func activateIgnoringOtherApps() {
        calls.append("ignoring")
        onAttempt?("ignoring")
    }

    func setRegularPolicy(_ regular: Bool) {
        calls.append(regular ? "regular" : "accessory")
    }
}

@MainActor
final class FakeKeyMonitor: KeyPressMonitor {
    private(set) var starts = 0
    private(set) var stops = 0
    private(set) var isRunning = false
    private var handler: (@MainActor (UInt16, NSEvent.ModifierFlags) -> Void)?

    func start(_ handler: @escaping @MainActor (UInt16, NSEvent.ModifierFlags) -> Void) {
        starts += 1
        isRunning = true
        self.handler = handler
    }

    func stop() {
        guard isRunning else { return }
        stops += 1
        isRunning = false
        handler = nil
    }

    func press(_ keyCode: Int, _ flags: NSEvent.ModifierFlags = []) {
        handler?(UInt16(keyCode), flags)
    }
}

@MainActor
final class FakeRunner: SystemCommandRunner {
    private(set) var ran: [String] = []
    var outcome: SystemCommandOutcome = .succeeded

    func run(_ name: String, done: @escaping @MainActor (SystemCommandOutcome) -> Void) {
        ran.append(name)
        done(outcome)
    }
}

@MainActor
final class FakePaster: Paster {
    private(set) var pasted: [(String, Bool)] = []
    var outcome = PasteOutcome.started

    func paste(_ text: String, restore: Bool) -> PasteOutcome {
        pasted.append((text, restore))
        return outcome
    }

    func finishPendingRestore() {}

    var prepareAnswer = true
    private(set) var clipPastes: [ClipPayload] = []
    private(set) var clipCopies: [ClipPayload] = []
    private(set) var imagePastes: [(data: Data, typeIdentifier: String)] = []

    func pasteImage(_ data: Data, typeIdentifier: String) -> PasteOutcome {
        imagePastes.append((data, typeIdentifier))
        return outcome
    }

    func prepareTemporaryPaste() -> Bool {
        prepareAnswer
    }

    func pasteClip(_ clip: ClipPayload) -> PasteOutcome {
        clipPastes.append(clip)
        return outcome
    }

    func copyClip(_ clip: ClipPayload) -> PasteOutcome {
        clipCopies.append(clip)
        return .started
    }
}
