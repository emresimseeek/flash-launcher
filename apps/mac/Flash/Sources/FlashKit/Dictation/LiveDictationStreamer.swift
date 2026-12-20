import AppKit
import Carbon.HIToolbox
import CoreGraphics
import Foundation

/// Minimal Unicode extended-grapheme-cluster edit transforming `emitted` into `target`.
public struct LiveDictationDiff: Equatable, Sendable {
    public let eraseCount: Int
    public let insertText: String

    public init(eraseCount: Int, insertText: String) {
        self.eraseCount = eraseCount
        self.insertText = insertText
    }

    public var isEmpty: Bool { eraseCount == 0 && insertText.isEmpty }

    /// Computes the longest common prefix in Swift `Character` (extended grapheme clusters) so
    /// diacritics and composed characters (e.g. Turkish `ç, ğ, ı, İ, ö, ş, ü`) are never split.
    public static func compute(from emitted: String, to target: String) -> LiveDictationDiff {
        let oldChars = Array(emitted)
        let newChars = Array(target)
        let limit = min(oldChars.count, newChars.count)
        var lcp = 0
        while lcp < limit && oldChars[lcp] == newChars[lcp] {
            lcp += 1
        }
        let eraseCount = oldChars.count - lcp
        let insertText = lcp < newChars.count ? String(newChars[lcp...]) : ""
        return LiveDictationDiff(eraseCount: eraseCount, insertText: insertText)
    }
}

/// How `LiveDictationStreamer.finish(finalText:)` resolved final delivery for a `.cursor` session.
public enum LiveDictationFinishOutcome: Equatable, Sendable {
    /// Applied the final minimal LCP diff directly into the focused input; caller must not paste.
    case appliedLiveDiff
    /// Streamer had already emitted text earlier, then detached (focus changed, user typed, or
    /// secure input became active); caller must not paste or backspace into the current app.
    case detachedAfterEmitting
    /// Live streaming was inactive or never emitted any text; caller should use standard batch paste.
    case useBatchPaste
}

/// Platform seam for live dictation keystroke injection, focus verification, secure-field detection,
/// and foreign keystroke monitoring. Faked in unit tests so no live OS events or IPC run.
@MainActor
public protocol LiveDictationTyping: AnyObject {
    /// True when Flash holds PostEvent / Accessibility permission to post synthetic key events.
    var canPostEvents: Bool { get }
    /// Synchronous check of `IsSecureEventInputEnabled()`.
    var isSecureEventInputEnabled: Bool { get }
    /// Probes asynchronously whether `pid`'s focused AX element has `kAXSecureTextFieldSubrole`.
    func probeSecureTextField(pid: pid_t, done: @escaping @MainActor (Bool) -> Void)
    /// The currently frontmost app's PID and bundle identifier, if any.
    func frontmostApplication() -> (pid: pid_t, bundleID: String?)?
    /// Flash's own PID and bundle identifier.
    var ownProcess: (pid: pid_t, bundleID: String?) { get }
    /// Activates the running app matching `bundleID` and returns its PID if found.
    func activateApplication(bundleID: String) -> pid_t?
    /// Posts `eraseCount` `kVK_Delete` keystrokes followed by `insertText` as Unicode `CGEvent`s,
    /// all tagged `OwnEventTag.userData` without touching the clipboard.
    func applyEdit(eraseCount: Int, insertText: String)
    /// Watches for non-Flash `keyDown` events (filtering out `OwnEventTag.userData` / own PID) and
    /// invokes `onForeignKeyDown` with the virtual key code on the main actor. Returns an opaque
    /// token for removal. The observer never consumes or blocks the key event.
    func startForeignKeyMonitor(_ onForeignKeyDown: @escaping @MainActor (UInt32) -> Void) -> AnyObject?
    /// Stops a monitor previously returned by `startForeignKeyMonitor(_:)`.
    func stopForeignKeyMonitor(_ token: AnyObject)
}

/// Production `LiveDictationTyping` built on Flash's `KeyInjector`, `OwnEventTag`, and
/// `KeyVisualizerFocusReader`. Never touches `NSPasteboard` and never logs dictated text.
@MainActor
public final class SystemLiveDictationTyper: LiveDictationTyping {
    private final class MonitorToken {
        var global: Any?
        var local: Any?
    }

    private let injector: KeyInjector
    private let lane: KeyLane
    private let access: PostEventAccess
    private let focusReader: KeyVisualizerFocusReader
    private let secureInput: @MainActor () -> Bool

