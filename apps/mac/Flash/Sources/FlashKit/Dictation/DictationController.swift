import AppKit
import FlashCore
import Foundation

/// Puts dictated text at the cursor of the app that was in front; faked in tests.
@MainActor
public protocol DictationInserting: AnyObject {
    /// Pastes `text` into `bundleID`'s focused field; false when Flash may not post the paste.
    func insert(_ text: String, into bundleID: String?) -> Bool
}

/// The pill's window, behind a protocol so logic tests never order a panel on screen.
@MainActor
public protocol DictationPillHosting: AnyObject {
    var model: DictationPillModel { get }
    var isShown: Bool { get }
    func present()
    func dismiss()
}

extension DictationOverlayPanel: DictationPillHosting {}

/// Offline dictation anywhere: the hotkey's toggle/hold/double-tap rules, sound ducking, the
/// waveform pill, then the core's vocabulary and per-app styling, and finally the paste (or a Flash
/// Note) and the history entry. What was said is never logged.
@MainActor
public final class DictationController {
    /// Where the controller is in one dictation.
    public enum Phase: Equatable, Sendable {
        case idle, starting, listening, transcribing
    }

    public static let noteTitle = "Dictations"

    private let core: CoreClient
    private let engineFor: @MainActor (DictationEngineKind) -> DictationEngine
    private let ducker: DictationAudioDucker
    private let pill: DictationPillHosting
    private let inserter: DictationInserting
    private let liveStreamer: LiveDictationStreamer?
    private let timers: RepeatingTimers
    private let log: LogSink
    private let now: @MainActor () -> Int64

    public private(set) var phase: Phase = .idle
    public private(set) var trigger: DictationTrigger
    public private(set) var target: DictationTarget = .cursor(bundleID: nil)
    private var engine: DictationEngine?
    private var startedAtMs: Int64 = 0
    private var holdPoll: (any ScheduledWork)?
    private var defaultVocabulary: [String]?

    /// Whether the hotkey's key is still down; set by the app for `hold` mode, nil in tests that
    /// release by hand.
    public var isTriggerHeld: (@MainActor () -> Bool)?
    /// A short line for the launcher (an error, "Pasted", "Saved to Flash Notes").
    public var onStatus: (@MainActor (String) -> Void)?
    /// Recording or transcribing started or ended.
    public var onActiveChange: (@MainActor (Bool) -> Void)?
    /// Takes the text of a `.handoff` dictation; used once, then cleared.
    public var onHandoff: (@MainActor (String) -> Void)?
    /// Fallback when Accessibility auto-paste is refused: copies text to the clipboard so nothing
    /// spoken is lost.
    public var onClipboardFallback: (@MainActor (String) -> Void)?

    public init(
        core: CoreClient, engineFor: @escaping @MainActor (DictationEngineKind) -> DictationEngine,
        ducker: DictationAudioDucker, pill: DictationPillHosting, inserter: DictationInserting,
        timers: RepeatingTimers, log: LogSink,
        liveStreamer: LiveDictationStreamer? = nil,
        now: @escaping @MainActor () -> Int64 = { DictationMetrics.nowMs() }
    ) {
        self.core = core
        self.engineFor = engineFor
        self.ducker = ducker
        self.pill = pill
        self.inserter = inserter
        self.liveStreamer = liveStreamer
        self.timers = timers
        self.log = log
        self.now = now
        self.trigger = DictationTrigger(mode: .toggle, doubleTapWindowMs: DictationMetrics.doubleTapWindowMs)
        pill.model.onStop = { [weak self] in self?.stop() }
        pill.model.onCancel = { [weak self] in self?.cancel() }
    }

    public var isActive: Bool { phase != .idle }

    // MARK: Settings

    public var isEnabled: Bool { core.boolSetting("dictation.enabled") ?? true }
    public var engineKind: DictationEngineKind {
        DictationEngineKind(rawValue: core.stringSetting("dictation.engine") ?? "") ?? .appleSpeech
    }
    public var triggerMode: DictationTriggerMode {
        DictationTriggerMode(rawValue: core.stringSetting("dictation.hotkey_mode") ?? "") ?? .toggle
    }
    public var duckMode: DictationDuckMode {
        DictationDuckMode(rawValue: core.stringSetting("dictation.duck_audio") ?? "") ?? .duck
    }
    public var languageSetting: String {
        core.stringSetting("dictation_locale.language") ?? "auto"
    }
    public var liveTyping: Bool {
        core.boolSetting("dictation.live_typing") ?? true
    }

    /// Custom terms first, then the built-in list the core ships, for engines that take hints.
    public func vocabulary() -> [String] {
        if defaultVocabulary == nil {
            let json = (try? core.dictationCommandJSON(FocusJSON.command("default_vocabulary"))) ?? "[]"
            defaultVocabulary = FocusJSON.decode([String].self, json) ?? []
        }
        var seen = Set<String>()
        return (core.stringListSetting("dictation.vocabulary") + (defaultVocabulary ?? [])).filter {
            seen.insert($0.lowercased()).inserted
        }
    }

