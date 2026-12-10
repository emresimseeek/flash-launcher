import AppKit
import FlashCore
import Foundation
import IOKit
import Testing

@testable import FlashKit

@MainActor
private final class FakeNotificationCenter: NotificationCenterClient {
    var status: NotificationAuthStatus = .notDetermined
    var grantOnRequest = true
    var requestCount = 0
    var statusChecks = 0
    var pending: [String: ScheduledNotification] = [:]
    var playedSounds: [String] = []
    var holdFirstStatusCheck = false
    private var statusContinuation: CheckedContinuation<Void, Never>?

    func releaseHeldStatusCheck() {
        statusContinuation?.resume()
        statusContinuation = nil
    }

    func authorizationStatus() async -> NotificationAuthStatus {
        statusChecks += 1
        if holdFirstStatusCheck && statusChecks == 1 {
            await withCheckedContinuation { cont in
                statusContinuation = cont
            }
        }
        return status
    }

    func requestAuthorization() async -> Bool {
        requestCount += 1
        status = grantOnRequest ? .authorized : .denied
        return grantOnRequest
    }

    func pendingIdentifiers() async -> [String] { Array(pending.keys) }
    func add(_ notification: ScheduledNotification) async { pending[notification.identifier] = notification }
    func addImmediate(identifier: String, title: String, body: String) async {
        pending[identifier] = ScheduledNotification(
            identifier: identifier, timerID: 0, title: title, body: body, fireInSeconds: 0)
    }
    func removePending(identifiers: [String]) {
        for id in identifiers { pending.removeValue(forKey: id) }
    }
    func playSound(named: String) { playedSounds.append(named) }
}

private final class FakePowerAssertions: PowerAssertions, @unchecked Sendable {
    var nextID: UInt32 = 1
    var created: [(type: String, name: String, timeout: Int?)] = []
    var released: [UInt32] = []

    func create(type: String, name: String, timeoutSeconds: Int?) -> (IOReturn, UInt32) {
        created.append((type, name, timeoutSeconds))
        let id = nextID
        nextID += 1
        return (kIOReturnSuccess, id)
    }

    func release(_ id: UInt32) -> IOReturn {
        released.append(id)
        return kIOReturnSuccess
    }
}

@MainActor
private final class FakeStatusItem: StatusItemHandle {
    var title: String = ""
    var image: NSImage?
    var menu: NSMenu?
}

@MainActor
private final class FakeStatusBar: StatusBarAccess {
    var items: [FakeStatusItem] = []

    func makeItem() -> any StatusItemHandle {
        let item = FakeStatusItem()
        items.append(item)
        return item
    }

    func removeItem(_ item: any StatusItemHandle) {
        items.removeAll { $0 === (item as AnyObject) }
    }
}

@MainActor
private final class FakeTimerScheduler: Scheduler {
    var scheduled: [(delay: Duration, tolerance: Duration?, work: @MainActor () -> Void)] = []

    final class Handle: ScheduledWork {
        var cancelled = false
        func cancel() { cancelled = true }
    }

    @discardableResult
    func schedule(after delay: Duration, _ work: @escaping @MainActor () -> Void) -> any ScheduledWork {
        schedule(after: delay, tolerance: nil, work)
    }

    @discardableResult
    func schedule(
        after delay: Duration, tolerance: Duration?, _ work: @escaping @MainActor () -> Void
    ) -> any ScheduledWork {
        scheduled.append((delay, tolerance, work))
        return Handle()
    }
}

private final class FakeTimerCore: CoreClient, @unchecked Sendable {
    var items: [TimerRecord] = []
    var edits: [(UInt64, TimerEdit)] = []

