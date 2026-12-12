import AppKit
import FlashCore
import Foundation

/// What the menu bar menu shows of a running session.
public struct FocusMenuSnapshot: Equatable, Sendable {
    public var line: String
    public var status: FocusSessionStatus
    public var snoozeMinutes: [Int]

    public var isPaused: Bool { status == .paused }
}

/// Runs Flash Focus on the Mac: it enforces the core's Block/Allow decision on every app that comes
/// to the front, keeps the menu bar countdown, switches paired tools on and off, and reopens the
/// apps it closed. The core owns the session; this class only reacts to it. With no session it
/// holds no timer, so an idle Focus costs nothing.
@MainActor
public final class FocusController {
    public static let statusItemKey = "focus"
    static let tickInterval: Duration = .seconds(1)
    static let tickTolerance: Duration = .milliseconds(100)

    private let core: CoreClient
    private let apps: FocusAppControl
    private let timers: RepeatingTimers
    private let statusHost: StatusItemHost?
    private let log: LogSink
    private let ownBundleID: String?
    public var pairing: FocusPairing

    public private(set) var state: FocusSessionState = .idle
    /// Tools this session switched on, and so the only ones it switches off again.
    public private(set) var pairedByFocus: Set<FocusPairedTool> = []
    /// The apps closed this session, kept here as well: any read of the core may see the timer run
    /// out first, and the core then drops its own list before `tick` could hand it over.
    public private(set) var closedThisSession: [FocusRestoreApp] = []
    private var ticker: (any ScheduledWork)?
    private var menuTargets: [FocusMenuTarget] = []
    /// A session the Focus filter started, so only that one is ended when the system Focus ends.
    private var startedByFilter = false

    /// A short line for the launcher or a HUD: an app was closed, a session started or ended.
    public var onStatus: (@MainActor (String) -> Void)?
    /// The menu bar menu's view of the session; nil while idle.
    public var onMenuSnapshot: (@MainActor (FocusMenuSnapshot?) -> Void)?
    /// Opens Settings on the Focus page (from the status item).
    public var onOpenSettings: (@MainActor () -> Void)?

    public init(
        core: CoreClient, apps: FocusAppControl, timers: RepeatingTimers, statusHost: StatusItemHost?, log: LogSink,
        pairing: FocusPairing = FocusPairing(), ownBundleID: String? = Bundle.main.bundleIdentifier
    ) {
        self.core = core
        self.apps = apps
        self.timers = timers
        self.statusHost = statusHost
        self.log = log
        self.pairing = pairing
        self.ownBundleID = ownBundleID
    }

    public var isRunning: Bool { state.status.isRunning }
    public var isTicking: Bool { ticker != nil }

    /// Picks up a session that outlived the last launch: it runs on, but tools are not paired
    /// again, because the user may have switched them off on purpose.
    public func adoptPersistedSession() {
        guard let json = try? core.focusStateJSON(), let read = FocusJSON.decode(FocusSessionState.self, json) else {
            return
        }
        apply(read, restore: nil, pairs: false)
    }

    // MARK: Commands

    /// Starts a session from `categoryID` (the first category when nil) with the default length.
    public func start(categoryID: String? = nil, durationMinutes: Int? = nil) {
        var fields: [String: Any] = [:]
        if let categoryID { fields["category_id"] = categoryID }
        if let durationMinutes { fields["duration_min"] = durationMinutes }
        guard let reply = send(FocusJSON.command("start", fields)),
            let next = FocusJSON.decode(FocusSessionState.self, reply)
        else { return }
        apply(next, restore: nil, pairs: true)
    }

    public func toggle() {
        guard let reply = send(FocusJSON.command("toggle")), let next = FocusJSON.decode(FocusTransition.self, reply)
        else { return }
        apply(next.state, restore: next.restoreApps, pairs: true)
    }

    public func pauseOrResume() {
        guard isRunning else { return }
        let op = state.status == .paused || state.status == .snoozed ? "resume" : "pause"
        guard let reply = send(FocusJSON.command(op)), let next = FocusJSON.decode(FocusSessionState.self, reply) else {
            return
        }
        apply(next, restore: nil, pairs: false)
    }

    public func snooze(minutes: Int) {
        guard isRunning else { return }
        guard let reply = send(FocusJSON.command("snooze", ["minutes": minutes])),
            let next = FocusJSON.decode(FocusSessionState.self, reply)
        else { return }
        apply(next, restore: nil, pairs: false)
        onStatus?("Focus snoozed for \(minutes) min")
    }

    public func extend(minutes: Int) {
        guard isRunning else { return }
        guard let reply = send(FocusJSON.command("edit", ["add_minutes": minutes])),
            let next = FocusJSON.decode(FocusSessionState.self, reply)
        else { return }
        apply(next, restore: nil, pairs: false)
    }