    // MARK: Triggers

    /// The Dictate command ran. A hotkey press follows the hotkey mode; the launcher and the menu
    /// start or stop at once, since they have no key to hold or tap twice.
    public func commandInvoked(_ target: DictationTarget, fromHotkey: Bool) {
        guard isEnabled else {
            onStatus?("Dictation is off: Settings > Dictation")
            return
        }
        trigger.mode = triggerMode
        let effect: DictationTriggerEffect
        if fromHotkey {
            effect = trigger.press(atMs: now())
        } else if isActive {
            effect = .stop
        } else {
            effect = trigger.startDirectly()
        }
        switch effect {
        case .start:
            begin(target, holdsKey: fromHotkey && trigger.mode == .hold)
        case .stop:
            stop()
        case .none:
            if case .armed = trigger.phase { onStatus?("Press again to dictate") }
        }
    }

    /// The hotkey's key came up (hold mode).
    public func hotkeyReleased() {
        if trigger.release(atMs: now()) == .stop {
            stop()
        }
    }

    // MARK: Lifecycle

    private func begin(_ target: DictationTarget, holdsKey: Bool) {
        guard phase == .idle else { return }
        self.target = target
        phase = .starting
        startedAtMs = now()
        let activeEngineKind = engineKind
        let engine = engineFor(activeEngineKind)
        self.engine = engine
        engine.onLevel = { [weak self] level in self?.pill.model.push(level: level) }
        engine.onPartial = { [weak self] text in
            guard let self else { return }
            self.pill.model.state.partial = text
            self.liveStreamer?.handlePartial(text)
        }
        engine.onFailure = { [weak self] error in self?.fail(error) }
        pill.model.resetLevels()
        pill.model.state = DictationPillState(
            phase: .listening,
            style: previewStyle(for: target),
            languageBadge: DictationLocaleCapabilities.shortLanguageBadge(for: languageSetting),
            target: target)
        pill.present()
        onActiveChange?(true)
        engine.start(vocabulary: vocabulary()) { [weak self] error in
            guard let self, self.phase == .starting, self.engine === engine else {
                // Stopped or cancelled while starting: whatever the engine opened is closed again.
                if error == nil { engine.cancel() }
                return
            }
            if let error {
                self.fail(error)
                return
            }
            self.phase = .listening
            self.liveStreamer?.begin(
                target: target, engineKind: activeEngineKind, liveTypingEnabled: self.liveTyping)
            // Ducked only once the microphone really listens, so a refused start changes nothing.
            self.ducker.begin(self.duckMode)
            if holdsKey { self.startHoldPoll() }
        }
    }

    /// Stop: transcribe what was heard and deliver it.
    public func stop() {
        guard phase == .listening || phase == .starting, let engine else { return }
        if phase == .starting {
            // Nothing was heard yet, so there is nothing to transcribe.
            engine.cancel()
            finishSession()
            return
        }
        stopHoldPoll()
        liveStreamer?.stopStreamingPending()
        trigger.reset()
        phase = .transcribing
        ducker.restore()
        pill.model.state.phase = .transcribing
        engine.finish { [weak self] result in
            guard let self, self.engine === engine else { return }
            switch result {
            case .success(let text): self.deliver(text)
            case .failure(let error): self.fail(error)
            }
        }
    }

    /// Cancel: drop what was heard; nothing is pasted or saved.
    public func cancel() {
        guard isActive else { return }
        engine?.cancel()
        finishSession()
        onStatus?("Dictation cancelled")
    }

    private func fail(_ error: DictationEngineError) {
        guard isActive else { return }
        engine?.cancel()
        finishSession()
        onStatus?(error.message)
        log.write(.warn, "dictation stopped with an error")
    }

    /// The one teardown every end runs: the sound comes back, the pill goes, the trigger resets.
    private func finishSession() {
        stopHoldPoll()
        liveStreamer?.cancel()
        ducker.restore()
        trigger.reset()
        engine = nil
        phase = .idle
        pill.dismiss()
        pill.model.state.partial = ""
        onActiveChange?(false)
    }