    func setting(_ key: String) throws(FlashError) -> String { "" }
    func setSetting(_ key: String, _ value: String) throws(FlashError) {}
    func settingDescriptors() throws(FlashError) -> [SettingDescriptor] { [] }
    func appsSync(_ apps: [AppRecord]) throws(FlashError) {}
    func appsChanged(added: [AppRecord], removed: [String]) throws(FlashError) {}
    func rootSearch(_ text: String) throws(FlashError) -> UInt64 { 0 }
    func search(_ text: String, scope: SearchScope) throws(FlashError) -> UInt64 { 0 }
    func search(_ text: String, scope: SearchScope, clipKinds: ClipKinds) throws(FlashError) -> UInt64 { 0 }
    func activate(queryNo: UInt64, blockNo: UInt64, row: UInt32, pick: Pick) throws(FlashError) -> FlashAction { .none }
    func homeBlock(_ request: HomeRequest) throws(FlashError) -> (any RowBlock, HomeSections) {
        throw FlashError(kind: .notFound, message: "")
    }
    func blockSections(queryNo: UInt64, blockNo: UInt64) throws(FlashError) -> BlockSections {
        BlockSections(results: 0, files: 0, fallbacks: 0)
    }
    func fallbackList() throws(FlashError) -> [FallbackEntry] { [] }
    func editFallback(_ itemKey: String, _ edit: FallbackEdit) throws(FlashError) {}
    func rowItemKey(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> String { "" }
    func hotkeyFired(_ combo: String) throws(FlashError) -> FlashAction { .none }
    func hotkeys() throws(FlashError) -> [(combo: String, itemKey: String)] { [] }
    func setHotkey(_ combo: String, for itemKey: String) throws(FlashError) {}
    func removeHotkey(for itemKey: String) throws(FlashError) {}
    func aliases() throws(FlashError) -> [(alias: String, itemKey: String)] { [] }
    func addAlias(_ alias: String, for itemKey: String) throws(FlashError) {}
    func removeAlias(_ alias: String) throws(FlashError) {}
    func quicklinks() throws(FlashError) -> [Quicklink] { [] }
    func addQuicklink(name: String, urlTemplate: String) throws(FlashError) -> Int64 { 0 }
    func updateQuicklink(id: Int64, name: String, urlTemplate: String) throws(FlashError) {}
    func removeQuicklink(id: Int64) throws(FlashError) {}
    func danglingShortcuts() throws(FlashError) -> DanglingShortcuts { DanglingShortcuts(aliases: 0, hotkeys: 0) }
    func clearLearnedHistory() throws(FlashError) {}
    func setPin(_ itemKey: String, at position: UInt32) throws(FlashError) {}
    func removePin(_ itemKey: String) throws(FlashError) {}
    func pins() throws(FlashError) -> [String] { [] }
    func hideSuggestion(_ itemKey: String) throws(FlashError) {}
    func unhideAllSuggestions() throws(FlashError) {}
    func keyTyped(_ key: KeyEvent) throws(FlashError) -> KeyDecision { .none }
    func clipboardChanged(_ content: ClipContent, sourceApp: String?) throws(FlashError) {}
    func clipPayload(id: String) throws(FlashError) -> ClipPayload { ClipPayload(kind: .text) }
    func deleteClip(id: String) throws(FlashError) {}
    func setClipPinned(id: String, pinned: Bool) throws(FlashError) {}
    func clearClips(_ mode: ClipClear) throws(FlashError) -> UInt64 { 0 }
    func snippetList() throws(FlashError) -> [Snippet] { [] }
    func addSnippet(name: String, keyword: String, text: String) throws(FlashError) -> Int64 { 0 }
    func updateSnippet(id: Int64, name: String, keyword: String, text: String) throws(FlashError) {}
    func removeSnippet(id: Int64) throws(FlashError) {}
    func commandList() throws(FlashError) -> [CommandEntry] { [] }
    func rowActionShortcuts() throws(FlashError) -> [RowShortcut] { [] }
    func rowActions(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> [RowAction] { [] }
    func scanFiles() throws(FlashError) {}
    func filesChanged(_ changes: [FileChange], cursor: UInt64) throws(FlashError) -> Int { 0 }
    func indexStatus() throws(FlashError) -> IndexStatus { throw FlashError(kind: .notFound, message: "") }
    func indexRoots() throws(FlashError) -> [IndexRoot] { [] }
    func setBlockedPaths(_ paths: [String]) throws(FlashError) {}
    func setIndexPriority(_ priority: IndexPriority) throws(FlashError) {}
    func pluginSearch(_ text: String, plugin: String) throws(FlashError) -> UInt64 { 0 }
    func plugins() throws(FlashError) -> [InstalledPlugin] { [] }
    func installPlugin(folder: URL) throws(FlashError) {}
    func installBoxPlugin(folder: URL) throws(FlashError) {}
    func installScripts(folder: URL) throws(FlashError) {}
    func removePlugin(_ id: String) throws(FlashError) {}
    func setPluginEnabled(_ id: String, _ isEnabled: Bool) throws(FlashError) {}
    func timerList() throws(FlashError) -> [TimerRecord] { items }
    func editTimer(id: UInt64, edit: TimerEdit) throws(FlashError) { edits.append((id, edit)) }
}

private final class SilentTimerLog: LogSink, @unchecked Sendable {
    func write(_ level: LogLevel, _ message: String) {}
}

@Suite(.serialized) @MainActor struct TimersTests {
    @Test func nothingTouchesNotificationCenterWhenEmptyAndStatusItemOnlyWhileNonEmpty() async {
        let core = FakeTimerCore()
        let center = FakeNotificationCenter()
        let notifier = SystemNotifier(client: center, log: SilentTimerLog())
        let power = FakePowerAssertions()
        let keepAwake = IOKitKeepAwake(assertions: power, log: SilentTimerLog())
        let bar = FakeStatusBar()
        let host = StatusItemHost(bar: bar)
        let scheduler = FakeTimerScheduler()
        let now: Int64 = 1_000_000
        let reconciler = TimerReconciler(
            core: core, notifier: notifier, keepAwake: keepAwake, statusHost: host,
            scheduler: scheduler, nowMs: { now }
        )

        // Empty list: notification center untouched, no status item, no wake.
        reconciler.reconcile()
        try? await Task.sleep(for: .milliseconds(20))
        #expect(center.statusChecks == 0)
        #expect(bar.items.isEmpty)
        #expect(scheduler.scheduled.isEmpty)

        // Add a running timer: asks auth once, schedules notification, shows status item with 1 s wake tolerance.
        core.items = [
            TimerRecord(
                id: 1, endsAtMs: now + 600_000, remainingMs: 600_000, kind: .timer, state: .running,
                title: "tea", subtitle: "Ends at 10:10", shortText: "10m", iconKey: "timers.timer",
                alertTitle: "Timer done", alertBody: "tea · 10 min", primaryVerb: "Pause Timer",
                stopVerb: "Cancel Timer"
            )
        ]
        reconciler.reconcile()
        try? await Task.sleep(for: .milliseconds(20))
        #expect(center.requestCount == 1)
        #expect(center.pending.count == 1)
        #expect(bar.items.count == 1)
        #expect(bar.items[0].title == "10m")
        #expect(scheduler.scheduled.last?.tolerance == TimerReconciler.wakeTolerance)

        // Menu words come from the list.
        let menuTitles = bar.items[0].menu?.items.map(\.title) ?? []
        #expect(menuTitles.contains("tea: Ends at 10:10"))
        #expect(menuTitles.contains("Pause Timer"))
        #expect(menuTitles.contains("Cancel Timer"))

        // Paused item schedules nothing and wakes nothing.
        core.items = [
            TimerRecord(
                id: 1, endsAtMs: now + 600_000, remainingMs: 600_000, kind: .timer, state: .paused,
                title: "tea", subtitle: "Paused, 10 min left", shortText: "Paused", iconKey: "timers.timer",
                alertTitle: "Timer done", alertBody: "tea · 10 min", primaryVerb: "Resume Timer",
                stopVerb: "Cancel Timer"
            )
        ]
        scheduler.scheduled.removeAll()
        reconciler.reconcile()
        try? await Task.sleep(for: .milliseconds(20))
        #expect(center.pending.isEmpty)
        #expect(scheduler.scheduled.isEmpty)
        #expect(bar.items[0].title == "Paused")

        // Empty again removes status item.
        core.items = []
        reconciler.reconcile()
        #expect(bar.items.isEmpty)
    }

    @Test func keepAwakeTakesAndReleasesWithTimeoutAndDisplayFlag() {
        let power = FakePowerAssertions()
        let keepAwake = IOKitKeepAwake(assertions: power, log: SilentTimerLog())

        keepAwake.apply(active: true, keepDisplay: true, timeoutSeconds: 3600)
        #expect(power.created.count == 1)
        #expect(power.created[0].type == IOKitKeepAwake.displayAssertionType)
        #expect(power.created[0].timeout == 3600)

        keepAwake.apply(active: true, keepDisplay: false, timeoutSeconds: nil)
        #expect(power.released == [1])
        #expect(power.created.count == 2)
        #expect(power.created[1].type == IOKitKeepAwake.systemAssertionType)
        #expect(power.created[1].timeout == nil)

        keepAwake.releaseAll()
        #expect(power.released == [1, 2])
    }

    @Test func statusHostWritesShownAndHidden() {
        let dir = FileManager.default.temporaryDirectory.appending(path: "flash-status-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let file = dir.appending(path: "timing.log")
        let probe = TimingProbe(file: file)
        let host = StatusItemHost(bar: FakeStatusBar(), probe: probe)
        host.show(key: "timers", title: "10m", image: nil, menu: NSMenu())
        host.hide(key: "timers")
        probe.flush()
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        #expect(text.contains("status_item shown key=timers"))
        #expect(text.contains("status_item hidden key=timers"))
    }

    @Test func notifierSerializesStartThenCancelWithoutReadding() async {
        let center = FakeNotificationCenter()
        center.status = .authorized
        center.holdFirstStatusCheck = true
        let notifier = SystemNotifier(client: center, log: SilentTimerLog())

        let note = ScheduledNotification(
            identifier: "\(SystemNotifier.identifierPrefix)1.1000",
            timerID: 1,
            title: "Timer done",
            body: "tea",
            fireInSeconds: 60
        )
        notifier.sync(wanted: [note]) { _ in }
        try? await Task.sleep(for: .milliseconds(10))
        // Cancel arrives while the first sync is suspended in authorizationStatus().
        notifier.sync(wanted: []) { _ in }
        center.releaseHeldStatusCheck()
        try? await Task.sleep(for: .milliseconds(30))
        #expect(center.pending.isEmpty, "a newer cancel must never be overwritten by an older start sync")
    }

    @Test func notifierDeniedBannerDoesNotRepeatOnPeriodicSync() async {
        let center = FakeNotificationCenter()
        center.status = .denied
        let notifier = SystemNotifier(client: center, log: SilentTimerLog())

        var deniedMessages: [String] = []
        let n1 = ScheduledNotification(
            identifier: "\(SystemNotifier.identifierPrefix)1.1000",
            timerID: 1,
            title: "Timer done",
            body: "tea",
            fireInSeconds: 60
        )
        notifier.sync(wanted: [n1]) { deniedMessages.append($0) }
        try? await Task.sleep(for: .milliseconds(20))
        // Periodic wake with the same active timer must not repeat the denied banner.
        notifier.sync(wanted: [n1]) { deniedMessages.append($0) }
        try? await Task.sleep(for: .milliseconds(20))
        #expect(deniedMessages.count == 1)

        // Starting a second timer while denied informs once for the new timer.
        let n2 = ScheduledNotification(
            identifier: "\(SystemNotifier.identifierPrefix)2.2000",
            timerID: 2,
            title: "Timer done",
            body: "eggs",
            fireInSeconds: 120
        )
        notifier.sync(wanted: [n1, n2]) { deniedMessages.append($0) }
        try? await Task.sleep(for: .milliseconds(20))
        #expect(deniedMessages.count == 2)
    }

    @Test func deniedFallbackSoundDoesNotFireOnPauseOrCancel() async {
        let core = FakeTimerCore()
        let center = FakeNotificationCenter()
        center.status = .denied
        let notifier = SystemNotifier(client: center, log: SilentTimerLog())
        let keepAwake = IOKitKeepAwake(assertions: FakePowerAssertions(), log: SilentTimerLog())
        let host = StatusItemHost(bar: FakeStatusBar())
        let scheduler = FakeTimerScheduler()
        var now: Int64 = 1_795_600_800_000
        let reconciler = TimerReconciler(
            core: core, notifier: notifier, keepAwake: keepAwake, statusHost: host,
            scheduler: scheduler, nowMs: { now }
        )

        core.items = [
            TimerRecord(
                id: 1, endsAtMs: now + 60_000, remainingMs: 60_000, kind: .timer, state: .running,
                title: "tea", subtitle: "Ends at 10:01", shortText: "1m", iconKey: "timers.timer",
                alertTitle: "Timer done", alertBody: "tea", primaryVerb: "Pause Timer", stopVerb: "Cancel Timer"
            )
        ]
        reconciler.reconcile()
        try? await Task.sleep(for: .milliseconds(20))
        #expect(notifier.isDenied)

        // Pause before the deadline: no fallback sound.
        now += 10_000
        core.items = [
            TimerRecord(
                id: 1, endsAtMs: now + 50_000, remainingMs: 50_000, kind: .timer, state: .paused,
                title: "tea", subtitle: "Paused", shortText: "Paused", iconKey: "timers.timer",
                alertTitle: "Timer done", alertBody: "tea", primaryVerb: "Resume Timer", stopVerb: "Cancel Timer"
            )
        ]
        reconciler.reconcile()
        try? await Task.sleep(for: .milliseconds(20))
        #expect(center.playedSounds.isEmpty)

        // Resume then cancel before deadline: still no fallback sound.
        core.items = [
            TimerRecord(
                id: 1, endsAtMs: now + 50_000, remainingMs: 50_000, kind: .timer, state: .running,
                title: "tea", subtitle: "Ends at 10:01", shortText: "<1m", iconKey: "timers.timer",
                alertTitle: "Timer done", alertBody: "tea", primaryVerb: "Pause Timer", stopVerb: "Cancel Timer"
            )
        ]
        reconciler.reconcile()
        now += 5_000
        core.items = []
        reconciler.reconcile()
        #expect(center.playedSounds.isEmpty)
    }

    @Test func deniedFallbackSoundFiresOnPomodoroPhaseBoundary() async {
        let core = FakeTimerCore()
        let center = FakeNotificationCenter()
        center.status = .denied
        let notifier = SystemNotifier(client: center, log: SilentTimerLog())
        let keepAwake = IOKitKeepAwake(assertions: FakePowerAssertions(), log: SilentTimerLog())
        let host = StatusItemHost(bar: FakeStatusBar())
        let scheduler = FakeTimerScheduler()
        var now: Int64 = 1_795_600_800_000
        let reconciler = TimerReconciler(
            core: core, notifier: notifier, keepAwake: keepAwake, statusHost: host,
            scheduler: scheduler, nowMs: { now }
        )

        let focusEnd = now + 60_000
        core.items = [
            TimerRecord(
                id: 2, endsAtMs: focusEnd, remainingMs: 60_000, kind: .pomodoro, state: .running,
                phase: .focus, round: 1, title: "Focus 1 of 4", subtitle: "Ends at 10:01",
                shortText: "1m", iconKey: "timers.focus", alertTitle: "Focus done",
                alertBody: "Time for a 5 min break", primaryVerb: "Pause Pomodoro",
                stopVerb: "Stop Pomodoro", skipVerb: "Skip to Break"
            )
        ]
        reconciler.reconcile()
        try? await Task.sleep(for: .milliseconds(20))
        #expect(notifier.isDenied)
        #expect(center.playedSounds.isEmpty)

        // Advance to focusEnd: same pomodoro id (2), now in Short Break with a new endsAtMs.
        now = focusEnd
        core.items = [
            TimerRecord(
                id: 2, endsAtMs: now + 300_000, remainingMs: 300_000, kind: .pomodoro, state: .running,
                phase: .shortBreak, round: 1, title: "Short Break", subtitle: "Ends at 10:06",
                shortText: "5m", iconKey: "timers.break", alertTitle: "Break done",
                alertBody: "Back to focus", primaryVerb: "Pause Pomodoro",
                stopVerb: "Stop Pomodoro", skipVerb: "Skip to Focus"
            )
        ]
        reconciler.reconcile()
        #expect(center.playedSounds == [SystemNotifier.fallbackSoundName])
    }
}