    public func complete() {
        guard let reply = send(FocusJSON.command("complete")), let next = FocusJSON.decode(FocusTransition.self, reply)
        else { return }
        apply(next.state, restore: next.restoreApps, pairs: false)
    }

    /// The 1-second heartbeat while a session runs: the countdown, snooze end and timer expiry.
    public func tick() {
        guard let reply = send(FocusJSON.command("tick")), let next = FocusJSON.decode(FocusTransition.self, reply)
        else { return }
        apply(next.state, restore: next.restoreApps, pairs: false)
    }

    /// `.focusChanged` from the core: a session or category changed somewhere (the launcher's
    /// status row, another window).
    public func coreChanged() {
        guard let json = try? core.focusStateJSON(), let read = FocusJSON.decode(FocusSessionState.self, json) else {
            return
        }
        apply(read, restore: nil, pairs: false)
    }

    /// The system Focus filter turned on (with a category) or off.
    public func applyFilter(_ request: FocusFilterRequest) {
        if request.isOn {
            guard !isRunning else { return }
            start(categoryID: request.categoryID.flatMap(resolveCategory))
            startedByFilter = isRunning
        } else if startedByFilter, isRunning {
            complete()
        }
    }

    /// The filter field takes a category's name or id; the core matches ids only. An unknown name
    /// starts the first category rather than an empty session that would block nothing.
    func resolveCategory(_ nameOrID: String) -> String? {
        guard let json = send(FocusJSON.command("categories_list")),
            let categories = FocusJSON.decode([FocusCategory].self, json)
        else { return nil }
        let match = categories.first {
            $0.id.caseInsensitiveCompare(nameOrID) == .orderedSame
                || $0.name.caseInsensitiveCompare(nameOrID) == .orderedSame
        }
        if match == nil { onStatus?("No Focus category named \(nameOrID); started the first one") }
        return match?.id
    }

    // MARK: Enforcement

    /// An app came to the front (or the session just became active over it).
    public func appActivated(_ bundleID: String?) {
        guard state.status == .active, let bundleID, !bundleID.isEmpty, bundleID != ownBundleID else { return }
        guard let reply = send(FocusJSON.command("should_block", ["app_id": bundleID])),
            FocusJSON.flag("blocked", in: reply)
        else { return }
        switch apps.enforce(bundleID: bundleID) {
        case .terminated(let app):
            remember([app])
            _ = send(
                FocusJSON.command(
                    "push_terminated", ["app_id": app.appID, "launch_path": app.launchPath, "name": app.name]))
            onStatus?("Focus closed \(app.name.isEmpty ? app.appID : app.name)")
        case .hidden(let name):
            onStatus?("Focus hid \(name)")
        case .skipped:
            return
        }
        // The app's name never reaches the log, only that something was enforced.
        log.write(.info, "focus enforced one app")
    }

    // MARK: State

    /// The one place a new state lands, so start and end side effects run exactly once whichever
    /// call saw the change first.
    private func apply(_ next: FocusSessionState, restore: [FocusRestoreApp]?, pairs: Bool) {
        let previous = state
        state = next
        if !previous.status.isRunning, next.status.isRunning {
            sessionStarted(pairs: pairs)
        } else if previous.status.isRunning, !next.status.isRunning {
            sessionEnded(restore: restore ?? [])
        } else if previous.status != .active, next.status == .active {
            appActivated(apps.frontmostBundleID())
        }
        if next.status.isRunning {
            remember(next.restoreApps)
        }
        syncTicker()
        syncStatusItem()
        onMenuSnapshot?(menuSnapshot)
    }

    /// Keeps the core's restore list in the mirror too, so a session adopted after a relaunch still
    /// reopens what it closed before, whichever read sees it end.
    private func remember(_ apps: [FocusRestoreApp]) {
        for app in apps
        where !closedThisSession.contains(where: { $0.appID.caseInsensitiveCompare(app.appID) == .orderedSame }) {
            closedThisSession.append(app)
        }
    }

    private func sessionStarted(pairs: Bool) {
        closedThisSession = []
        pairedByFocus = []
        if pairs {
            pair(.dimmer, wanted: state.pairDimmer, isOn: pairing.isDimmerOn, set: pairing.setDimmer)
            pair(.ambient, wanted: state.pairAmbient, isOn: pairing.isAmbientOn, set: pairing.setAmbient)
            pair(.pomodoro, wanted: state.pairPomodoro, isOn: pairing.isPomodoroOn, set: pairing.setPomodoro)
            let name = state.categoryName.isEmpty ? "Focus" : state.categoryName
            onStatus?("Focus started: \(name)")
        }
        if state.status == .active {
            appActivated(apps.frontmostBundleID())
        }
    }

    private func pair(
        _ tool: FocusPairedTool, wanted: Bool, isOn: @MainActor () -> Bool, set: @MainActor (Bool) -> Void
    ) {
        guard wanted, !isOn() else { return }
        set(true)
        pairedByFocus.insert(tool)
    }

