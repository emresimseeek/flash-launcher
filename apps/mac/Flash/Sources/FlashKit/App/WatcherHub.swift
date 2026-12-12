import AppKit
import Carbon.HIToolbox
import FlashCore
import Synchronization

/// The core as background work holds it: cleared at quit, so a task still waiting to run never
/// keeps the core alive past the app delegate's shutdown order.
final class CoreBox: Sendable {
    private let stored: Mutex<CoreClient?>

    init(_ core: CoreClient) {
        stored = Mutex(core)
    }

    var core: CoreClient? { stored.withLock { $0 } }

    func clear() { stored.withLock { $0 = nil } }
}

/// The OS seams the two watchers use; the logic tests replace them.
@MainActor
public struct WatcherServices {
    public var clipboard: ClipboardSource
    public var timers: RepeatingTimers
    public var makeObserver: @MainActor (LogSink) -> KeyObserver
    public var injectorPoster: InjectorPoster
    public var secureInput: @MainActor () -> Bool
    public var inputIsLayout: @MainActor () -> Bool
    /// The current layout's data, for keys that reach the tap without a string.
    public var layout: @MainActor () -> KeyboardLayoutBytes? = { nil }
    public var distributedCenter: DistributedNotificationCenter?
    public var frontmost: @MainActor () -> String?
    public var lowPower: @Sendable () -> Bool
    /// Runs a clipboard capture's core call; a real queue in the app, inline in the tests.
    public var captureQueue: DispatchQueue
    /// Where an expansion job runs.
    public var injectEnqueue: @Sendable (@escaping @Sendable () -> Void) -> Void
    /// The welcome window's one clipboard read.
    public var welcome: WelcomeClipboard

    public static func live(pasteboard: SystemPasteboard) -> WatcherServices {
        WatcherServices(
            clipboard: pasteboard, timers: MainRunLoopTimers(),
            makeObserver: { log in
                shippedKeyObserver == .tap ? EventTapObserver(log: log) as KeyObserver : GlobalMonitorObserver()
            },
            injectorPoster: TaggedEventSource(), secureInput: { IsSecureEventInputEnabled() },
            inputIsLayout: currentInputIsKeyboardLayout, layout: KeyboardLayoutBytes.current,
            distributedCenter: .default(),
            frontmost: { NSWorkspace.shared.frontmostApplication?.bundleIdentifier },
            lowPower: { ProcessInfo.processInfo.isLowPowerModeEnabled },
            captureQueue: DispatchQueue(label: "flash.clip", qos: .utility),
            injectEnqueue: ExpansionPerformer.injectQueue, welcome: pasteboard)
    }

    /// Seams that reach no part of the OS: a services table built without watcher seams (as the
    /// logic tests' delegate is) gets these, so no test ever reads the real clipboard or installs a
    /// tap.
    public static func inert() -> WatcherServices {
        let clipboard = InertClipboard()
        return WatcherServices(
            clipboard: clipboard, timers: InertTimers(),
            makeObserver: { _ in GlobalMonitorObserver(install: { _ in nil }, remove: { _ in }) },
            injectorPoster: InertPoster(), secureInput: { false }, inputIsLayout: { true }, distributedCenter: nil,
            frontmost: { nil }, lowPower: { false }, captureQueue: DispatchQueue(label: "flash.clip.inert"),
            injectEnqueue: { _ in }, welcome: clipboard)
    }
}

/// Shared runtime dependencies injected into `WatcherHub`.
@MainActor
public struct WatcherHubDependencies {
    public var probe: TimingProbe
    public var log: LogSink
    public var scheduler: Scheduler
    public var workspaceCenter: NotificationCenter
    public var areWatchersOn: Bool

    public init(
        probe: TimingProbe, log: LogSink, scheduler: Scheduler, workspaceCenter: NotificationCenter,
        areWatchersOn: Bool
    ) {
        self.probe = probe
        self.log = log
        self.scheduler = scheduler
        self.workspaceCenter = workspaceCenter
        self.areWatchersOn = areWatchersOn
    }
}

/// The clipboard watcher and the snippet key watcher, with everything they share: the key lane,
/// the pasteboard privacy state, the power and session state and the app activations. The app
/// delegate owns one, starts it after the core, and stops it before the core goes.
@MainActor
public final class WatcherHub {
    /// Maximum wait for the expansion and clip-capture queues to finish at quit.
    private static let quitDrainTimeout: DispatchTimeInterval = .seconds(1)
    /// Timing-mode cadence for logging key-thread counters.
    private static let keyCountInterval: Duration = .seconds(1)
    private static let keyCountTolerance: Duration = .milliseconds(200)
    /// Delay after an expansion finishes so the tap sees the posted events before counts are logged.
    private static let expandCountSettle: Duration = .milliseconds(150)