    public init(
        poster: InjectorPoster = TaggedEventSource(),
        lane: KeyLane = KeyLane(),
        access: PostEventAccess,
        focusReader: KeyVisualizerFocusReader = SystemKeyVisualizerFocusReader(),
        secureInput: @escaping @MainActor () -> Bool = { IsSecureEventInputEnabled() }
    ) {
        self.lane = lane
        self.injector = KeyInjector(poster: poster, lane: lane)
        self.access = access
        self.focusReader = focusReader
        self.secureInput = secureInput
    }

    public var canPostEvents: Bool { access.isGranted }

    public var isSecureEventInputEnabled: Bool { secureInput() }

    public func probeSecureTextField(pid: pid_t, done: @escaping @MainActor (Bool) -> Void) {
        focusReader.read(pid: pid) { reading in
            if case .readable(let isSecureField, _) = reading {
                done(isSecureField)
            } else {
                done(false)
            }
        }
    }

    public func frontmostApplication() -> (pid: pid_t, bundleID: String?)? {
        guard let app = NSWorkspace.shared.frontmostApplication else { return nil }
        return (app.processIdentifier, app.bundleIdentifier)
    }

    public var ownProcess: (pid: pid_t, bundleID: String?) {
        (ProcessInfo.processInfo.processIdentifier, Bundle.main.bundleIdentifier)
    }

    public func activateApplication(bundleID: String) -> pid_t? {
        guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).first else {
            return nil
        }
        app.activate()
        return app.processIdentifier
    }

    public func applyEdit(eraseCount: Int, insertText: String) {
        if eraseCount > 0 {
            injector.erase(eraseCount)
        }
        if !insertText.isEmpty {
            let abortFrom = lane.abortGeneration.load(ordering: .relaxed)
            _ = injector.type(insertText, abortFrom: abortFrom)
        }
    }

    public func startForeignKeyMonitor(_ onForeignKeyDown: @escaping @MainActor (UInt32) -> Void) -> AnyObject? {
        let ownPID = Int64(ProcessInfo.processInfo.processIdentifier)
        let isOwnEvent: (NSEvent) -> Bool = { event in
            guard let cg = event.cgEvent else { return false }
            let userData = cg.getIntegerValueField(.eventSourceUserData)
            let sourcePID = cg.getIntegerValueField(.eventSourceUnixProcessID)
            return userData == OwnEventTag.userData || (sourcePID != 0 && sourcePID == ownPID)
        }
        let token = MonitorToken()
        token.global = NSEvent.addGlobalMonitorForEvents(matching: .keyDown) { event in
            guard !isOwnEvent(event) else { return }
            let keyCode = UInt32(event.keyCode)
            MainActor.assumeIsolated { onForeignKeyDown(keyCode) }
        }
        token.local = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            if !isOwnEvent(event) {
                let keyCode = UInt32(event.keyCode)
                MainActor.assumeIsolated { onForeignKeyDown(keyCode) }
            }
            // Always return the event: Enter/F12 stop shortcuts must reach the focused app.
            return event
        }
        return token
    }

    public func stopForeignKeyMonitor(_ token: AnyObject) {
        guard let monitor = token as? MonitorToken else { return }
        if let global = monitor.global {
            monitor.global = nil
            NSEvent.removeMonitor(global)
        }
        if let local = monitor.local {
            monitor.local = nil
            NSEvent.removeMonitor(local)
        }
    }
}

/// Streams live speech partials directly into the background focused input via grapheme-cluster
/// LCP diffs, debouncing rapid mid-word updates and detaching cleanly on focus changes, manual
/// user typing, or secure input fields. Spoken text is never logged.
@MainActor
public final class LiveDictationStreamer {
    private let typer: LiveDictationTyping
    private let scheduler: Scheduler
    private let debounceInterval: Duration
    private let activationDelay: Duration

    public private(set) var isActive = false
    public private(set) var isDetached = false
    public private(set) var emittedText = ""
    public private(set) var targetPID: pid_t?

    private var isReadyToEmit = false
    private var secureFieldDetected = false
    private var pendingText: String?
    private var debounceWork: (any ScheduledWork)?
    private var activationWork: (any ScheduledWork)?
    private var foreignKeyToken: AnyObject?
    private var triggerKeyCode: UInt32?
    private var sessionGeneration: UInt64 = 0

