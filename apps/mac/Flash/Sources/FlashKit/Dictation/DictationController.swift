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

/// Offline dictation anywhere: hotkey rules, audio ducking, waveform pill, Tier 1 vocabulary/
/// phonetic/N-best canonicalization, optional Tier 2 AI cleanup, Tier 3 hybrid Whisper Base,
/// per-app styling, and finally paste (or Flash Note) + local history. Spoken text is never logged.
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
    private let cleanupService: DictationCleanupService?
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
    private var activeContextTerms: [String] = []
    private var deliverGeneration: UInt64 = 0
    private var cleanupTask: Task<Void, Never>?
    private var commandHotkeyKeyCode: UInt32?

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
    /// Optional override for harvesting RAM-only context terms (faked cleanly in unit tests).
    public var contextHarvester: (@MainActor (String?, Bool) -> [String]) = { bundleID, enabled in
        DictationContextHarvester.harvest(targetBundleID: bundleID, enabled: enabled)
    }

    public init(
        core: CoreClient, engineFor: @escaping @MainActor (DictationEngineKind) -> DictationEngine,
        ducker: DictationAudioDucker, pill: DictationPillHosting, inserter: DictationInserting,
        timers: RepeatingTimers, log: LogSink,
        liveStreamer: LiveDictationStreamer? = nil,
        cleanupService: DictationCleanupService? = nil,
        now: @escaping @MainActor () -> Int64 = { DictationMetrics.nowMs() }
    ) {
        self.core = core
        self.engineFor = engineFor
        self.ducker = ducker
        self.pill = pill
        self.inserter = inserter
        self.liveStreamer = liveStreamer
        self.cleanupService = cleanupService
        self.timers = timers
        self.log = log
        self.now = now
        self.trigger = DictationTrigger(mode: .toggle, doubleTapWindowMs: DictationMetrics.doubleTapWindowMs)
        pill.model.onStop = { [weak self] in self?.stop() }
        pill.model.onCancel = { [weak self] in self?.cancel() }
        liveStreamer?.onReturnReset = { [weak self] in
            self?.engine?.resetUtterance()
            self?.pill.model.state.partial = ""
        }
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
    public var autoContextEnabled: Bool {
        core.boolSetting("dictation_smart.auto_context") ?? true
    }
    public var aiCleanupMode: DictationAICleanupMode {
        DictationAICleanupMode(rawValue: core.stringSetting("dictation_smart.ai_cleanup") ?? "") ?? .auto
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

    private func resolveHints(for target: DictationTarget, language: String, contextTerms: [String])
        -> DictationResolvedHints?
    {
        let appID = Self.appID(of: target)
        guard
            let json = try? core.dictationCommandJSON(
                DictationJSON.resolveHints(appID: appID, language: language, contextTerms: contextTerms))
        else { return nil }
        return FocusJSON.decode(DictationResolvedHints.self, json)
    }

    // MARK: Triggers

    /// The Dictate command ran. A hotkey press follows the hotkey mode; the launcher and the menu
    /// start or stop at once, since they have no key to hold or tap twice. `hotkeyKeyCode` is the
    /// configured dictation hotkey's virtual key code so pressing it to stop never detaches live
    /// typing before delivery.
    public func commandInvoked(
        _ target: DictationTarget, fromHotkey: Bool, hotkeyKeyCode: UInt32? = nil
    ) {
        guard isEnabled else {
            onStatus?("Dictation is off: Settings > Dictation")
            return
        }
        if let hotkeyKeyCode {
            commandHotkeyKeyCode = hotkeyKeyCode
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
        deliverGeneration &+= 1
        let startGen = deliverGeneration
        startedAtMs = now()
        let activeEngineKind = engineKind
        let language = languageSetting
        let bundleID: String? = if case .cursor(let id) = target { id } else { nil }
        activeContextTerms = contextHarvester(bundleID, autoContextEnabled)
        let hints = resolveHints(for: target, language: language, contextTerms: activeContextTerms)
        let startVocab = hints?.contextualStrings ?? vocabulary()
        let whisperPrompt = hints?.whisperPrompt

        let appID = Self.appID(of: target)
        let engine = engineFor(activeEngineKind)
        self.engine = engine
        engine.onLevel = { [weak self] level in self?.pill.model.push(level: level) }
        engine.onPartial = { [weak self] text in
            guard let self else { return }
            self.pill.model.state.partial = text
            // Raw Apple Speech partials never type in Hybrid mode; they only animate the pill.
            guard activeEngineKind == .appleSpeech || activeEngineKind == .appleOnDevice,
                let streamer = self.liveStreamer
            else { return }
            let formatted = self.format(
                text, appID: appID, language: language, contextTerms: self.activeContextTerms,
                alternatives: engine.latestSegmentAlternatives)
            streamer.handlePartial(formatted.text)
        }
        engine.onRefinedPartial = { [weak self] text in
            guard let self else { return }
            let formatted = self.format(
                text, appID: appID, language: language, contextTerms: self.activeContextTerms)
            self.pill.model.state.partial = formatted.text
            self.liveStreamer?.handlePartial(formatted.text)
        }
        engine.onFailure = { [weak self] error in self?.fail(error) }
        pill.model.resetLevels()
        pill.model.state = DictationPillState(
            phase: .listening,
            style: previewStyle(for: target),
            languageBadge: DictationLocaleCapabilities.shortLanguageBadge(for: language),
            target: target)
        pill.present()
        onActiveChange?(true)
        engine.start(vocabulary: startVocab, whisperPrompt: whisperPrompt) { [weak self] error in
            guard let self, self.phase == .starting, self.engine === engine, self.deliverGeneration == startGen else {
                if error == nil { engine.cancel() }
                return
            }
            if let error {
                self.fail(error)
                return
            }
            self.phase = .listening
            self.liveStreamer?.begin(
                target: target, engineKind: activeEngineKind, liveTypingEnabled: self.liveTyping,
                triggerKeyCode: self.commandHotkeyKeyCode)
            self.ducker.begin(self.duckMode)
            if holdsKey { self.startHoldPoll() }
        }
    }

    /// Stop: transcribe what was heard and deliver it.
    public func stop() {
        guard phase == .listening || phase == .starting, let engine else { return }
        if phase == .starting {
            engine.cancel()
            finishSession()
            return
        }
        stopHoldPoll()
        liveStreamer?.stopStreamingPending()
        trigger.reset()
        phase = .transcribing
        let currentGen = deliverGeneration
        ducker.restore()
        pill.model.state.phase = .transcribing
        engine.finish { [weak self] result in
            guard let self, self.engine === engine, self.deliverGeneration == currentGen else { return }
            switch result {
            case .success(let text):
                self.beginDeliver(
                    text,
                    alternatives: engine.latestSegmentAlternatives,
                    generation: currentGen)
            case .failure(let error):
                self.fail(error)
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
        deliverGeneration &+= 1
        cleanupTask?.cancel()
        cleanupTask = nil
        stopHoldPoll()
        liveStreamer?.cancel()
        ducker.restore()
        trigger.reset()
        engine = nil
        activeContextTerms = []
        commandHotkeyKeyCode = nil
        phase = .idle
        pill.dismiss()
        pill.model.state.partial = ""
        onActiveChange?(false)
    }

    private func beginDeliver(_ raw: String, alternatives: [[String]], generation: UInt64) {
        let target = self.target
        let duration = max(0, now() - startedAtMs)
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            finishSession()
            onStatus?("Nothing was heard")
            return
        }
        let appID = Self.appID(of: target)
        let language = languageSetting
        let contextTerms = activeContextTerms
        let tier1 = format(
            trimmed, appID: appID, language: language,
            contextTerms: contextTerms, alternatives: alternatives)
        let cleanupMode = aiCleanupMode
        guard let cleanupService, cleanupMode != .off else {
            finalizeDeliver(tier1, target: target, appID: appID, duration: duration)
            return
        }
        cleanupTask = Task { @MainActor [weak self] in
            let cleaned = await cleanupService.cleanup(
                tier1: tier1, rawText: trimmed, appID: appID,
                language: language, contextTerms: contextTerms, mode: cleanupMode)
            guard let self, self.deliverGeneration == generation, !Task.isCancelled else { return }
            self.cleanupTask = nil
            self.finalizeDeliver(cleaned, target: target, appID: appID, duration: duration)
        }
    }

    private func finalizeDeliver(
        _ formatted: DictationFormatted, target: DictationTarget, appID: String, duration: Int64
    ) {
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

    /// Tier 1 vocabulary, phonetic/N-best recovery and per-app style from the core.
    public func format(
        _ text: String, appID: String,
        language: String? = nil, contextTerms: [String] = [], alternatives: [[String]] = []
    ) -> DictationFormatted {
        guard
            let json = try? core.dictationCommandJSON(
                DictationJSON.formatText(
                    text, appID: appID, language: language,
                    contextTerms: contextTerms, alternatives: alternatives)),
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