    public let lane = KeyLane()
    public let privacy = PasteboardPrivacy()
    public let history = ActivationHistory()
    public private(set) var power: PowerState?
    public private(set) var inputSource: InputSourceState?
    public private(set) var secure: SecureInputMonitor?
    public private(set) var snippets: SnippetWatcher?
    public private(set) var pasteboard: PasteboardWatcher?
    public private(set) var capture: ClipCapture?
    public private(set) var performer: ExpansionPerformer?
    /// The snippets as last read, for the editor and the "can any snippet expand" question.
    public private(set) var snippetList: [Snippet] = []

    private var core: CoreClient
    private let box: CoreBox
    private let services: WatcherServices
    private let access: PostEventAccess
    private let paster: EventPaster?
    private let probe: TimingProbe
    private let log: LogSink
    private let scheduler: Scheduler
    private let workspaceCenter: NotificationCenter
    private let areWatchersOn: Bool
    private var observers: [(NotificationCenter, NSObjectProtocol)] = []
    private var isMouseCheckPending = false
    private var injector: KeyInjector?
    public let dateWords = DateWordsProvider()

    /// Status changes for the menu, the pages and the timing log.
    public var onSnippetStatus: (@MainActor (SnippetStatus) -> Void)?
    public var onPasteboardState: (@MainActor (PasteboardAccessState) -> Void)?
    public var onPasteRefused: (@MainActor () -> Void)?
    public var onSnippetsLoaded: (@MainActor ([Snippet]) -> Void)?
    /// Most recent recorded text clip for the menu bar preview (never logged).
    public var onLatestTextClip: (@MainActor (String) -> Void)?
    /// Called only on the edge when power/display/session transitions from active to paused
    /// (sleep, display sleep, user switch); never on Low Power Mode or thermal changes.
    public var onPowerPaused: (@MainActor () -> Void)?
    /// Other features that follow the front app (Hyper key pause, Auto-Quit clocks).
    public var activationObservers: [@MainActor (String?) -> Void] = []
    /// Other features that follow the Accessibility grant (the Hyper key tap).
    public var accessObservers: [@MainActor () -> Void] = []
    private var lastPowerPaused = false

    /// Prompt handler for keyword-triggered `{argument}` snippets.
    public var onPromptArguments:
        (
            @MainActor @Sendable (
                _ request: ExpansionRequest,
                _ done: @escaping @MainActor @Sendable (RenderedSnippet?) -> Void
            ) -> Void
        )?

    public init(
        core: CoreClient, services: WatcherServices, access: PostEventAccess, paster: EventPaster?,
        dependencies: WatcherHubDependencies
    ) {
        self.core = core
        box = CoreBox(core)
        self.services = services
        self.access = access
        self.paster = paster
        self.probe = dependencies.probe
        self.log = dependencies.log
        self.scheduler = dependencies.scheduler
        self.workspaceCenter = dependencies.workspaceCenter
        self.areWatchersOn = dependencies.areWatchersOn
    }

    // MARK: start and stop

    public func start() {
        let power = PowerState(workspaceCenter: workspaceCenter, readLowPower: services.lowPower)
        self.power = power
        let inputSource = InputSourceState(
            lane: lane, read: services.inputIsLayout, readLayout: services.layout, center: services.distributedCenter)
        inputSource.onChange = { [probe] method in probe.write("keys input_method=\(method ? 1 : 0)") }
        // Numbers only: the real-app layout step waits for this before it types.
        var layoutChanges = 0
        inputSource.onSourceChanged = { [probe] in
            layoutChanges += 1
            probe.write("keys layout_changes=\(layoutChanges)")
        }
        self.inputSource = inputSource
        let secure = SecureInputMonitor(lane: lane, read: services.secureInput)
        secure.onChange = { [weak self] on in
            guard let self else { return }
            self.probe.write("secure \(on ? "on" : "off")")
            self.log.write(.info, "keys: secure input \(on ? "on" : "off")")
            self.snippets?.refreshStatus()
        }
        self.secure = secure
        observeWorkspace()
        observeFlashWindows()
        paster?.privacy = privacy
        privacy.onChange = { [weak self] state in
            guard let self else { return }
            if let code = state.statusCode { self.probe.write("status \(code)") }
            self.log.write(.info, "clipboard: access state \(state)")
            self.onPasteboardState?(state)
        }
        privacy.onBehavior = { [weak self] behavior in
            self?.log.write(.info, "clipboard: access behaviour \(behavior)")
        }
        if areWatchersOn {
            startClipboard(power: power)
        } else {
            privacy.markWatchersOff()
        }
        startKeys(power: power)
        startKeyCounts()
        lastPowerPaused = power.isPaused
        // A resume runs one check at once inside setPaused.
        power.onChange = { [weak self] _ in
            guard let self else { return }
            let paused = power.isPaused
            let enteredPause = !self.lastPowerPaused && paused
            self.lastPowerPaused = paused
            self.pasteboard?.setPaused(paused)
            self.pasteboard?.setLowPower(power.isLowPower)
            self.snippets?.isSessionActive = power.isSessionActive
            self.snippets?.evaluate()
            if enteredPause {
                self.onPowerPaused?()
            }
        }
    }