    public var hasEmitted: Bool { !emittedText.isEmpty }

    /// Called when Return/Enter sends the current message mid-dictation so the engine can start a
    /// fresh utterance buffer while live typing stays attached.
    public var onReturnReset: (@MainActor () -> Void)?

    public init(
        typer: LiveDictationTyping,
        scheduler: Scheduler,
        debounceInterval: Duration = DictationMetrics.liveDebounceInterval,
        activationDelay: Duration = DictationMetrics.pasteDelay
    ) {
        self.typer = typer
        self.scheduler = scheduler
        self.debounceInterval = debounceInterval
        self.activationDelay = activationDelay
    }

    isolated deinit {
        cancel()
    }

    /// Starts a live streaming session if all safety and configuration guards allow it.
    /// Returns `true` when live streaming is armed for this session.
    @discardableResult
    public func begin(
        target: DictationTarget, engineKind: DictationEngineKind, liveTypingEnabled: Bool,
        triggerKeyCode: UInt32? = nil
    ) -> Bool {
        cancel()
        guard liveTypingEnabled, engineKind.supportsLivePartials else { return false }
        guard case .cursor(let bundleID) = target else { return false }
        guard typer.canPostEvents, !typer.isSecureEventInputEnabled else { return false }

        sessionGeneration &+= 1
        let generation = sessionGeneration
        isActive = true
        isDetached = false
        emittedText = ""
        targetPID = nil
        isReadyToEmit = false
        secureFieldDetected = false
        pendingText = nil
        self.triggerKeyCode = triggerKeyCode

        foreignKeyToken = typer.startForeignKeyMonitor { [weak self] keyCode in
            self?.handleForeignKeyDown(keyCode)
        }

        let own = typer.ownProcess
        let front = typer.frontmostApplication()
        let flashIsFront =
            front == nil
            || front?.pid == own.pid
            || (own.bundleID != nil && front?.bundleID == own.bundleID)

        if !flashIsFront, let front {
            targetPID = front.pid
            isReadyToEmit = true
            probeSecureField(pid: front.pid, generation: generation)
        } else {
            if let bundleID, let pid = typer.activateApplication(bundleID: bundleID) {
                targetPID = pid
            }
            activationWork = scheduler.schedule(after: activationDelay) { [weak self] in
                self?.completeActivation(generation: generation)
            }
        }
        return true
    }

    /// Receives an incremental partial hypothesis from the speech engine.
    public func handlePartial(_ rawPartial: String) {
        guard isActive, !isDetached else { return }

        if isReadyToEmit, !verifyEnvironment() {
            detach()
            return
        }

        let normalized = Self.normalizePartial(rawPartial)
        if normalized.isEmpty && emittedText.isEmpty {
            return
        }

        if !isReadyToEmit {
            pendingText = normalized
            return
        }

        let diff = LiveDictationDiff.compute(from: emittedText, to: normalized)
        if diff.isEmpty {
            debounceWork?.cancel()
            debounceWork = nil
            pendingText = nil
            return
        }

        if Self.shouldFlushImmediately(diff: diff, target: normalized) {
            flushNow(normalized)
        } else {
            pendingText = normalized
            debounceWork?.cancel()
            debounceWork = scheduler.schedule(after: debounceInterval) { [weak self] in
                guard let self, let pending = self.pendingText else { return }
                self.flushNow(pending)
            }
        }
    }

    /// Cancels any queued sub-word debounce timer when stopping so raw partials do not race
    /// ahead of the formatted final transcript.
    public func stopStreamingPending() {
        debounceWork?.cancel()
        debounceWork = nil
        pendingText = nil
    }

    /// Applies the minimal final diff from `emittedText` to `rawFinal` if live streaming emitted
    /// text and remains safely attached, then tears down all session state.
    public func finish(finalText rawFinal: String) -> LiveDictationFinishOutcome {
        let wasActive = isActive
        let wasDetached = isDetached
        let hadEmitted = hasEmitted
        let emitted = emittedText
        let pid = targetPID
        let ready = isReadyToEmit
        let secureDetected = secureFieldDetected
        let canFinalize =
            wasActive && hadEmitted && !wasDetached && ready && !secureDetected
            && typer.canPostEvents && !typer.isSecureEventInputEnabled
            && typer.frontmostApplication()?.pid == pid

        cancel()

        guard wasActive else { return .useBatchPaste }
        guard hadEmitted else { return .useBatchPaste }
        guard canFinalize else { return .detachedAfterEmitting }

        let target = rawFinal.precomposedStringWithCanonicalMapping
        let diff = LiveDictationDiff.compute(from: emitted, to: target)
        if !diff.isEmpty {
            typer.applyEdit(eraseCount: diff.eraseCount, insertText: diff.insertText)
        }
        return .appliedLiveDiff
    }