    private func sessionEnded(restore: [FocusRestoreApp]) {
        startedByFilter = false
        var toReopen = restore
        if toReopen.isEmpty, core.boolSetting("focus.restore_terminated_apps") ?? true {
            toReopen = closedThisSession
        }
        for app in toReopen {
            apps.relaunch(app)
        }
        if pairedByFocus.contains(.dimmer) { pairing.setDimmer(false) }
        if pairedByFocus.contains(.ambient) { pairing.setAmbient(false) }
        if pairedByFocus.contains(.pomodoro) { pairing.setPomodoro(false) }
        pairedByFocus = []
        closedThisSession = []
        onStatus?(toReopen.isEmpty ? "Focus complete" : "Focus complete \u{00B7} reopened \(toReopen.count) apps")
        log.write(.info, "focus session ended reopened=\(toReopen.count)")
    }

    private func syncTicker() {
        if isRunning {
            if ticker == nil {
                ticker = timers.start(interval: Self.tickInterval, tolerance: Self.tickTolerance) { [weak self] in
                    self?.tick()
                }
            }
        } else {
            ticker?.cancel()
            ticker = nil
        }
    }

    // MARK: Menu bar

    public var menuSnapshot: FocusMenuSnapshot? {
        guard isRunning else { return nil }
        let name = state.categoryName.isEmpty ? "Focus" : state.categoryName
        let line: String
        switch state.status {
        case .paused: line = "Focus Paused \u{00B7} \(name) \u{00B7} \(state.countdownText)"
        case .snoozed: line = "Focus Snoozed \u{00B7} \(state.countdownText)"
        default: line = "Focus \u{00B7} \(name) \u{00B7} \(state.countdownText)"
        }
        return FocusMenuSnapshot(line: line, status: state.status, snoozeMinutes: state.snoozePolicy.offeredMinutes)
    }

    /// The live countdown in the menu bar, while a session runs and the setting allows it.
    public var showsCountdown: Bool {
        isRunning && (core.boolSetting("focus.show_menubar_countdown") ?? true)
    }

    public func syncStatusItem() {
        guard let statusHost else { return }
        guard showsCountdown else {
            statusHost.hide(key: Self.statusItemKey)
            menuTargets.removeAll()
            return
        }
        let title = state.status == .paused ? "Paused" : state.countdownText
        let image = CommandSymbols.image(symbol: "scope", description: "Focus")
        statusHost.show(
            key: Self.statusItemKey, title: title, image: image, toolTip: menuSnapshot?.line, menu: buildMenu())
    }

    private func buildMenu() -> NSMenu {
        menuTargets.removeAll()
        let menu = NSMenu()
        let header = NSMenuItem(title: menuSnapshot?.line ?? "Focus", action: nil, keyEquivalent: "")
        header.isEnabled = false
        menu.addItem(header)
        menu.addItem(.separator())
        let pauseTitle = state.status == .active ? "Pause Focus" : "Resume Focus"
        menu.addItem(item(pauseTitle) { [weak self] in self?.pauseOrResume() })
        if state.status == .active {
            for minutes in state.snoozePolicy.offeredMinutes {
                menu.addItem(item("Snooze \(minutes) min") { [weak self] in self?.snooze(minutes: minutes) })
            }
        }
        menu.addItem(item("Add 5 Minutes") { [weak self] in self?.extend(minutes: 5) })
        menu.addItem(item("Complete Focus") { [weak self] in self?.complete() })
        menu.addItem(.separator())
        menu.addItem(item("Focus Settings\u{2026}") { [weak self] in self?.onOpenSettings?() })
        return menu
    }

    private func item(_ title: String, _ action: @escaping @MainActor () -> Void) -> NSMenuItem {
        let target = FocusMenuTarget(action)
        menuTargets.append(target)
        let item = NSMenuItem(title: title, action: #selector(FocusMenuTarget.invoke), keyEquivalent: "")
        item.target = target
        return item
    }

    /// The titles of the status item's menu, for tests.
    var menuTitles: [String] {
        buildMenu().items.filter { !$0.isSeparatorItem }.map(\.title)
    }

    // MARK: Core

    private func send(_ json: String) -> String? {
        do {
            return try core.focusCommandJSON(json)
        } catch {
            onStatus?(error.message)
            log.write(.warn, "focus command failed: \(error.kind)")
            return nil
        }
    }

    /// Stops the heartbeat and removes the status item; the session itself lives on in the core.
    public func shutdown() {
        ticker?.cancel()
        ticker = nil
        statusHost?.hide(key: Self.statusItemKey)
        menuTargets.removeAll()
        onStatus = nil
        onMenuSnapshot = nil
        onOpenSettings = nil
    }
}

@MainActor
private final class FocusMenuTarget: NSObject {
    private let callback: @MainActor () -> Void

    init(_ callback: @escaping @MainActor () -> Void) {
        self.callback = callback
    }

    @objc func invoke() {
        callback()
    }
}