    private func startClipboard(power: PowerState) {
        let probe = self.probe
        let log = self.log
        let capture = ClipCapture(core: box, queue: services.captureQueue) { [weak self] done in
            // Counts, sizes and clocks only.
            let skipped = done.skipped?.rawValue ?? (done.errorKind == nil ? "-" : "error")
            let line =
                "clip t_seen=\(done.candidate.seenAt) t_read=\(done.candidate.readAt) t_done=\(done.doneAt) kind=\(done.candidate.kindName) bytes=\(done.candidate.bytes) skipped=\(skipped)"
            let error = done.errorKind
            let latestText: String? =
                if done.skipped == nil && error == nil,
                    case .text(let raw, _, _) = done.candidate.body
                {
                    raw.trimmingCharacters(in: .whitespacesAndNewlines)
                } else {
                    nil
                }
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    probe.write(line)
                    self?.pasteboard?.noteCaptureDone(done)
                    if let latestText, !latestText.isEmpty {
                        self?.onLatestTextClip?(latestText)
                    }
                }
            }
            if let error {
                log.write(.info, "clipboard: the core refused a copy (\(error))")
            }
        }
        self.capture = capture
        let watcher = PasteboardWatcher(
            inputs: PasteboardWatcherInputs(
                source: services.clipboard, privacy: privacy, history: history, frontmost: services.frontmost),
            runtime: PasteboardWatcherRuntime(
                timers: services.timers, probe: probe.isEnabled ? probe : nil, log: log),
            capture: { capture.submit($0) })
        watcher.own = paster
        reloadIgnored(into: watcher)
        watcher.start(lowPower: power.isLowPower)
        pasteboard = watcher
        paster?.beforeSave = { [weak watcher] in watcher?.checkNow() }
    }

    private func startKeys(power: PowerState) {
        let lane = self.lane
        let probe = self.probe
        let injector = KeyInjector(poster: services.injectorPoster, lane: lane)
        self.injector = injector
        let box = self.box
        let performer = ExpansionPerformer(
            lane: lane, injector: injector,
            dispatch: ExpansionDispatch(
                enqueue: services.injectEnqueue,
                pasting: { [weak paster] in paster },
                prepareTemplateFacts: { [weak self] done in
                    guard let self else {
                        done(SnippetRenderRequest(clipboardUnrecorded: true))
                        return
                    }
                    self.prepareTemplateFacts(done)
                },
                renderTemplate: { template, request in
                    guard let core = box.core else {
                        return .failure(FlashError(kind: .cancelled, message: "core shutting down"))
                    }
                    do throws(FlashError) {
                        return .success(try core.renderSnippet(template, request: request))
                    } catch {
                        return .failure(error)
                    }
                },
                promptArguments: { [weak self] request, done in
                    guard let self, let handler = self.onPromptArguments else {
                        done(nil)
                        return
                    }
                    handler(request, done)
                },
                report: { [weak self] report in
                    DispatchQueue.main.async {
                        MainActor.assumeIsolated { self?.expansionFinished(report) }
                    }
                }))
        self.performer = performer
        let filter = OwnEventFilter(ownPID: Int64(getpid()))
        let watcher = SnippetWatcher(
            lane: lane, access: access, makeObserver: { [services, log] in services.makeObserver(log) },
            makePipeline: { [weak self] in
                KeyPipeline(
                    lane: lane, sink: CoreKeySink(box: box), filter: filter, clock: { uptimeNanoseconds() },
                    outputs: KeyPipelineOutputs(
                        onExpand: { performer.submit($0) },
                        onNotice: { [weak self] notice in self?.noticeOnMain(notice) }))
            }, log: log)
        watcher.areWatchersOn = areWatchersOn
        watcher.isSessionActive = power.isSessionActive
        // No activation notice comes for the app already in front: a relaunch from the pane's own
        // "Quit & Reopen" starts with System Settings there, where a revoke can hang a live tap.
        watcher.isSystemSettingsFrontmost = services.frontmost() == SnippetWatcher.systemSettingsID
        watcher.onStatus = { [weak self] status in
            guard let self else { return }
            self.probe.write("status \(status.code)")
            self.log.write(.info, "keys: status \(status.code)")
            self.onSnippetStatus?(status)
        }
        watcher.onStarted = { observer in
            guard probe.isEnabled else { return }
            let entry = ownEventTaps().first
            let mask = observer.grantedMask ?? entry?.eventsOfInterest ?? 0
            probe.write("tap mask=0x\(String(mask, radix: 16)) enabled=\(entry?.enabled == true ? 1 : 0)")
        }
        snippets = watcher
        readExpandSetting()
        secure?.check()
        reloadSnippets()
    }

    /// Gathers OS date words, UTC offset, and clipboard recorded state (after `checkNow()` and
    /// any capture callback wait) on main before a template render.
    public func prepareTemplateFacts(
        _ done: @escaping @MainActor @Sendable (SnippetRenderRequest) -> Void
    ) {
        let words = dateWords.currentWords()
        let offset = dateWords.utcOffsetSeconds()
        guard let pasteboard else {
            done(SnippetRenderRequest(utcOffsetSeconds: offset, clipboardUnrecorded: true, dateWords: words))
            return
        }
        pasteboard.prepareForTemplateRender(scheduler: scheduler) { unrecorded in
            done(
                SnippetRenderRequest(
                    utcOffsetSeconds: offset, clipboardUnrecorded: unrecorded, dateWords: words))
        }
    }

    /// Renders a snippet template for a panel or hotkey pick on `flash.render`, delivering the
    /// result back on main.
    public func renderTemplateAsync(
        _ template: String,
        done: @escaping @MainActor @Sendable (Result<RenderedSnippet, FlashError>) -> Void
    ) {
        let box = self.box
        prepareTemplateFacts { request in
            ExpansionPerformer.renderQueueEnqueue {
                let result: Result<RenderedSnippet, FlashError>
                if let core = box.core {
                    do throws(FlashError) {
                        result = .success(try core.renderSnippet(template, request: request))
                    } catch {
                        result = .failure(error)
                    }
                } else {
                    result = .failure(FlashError(kind: .cancelled, message: "core shutting down"))
                }
                DispatchQueue.main.async {
                    MainActor.assumeIsolated { done(result) }
                }
            }
        }
    }

    /// Posts `count` Left Arrow key pairs to place the caret after a pasted template snippet.
    public func stepCaretLeft(_ count: Int) {
        injector?.stepCaretLeft(count)
    }

    /// Quit: unstarted expansions drop themselves, the key thread sends its last OTHER and ends, the
    /// render and injector queues drain, and a restore still waiting runs now so the user's
    /// clipboard is never left with Flash's temporary text. Then the clipboard timer stops and its
    /// queue drains.
    public func stop() {
        lane.isQuitting.store(true, ordering: .relaxed)
        keyCountTimer?.cancel()
        keyCountTimer = nil
        snippets?.stop()
        pasteboard?.stop()
        ExpansionPerformer.drainRender(timeout: .now() + Self.quitDrainTimeout)
        ExpansionPerformer.drain(timeout: .now() + Self.quitDrainTimeout)
        paster?.finishPendingRestore()
        capture?.drain(timeout: .now() + Self.quitDrainTimeout)
        power?.stop()
        inputSource?.stop()
        box.clear()
        core = UnavailableCore()
        snippets = nil
        pasteboard = nil
        capture = nil
        performer = nil
        for (center, token) in observers {
            center.removeObserver(token)
        }
        observers.removeAll()
    }

    private var keyCountTimer: (any ScheduledWork)?
    private var lastKeyCounts = (0, 0)

    /// Timing mode only: the key thread's event and character counts once a second when they moved,
    /// so a real-app step can tell "no key arrived" from "no keyword matched". Counts only.
    private func startKeyCounts() {
        guard probe.isEnabled else { return }
        keyCountTimer = services.timers.start(interval: Self.keyCountInterval, tolerance: Self.keyCountTolerance) {
            [weak self] in
            guard let self else { return }
            let counts = (
                self.lane.eventsSeen.load(ordering: .relaxed), self.lane.charactersSent.load(ordering: .relaxed)
            )
            guard counts != self.lastKeyCounts else { return }
            self.lastKeyCounts = counts
            self.probe.write(
                "keys seen=\(counts.0) characters=\(counts.1) own=\(self.lane.ownDropped.load(ordering: .relaxed)) translated=\(self.lane.emptyKeys.load(ordering: .relaxed))"
            )
        }
    }

    // MARK: settings and snippets

    /// `[snippets] expand`, read before the watcher is evaluated.
    public func readExpandSetting() {
        snippets?.isExpandOn = core.expandSetting()
    }

    public var isExpandOn: Bool { snippets?.isExpandOn ?? true }

    public var welcomeClipboard: WelcomeClipboard { services.welcome }

    public func setExpand(_ on: Bool) {
        do {
            try core.setSetting("snippets.expand", TomlList.encodeBool(on))
        } catch {
            log.write(.error, "keys: the expand switch could not be written: \(error.kind)")
        }
        // The settings-changed event follows; applying now keeps the menu and the tap in step.
        snippets?.isExpandOn = on
        snippets?.evaluate()
    }

    public func settingsChanged(_ section: String) {
        switch section {
        case "snippets":
            readExpandSetting()
            snippets?.evaluate()
        case "clipboard":
            if let pasteboard { reloadIgnored(into: pasteboard) }
        default:
            break
        }
    }

    private func reloadIgnored(into watcher: PasteboardWatcher) {
        let fragment = (try? core.setting("clipboard.ignored_apps")) ?? "[]"
        watcher.ignored = Set((TomlList.decode(fragment) ?? []).map { $0.lowercased() })
    }

    /// Reads the snippets on a utility task (the call is lock-free but may be large), then
    /// re-evaluates the watcher on main.
    public func reloadSnippets() {
        let box = self.box
        Task(priority: .utility) { @MainActor [weak self] in
            let list = await Task.detached(priority: .utility) { (try? box.core?.snippetList()) ?? [] }.value
            guard let self else { return }
            self.applySnippets(list)
        }
    }

    public func applySnippets(_ list: [Snippet]) {
        snippetList = list
        snippets?.hasExpandable = list.contains { !$0.isDisabled }
        snippets?.retry()
        onSnippetsLoaded?(list)
    }

    // MARK: events

    /// A grant may have changed: the snippet watcher reads both checks again.
    public func accessMayHaveChanged() {
        snippets?.retry()
        for observer in accessObservers { observer() }
    }

    public func clipboardScopeOpened() {
        pasteboard?.checkNow()
    }

    private func observeWorkspace() {
        let token = workspaceCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main
        ) { [weak self] note in
            let id = (note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication)?.bundleIdentifier
            MainActor.assumeIsolated { self?.activated(id) }
        }
        observers.append((workspaceCenter, token))
    }

    /// An app came to the front: the word ends, a typing run stops, and the facts the key thread
    /// reads are checked again.
    public func activated(_ bundleID: String?) {
        lane.bumpOther(abort: true)
        for observer in activationObservers { observer(bundleID) }
        history.activated(bundleID)
        snippets?.isSystemSettingsFrontmost = bundleID == SnippetWatcher.systemSettingsID
        secure?.check()
        inputSource?.reread()
        snippets?.evaluate()
    }

    private func observeFlashWindows() {
        let center = NotificationCenter.default
        let become = center.addObserver(forName: NSWindow.didBecomeKeyNotification, object: nil, queue: .main) {
            [weak self] _ in
            MainActor.assumeIsolated { self?.setFlashWindowKey(true) }
        }
        observers.append((center, become))
        // While a window resigns or closes it may still be the key window, so the check waits for
        // the next turn of the main run loop, when AppKit has moved the key status on.
        for name in [NSWindow.didResignKeyNotification, NSWindow.willCloseNotification] {
            let token = center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                self?.flashWindowsChangedNextTurn()
            }
            observers.append((center, token))
        }
    }

    private nonisolated func flashWindowsChangedNextTurn() {
        DispatchQueue.main.async {
            MainActor.assumeIsolated { self.flashWindowsChanged() }
        }
    }

    private nonisolated func noticeOnMain(_ notice: KeyThreadNotice) {
        DispatchQueue.main.async {
            MainActor.assumeIsolated { self.keyThreadNotice(notice) }
        }
    }

    /// Any Flash window being key turns every key into OTHER: nothing expands inside Flash, the
    /// snippet editor's keyword field included.
    public func flashWindowsChanged() {
        setFlashWindowKey(NSApp?.keyWindow?.isVisible == true)
    }

    private func setFlashWindowKey(_ isKey: Bool) {
        let was = lane.isFlashWindowKey.exchange(isKey, ordering: .relaxed)
        guard was != isKey else { return }
        lane.bumpOther()
        probe.write("keys flash_window=\(isKey ? 1 : 0)")
    }

    private func keyThreadNotice(_ notice: KeyThreadNotice) {
        switch notice {
        case .mouseDown:
            // At most one check waits: a burst of clicks costs one.
            guard !isMouseCheckPending else { return }
            isMouseCheckPending = true
            DispatchQueue.main.async { [weak self] in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    self.isMouseCheckPending = false
                    self.secure?.check()
                    self.snippets?.evaluate()
                }
            }
        case .tapDisabledByTimeout:
            snippets?.tapDisabled(byTimeout: true)
        case .tapDisabledByUserInput:
            snippets?.tapDisabled(byTimeout: false)
        }
    }

    /// Counts and clocks only: never the keyword, the text or a key.
    static func expandLine(_ report: ExpansionReport, lane: KeyLane) -> String {
        let mode = report.mode == .paste ? "paste" : "type"
        let own = lane.ownDropped.load(ordering: .relaxed)
        let byTag = lane.ownByTag.load(ordering: .relaxed)
        let byPID = lane.ownByPID.load(ordering: .relaxed)
        let cancelled = lane.expandCancelled.load(ordering: .relaxed)
        return
            "expand mode=\(mode) erase=\(report.erase) scalars=\(report.scalars) t_key=\(report.seenAt) t_first=\(report.firstAt) t_last=\(report.lastAt) own_dropped=\(own) by_tag=\(byTag) by_pid=\(byPID) vkey=\(report.pasteKey) aborted=\(report.wasAborted ? 1 : 0) refused=\(report.refused?.rawValue ?? "-") expand_cancelled=\(cancelled) template=\(report.isTemplate ? 1 : 0) render_us=\(report.renderUs) caret_steps=\(report.caretSteps)"
    }

    private func expansionFinished(_ report: ExpansionReport) {
        if let refused = report.refused {
            switch refused {
            case .clipboard:
                log.write(.info, "keys: a paste expansion kept its keyword: the clipboard could not be restored")
                onPasteRefused?()
                probe.write("status paste_refused")
            case .secureInput:
                log.write(.info, "keys: an expansion was dropped: secure input is on")
            case .permission:
                log.write(.info, "keys: an expansion was dropped: a permission is missing")
                snippets?.evaluate()
            case .render:
                log.write(.info, "keys: a template expansion kept its keyword: render failed")
            case .quitting, .cancelled:
                break
            }
        }
        guard probe.isEnabled else { return }
        let lane = self.lane
        // The tap sees the posted events after they go out: the counts are read a moment later.
        scheduler.schedule(after: Self.expandCountSettle) { [probe] in
            probe.write(Self.expandLine(report, lane: lane))
        }
    }
}

/// A clipboard that never changes and has nothing to read.
@MainActor
final class InertClipboard: ClipboardSource, WelcomeClipboard {
    var changeCount: Int { 0 }
    var accessBehavior: Int { PasteboardBehavior.alwaysAllow }
    var hasItems: Bool { false }
    func itemTypes() -> [[String]] { [] }
    func string(forType type: String) -> String? { nil }
    func data(forType type: String) -> Data? { nil }
    func filePaths() -> [String]? { nil }
    func readOnce() -> Bool { false }
}

/// Timers that never fire.
@MainActor
final class InertTimers: RepeatingTimers {
    final class NeverFiringWork: ScheduledWork {
        func cancel() {}
    }

    func start(interval: Duration, tolerance: Duration, _ tick: @escaping @MainActor () -> Void) -> any ScheduledWork {
        NeverFiringWork()
    }
}

/// Posts nothing.
final class InertPoster: InjectorPoster {
    func post(virtualKey: UInt16, keyDown: Bool, unicode: [UInt16]?, flags: CGEventFlags) {}
    func heldModifiers() -> CGEventFlags { [] }
    func setSuppressionInterval(_ seconds: TimeInterval) {}
}