    private func deliver(_ raw: String) {
        let target = self.target
        let duration = max(0, now() - startedAtMs)
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            finishSession()
            onStatus?("Nothing was heard")
            return
        }
        let appID = Self.appID(of: target)
        let formatted = format(trimmed, appID: appID)
        let liveOutcome: LiveDictationFinishOutcome
        if case .cursor = target {
            liveOutcome = liveStreamer?.finish(finalText: formatted.text) ?? .useBatchPaste
        } else {
            liveOutcome = .useBatchPaste
        }
        finishSession()
        switch target {
        case .cursor(let bundleID):
            switch liveOutcome {
            case .appliedLiveDiff:
                break
            case .detachedAfterEmitting:
                onClipboardFallback?(formatted.text)
                onStatus?("Live typing paused — full dictation copied to clipboard")
                _ = try? core.dictationCommandJSON(
                    DictationJSON.historyAdd(
                        text: formatted.text, appID: appID, style: formatted.parsedStyle, durationMs: duration))
                log.write(.info, "dictation delivered target=cursor mode=detached")
                return
            case .useBatchPaste:
                // A paste speaks for itself; if Accessibility is not granted yet, copy to the
                // clipboard as a fallback so the user never loses what they said.
                if !inserter.insert(formatted.text, into: bundleID) {
                    onClipboardFallback?(formatted.text)
                    onStatus?("Copied dictation — allow Accessibility in Settings > Dictation to auto-paste")
                    _ = try? core.dictationCommandJSON(
                        DictationJSON.historyAdd(
                            text: formatted.text, appID: appID, style: formatted.parsedStyle, durationMs: duration))
                    log.write(.warn, "dictation paste refused (missing accessibility)")
                    return
                }
            }
        case .note:
            saveToNote(formatted.text)
        case .handoff:
            let handoff = onHandoff
            onHandoff = nil
            handoff?(formatted.text)
            // A prompt for Flash AI is not a dictation into an app, so it stays out of the history.
            return
        }
        _ = try? core.dictationCommandJSON(
            DictationJSON.historyAdd(
                text: formatted.text, appID: appID, style: formatted.parsedStyle, durationMs: duration))
        log.write(.info, "dictation delivered target=\(target == .note ? "note" : "cursor")")
    }

    static func appID(of target: DictationTarget) -> String {
        if case .cursor(let bundleID) = target { return bundleID ?? "" }
        return ""
    }

    /// Vocabulary and per-app style from the core; the raw text if the core cannot answer.
    public func format(_ text: String, appID: String) -> DictationFormatted {
        guard let json = try? core.dictationCommandJSON(DictationJSON.formatText(text, appID: appID)),
            let formatted = FocusJSON.decode(DictationFormatted.self, json)
        else { return DictationFormatted(text: text, style: DictationStyle.raw.rawValue) }
        return formatted
    }

    /// The style the badge shows before anything is said: the core's answer for the target app.
    private func previewStyle(for target: DictationTarget) -> DictationStyle {
        format("", appID: Self.appID(of: target)).parsedStyle
    }

    /// Appends to the "Dictations" note, creating it on first use.
    func saveToNote(_ text: String) {
        let existing = ((try? core.notesList()) ?? []).first { $0.title == Self.noteTitle }
        let body = existing.map { $0.body.isEmpty ? text : $0.body + "\n\n" + text } ?? text
        do {
            try core.notesSave(
                id: existing?.id ?? "", title: Self.noteTitle, body: body, pinned: existing?.isPinned ?? false)
            onStatus?("Saved to Flash Notes")
        } catch {
            onStatus?("The dictation could not be saved: \(error.message)")
        }
    }

    // MARK: Hold mode

    private func startHoldPoll() {
        guard let isTriggerHeld else { return }
        stopHoldPoll()
        holdPoll = timers.start(
            interval: DictationMetrics.holdPollInterval, tolerance: DictationMetrics.holdPollTolerance
        ) { [weak self] in
            guard let self, !isTriggerHeld() else { return }
            self.hotkeyReleased()
        }
    }

    private func stopHoldPoll() {
        holdPoll?.cancel()
        holdPoll = nil
    }

    public func shutdown() {
        if isActive {
            engine?.cancel()
            finishSession()
        }
        ducker.restore()
        onStatus = nil
        onActiveChange = nil
    }
}

/// Live `DictationInserting`: the target app comes back to the front if the launcher was over it,
/// then the paster puts the text in with the app's paste keys and restores the clipboard.
@MainActor
public final class PasteDictationInserter: DictationInserting {
    private let paster: Paster
    private let scheduler: Scheduler
    private let canPaste: @MainActor () -> Bool

    public init(paster: Paster, scheduler: Scheduler, canPaste: @escaping @MainActor () -> Bool) {
        self.paster = paster
        self.scheduler = scheduler
        self.canPaste = canPaste
    }

    public func insert(_ text: String, into bundleID: String?) -> Bool {
        guard canPaste() else { return false }
        let frontBundle = NSWorkspace.shared.frontmostApplication?.bundleIdentifier
        let flashIsFront = frontBundle == nil || frontBundle == Bundle.main.bundleIdentifier
        // Keep focus where the user is typing if they already switched into another app (e.g. an
        // editor or chat input) while speaking; only reactivate the pre-dictation app if Flash
        // itself is still frontmost.
        if flashIsFront, let bundleID, frontBundle != bundleID,
            let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).first
        {
            app.activate()
        }
        let delay = flashIsFront ? DictationMetrics.pasteDelay : DictationMetrics.inPlacePasteDelay
        scheduler.schedule(after: delay) { [paster] in
            paster.paste(text, restore: true)
        }
        return true
    }
}

/// Records inserts for tests and `--system-runner record` launches.
@MainActor
public final class RecordingDictationInserter: DictationInserting {
    public private(set) var inserted: [(text: String, bundleID: String?)] = []
    public var allowsPaste = true

    public init() {}

    public func insert(_ text: String, into bundleID: String?) -> Bool {
        guard allowsPaste else { return false }
        inserted.append((text, bundleID))
        return true
    }
}