    /// Immediately stops timers and monitors and clears session state without emitting keystrokes.
    public func cancel() {
        debounceWork?.cancel()
        debounceWork = nil
        activationWork?.cancel()
        activationWork = nil
        stopForeignKeyMonitor()
        isActive = false
        isDetached = false
        emittedText = ""
        targetPID = nil
        isReadyToEmit = false
        secureFieldDetected = false
        pendingText = nil
        triggerKeyCode = nil
        sessionGeneration &+= 1
    }

    // MARK: Internals

    private func handleForeignKeyDown(_ keyCode: UInt32) {
        guard isActive, !isDetached else { return }
        if let triggerKeyCode, keyCode == triggerKeyCode {
            // The dictation hotkey itself (e.g. F12) stops/resets through the controller; it must
            // never count as manual user typing or detach live streaming first.
            return
        }
        if keyCode == UInt32(kVK_Return) || keyCode == UInt32(kVK_ANSI_KeypadEnter) {
            // Never block Enter: let the message send, then forget the sent text so the next
            // utterance streams cleanly into the fresh input field.
            debounceWork?.cancel()
            debounceWork = nil
            activationWork?.cancel()
            activationWork = nil
            pendingText = nil
            emittedText = ""
            onReturnReset?()
            return
        }
        detach()
    }

    private func completeActivation(generation: UInt64) {
        activationWork = nil
        guard isActive, !isDetached, sessionGeneration == generation else { return }
        let own = typer.ownProcess
        guard let front = typer.frontmostApplication(), front.pid != own.pid else {
            detach()
            return
        }
        if let expected = targetPID, front.pid != expected {
            detach()
            return
        }
        targetPID = front.pid
        guard typer.canPostEvents, !typer.isSecureEventInputEnabled, !secureFieldDetected else {
            detach()
            return
        }
        isReadyToEmit = true
        probeSecureField(pid: front.pid, generation: generation)
        if let pending = pendingText, !isDetached {
            flushNow(pending)
        }
    }

    private func probeSecureField(pid: pid_t, generation: UInt64) {
        typer.probeSecureTextField(pid: pid) { [weak self] isSecure in
            guard let self, self.isActive, self.sessionGeneration == generation else { return }
            if isSecure {
                self.secureFieldDetected = true
                self.detach()
            }
        }
    }

    private func flushNow(_ target: String) {
        debounceWork?.cancel()
        debounceWork = nil
        pendingText = nil
        guard isActive, !isDetached, isReadyToEmit else { return }
        guard verifyEnvironment() else {
            detach()
            return
        }
        let diff = LiveDictationDiff.compute(from: emittedText, to: target)
        guard !diff.isEmpty else { return }
        typer.applyEdit(eraseCount: diff.eraseCount, insertText: diff.insertText)
        emittedText = target
    }

    private func verifyEnvironment() -> Bool {
        guard typer.canPostEvents, !typer.isSecureEventInputEnabled, !secureFieldDetected else {
            return false
        }
        guard let targetPID, let front = typer.frontmostApplication(), front.pid == targetPID else {
            return false
        }
        return true
    }

    private func detach() {
        isDetached = true
        debounceWork?.cancel()
        debounceWork = nil
        activationWork?.cancel()
        activationWork = nil
        pendingText = nil
        stopForeignKeyMonitor()
    }

    private func stopForeignKeyMonitor() {
        if let token = foreignKeyToken {
            foreignKeyToken = nil
            typer.stopForeignKeyMonitor(token)
        }
    }

    private static func normalizePartial(_ raw: String) -> String {
        let stripped = String(raw.drop(while: { $0.isWhitespace || $0.isNewline }))
        return stripped.precomposedStringWithCanonicalMapping
    }

    private static func shouldFlushImmediately(diff: LiveDictationDiff, target: String) -> Bool {
        if let last = target.last, last.isWhitespace || last.isPunctuation {
            return true
        }
        return diff.insertText.contains(where: { $0.isWhitespace || $0.isPunctuation })
    }
}
