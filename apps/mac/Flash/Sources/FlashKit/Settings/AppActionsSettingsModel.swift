import AppKit
import Carbon
import CoreServices
import FlashCore
import Observation

/// One row displayed in Settings > App Actions for an Automation target.
public struct AppActionsRow: Equatable, Identifiable, Sendable {
    public enum Phase: Equatable, Sendable {
        case checking
        case waitingForMacOS
        case didNotStart
        case resolved(ConsentState)
        case stateless
    }

    public var id: String { target.id }
    public let target: AutomationTarget
    public let featuresText: String
    public var phase: Phase
    public var eventStates: [String: ConsentState]

    public var stateText: String {
        switch phase {
        case .checking: return AutomationText.checking
        case .waitingForMacOS: return AutomationText.waitingForMacOS
        case .didNotStart: return AutomationText.didNotStart(for: target)
        case .resolved(let state): return AutomationText.stateLabel(state)
        case .stateless: return ""
        }
    }

    public func noteText(panes: PaneNames) -> String? {
        switch phase {
        case .resolved(let state):
            return AutomationText.rowNote(for: state, target: target, panes: panes)
        case .stateless:
            return target.statelessNote
        case .checking, .waitingForMacOS, .didNotStart:
            return nil
        }
    }

    public var showsAllowButton: Bool {
        guard case .resolved(let state) = phase else { return false }
        if state == .notAsked { return true }
        if state == .notRunning, target.canStartHidden { return true }
        return false
    }

    /// Combines per-event states into one row state using the highest-priority issue first.
    public static func combinedState(from states: [ConsentState]) -> ConsentState {
        if states.contains(.denied) { return .denied }
        if states.contains(.notAsked) { return .notAsked }
        if states.contains(.noAnswer) { return .noAnswer }
        if let failed = states.first(where: {
            if case .failed = $0 { return true }
            return false
        }) {
            return failed
        }
        if states.contains(.notRunning) { return .notRunning }
        return .allowed
    }
}

/// Observable state for Settings > App Actions. Reads consent only while shown (on appear and
/// whenever Flash becomes active) and runs no background timer.
@MainActor
@Observable
public final class AppActionsSettingsModel {
    public private(set) var rows: [AppActionsRow] = []
    public private(set) var personalRows: [PersonalAccessRow] = []
    public private(set) var isAccessibilityGranted = false
    public var panes: PaneNames

    @ObservationIgnored private let listedCommands: @MainActor () -> [CommandEntry]
    @ObservationIgnored private let reader: ConsentReader
    @ObservationIgnored private let channel: AppleEventChannel
    @ObservationIgnored private let prompts: PermissionPrompts?
    @ObservationIgnored private let contactSource: (any ContactSource)?
    @ObservationIgnored private let reminderStore: (any ReminderStore)?
    @ObservationIgnored private let probe: TimingProbe?
    @ObservationIgnored private let openURL: @MainActor (URL) -> Void
    @ObservationIgnored private let notificationCenter: NotificationCenter
    @ObservationIgnored private let isAppInstalled: (String) -> Bool
    @ObservationIgnored private var activeObserver: NSObjectProtocol?
    /// Where macOS announces Accessibility trust changes; injectable for the tests.
    @ObservationIgnored private let distributedCenter: NotificationCenter
    @ObservationIgnored private let refreshLater: @MainActor (Duration, @escaping @MainActor () -> Void) -> Void
    @ObservationIgnored private var accessibilityObserver: NSObjectProtocol?
    @ObservationIgnored private var accessibilityRefreshGeneration = 0
    @ObservationIgnored private var isShown = false
    @ObservationIgnored private var askingTargets: Set<String> = []
    @ObservationIgnored private var askingPersonal: Set<String> = []
    @ObservationIgnored private var readGeneration = 0

    public init(
        listedCommands: @escaping @MainActor () -> [CommandEntry],
        reader: ConsentReader,
        channel: AppleEventChannel,
        prompts: PermissionPrompts?,
        contactSource: (any ContactSource)? = nil,
        reminderStore: (any ReminderStore)? = nil,
        panes: PaneNames = .current,
        probe: TimingProbe? = nil,
        openURL: @escaping @MainActor (URL) -> Void = { NSWorkspace.shared.open($0) },
        notificationCenter: NotificationCenter = .default,
        isAppInstalled: @escaping (String) -> Bool = {
            NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) != nil
        },
        distributedCenter: NotificationCenter = DistributedNotificationCenter.default(),
        refreshLater: @escaping @MainActor (Duration, @escaping @MainActor () -> Void) -> Void = { delay, work in
            DispatchQueue.main.asyncAfter(deadline: .now() + delay.timeInterval) { MainActor.assumeIsolated(work) }
        },
        deferRowBuild: Bool = false
    ) {
        self.listedCommands = listedCommands
        self.reader = reader
        self.channel = channel
        self.prompts = prompts
        self.contactSource = contactSource
        self.reminderStore = reminderStore
        self.panes = panes
        self.probe = probe
        self.openURL = openURL
        self.notificationCenter = notificationCenter
        self.isAppInstalled = isAppInstalled
        self.distributedCenter = distributedCenter
        self.refreshLater = refreshLater
        self.isAccessibilityGranted = prompts?.isGranted ?? false
        // Deferred rows are built by the first `refreshAll` when the page appears, so
        // opening Settings does not pay the LaunchServices checks for a hidden page.
        if !deferRowBuild {
            let commands = listedCommands()
            self.rows = Self.buildRows(listedCommands: commands, isAppInstalled: isAppInstalled)
            self.personalRows = Self.buildPersonalRows(
                listedCommands: commands, contactSource: contactSource, reminderStore: reminderStore)
        }
    }

    public var showsAccessibilityRow: Bool { prompts != nil }

    public var footerText: String {
        AutomationText.pageFooter(panes: panes)
    }

    public func onAppear() {
        isShown = true
        if activeObserver == nil {
            activeObserver = notificationCenter.addObserver(
                forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.refreshAll() }
            }
        }
        if accessibilityObserver == nil {
            // The toggle in System Settings does not activate Flash when both windows are side by side.
            accessibilityObserver = distributedCenter.addObserver(
                forName: Self.accessibilityAPINotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.accessibilityTrustChanged() }
            }
        }
        refreshAll()
    }

    public func onDisappear() {
        isShown = false
        if let activeObserver {
            notificationCenter.removeObserver(activeObserver)
            self.activeObserver = nil
        }
        if let accessibilityObserver {
            distributedCenter.removeObserver(accessibilityObserver)
            self.accessibilityObserver = nil
        }
        reminderStore?.releaseStore()
    }

    /// Posted by macOS when any app's Accessibility trust changes.
    public static let accessibilityAPINotification = NSNotification.Name("com.apple.accessibility.api")
    /// TCC commits the change a moment after the notification; a burst of toggles reads once.
    public static let accessibilityRefreshDelay: Duration = .milliseconds(150)

    /// Re-reads the grant after `accessibilityRefreshDelay`, coalescing a burst into one read.
    public func accessibilityTrustChanged() {
        accessibilityRefreshGeneration += 1
        let generation = accessibilityRefreshGeneration
        refreshLater(Self.accessibilityRefreshDelay) { [weak self] in
            guard let self, self.isShown, generation == self.accessibilityRefreshGeneration else { return }
            self.isAccessibilityGranted = self.prompts?.isGranted ?? false
        }
    }

    @discardableResult
    public func allowAccessibility() -> PermissionPress {
        let press = prompts?.press() ?? .nothing
        isAccessibilityGranted = prompts?.isGranted ?? false
        return press
    }

    public func openAutomationSettings() {
        openURL(panes.automationURL)
    }

    public func openContactsSettings() {
        openURL(panes.contactsURL)
    }

    public func openRemindersSettings() {
        openURL(panes.remindersURL)
    }

    public func openPersonalSettings(id: String) {
        switch id {
        case "contacts": openContactsSettings()
        case "reminders": openRemindersSettings()
        default: break
        }
    }

    public func allowPersonal(id: String) {
        guard !askingPersonal.contains(id),
            let index = personalRows.firstIndex(where: { $0.id == id }),
            personalRows[index].state == .notDetermined
        else { return }
        switch id {
        case "contacts":
            guard let contactSource else { return }
            requestPersonalAccess(id: id, at: index, request: contactSource.requestAccess)
        case "reminders":
            guard let reminderStore else { return }
            requestPersonalAccess(id: id, at: index, request: reminderStore.requestAccess)
        default:
            return
        }
    }

    private func requestPersonalAccess(
        id: String,
        at index: Int,
        request: (@escaping @MainActor (PersonalAccess) -> Void) -> Void
    ) {
        askingPersonal.insert(id)
        personalRows[index].isWaitingForMacOS = true
        let startedAt = uptimeNanoseconds()
        request { [weak self] newState in
            guard let self else { return }
            self.askingPersonal.remove(id)
            let ms = Int((uptimeNanoseconds() - startedAt) / 1_000_000)
            self.probe?.write("personal access kind=\(id) state=\(newState.logName) ms=\(ms)")
            if let currentIdx = self.personalRows.firstIndex(where: { $0.id == id }) {
                self.personalRows[currentIdx].isWaitingForMacOS = false
                self.personalRows[currentIdx].state = newState
            }
        }
    }

    public func allow(targetID: String) {
        guard let index = rows.firstIndex(where: { $0.id == targetID }) else { return }
        guard !askingTargets.contains(targetID) else { return }
        let target = rows[index].target
        guard case .resolved(let currentState) = rows[index].phase else { return }

        if currentState == .notRunning, target.canStartHidden,
            case .bundle(let bundleID) = target.address
        {
            askingTargets.insert(targetID)
            rows[index].phase = .waitingForMacOS
            channel.startHiddenIfNeeded(
                bundleID: bundleID,
                hides: target.hidesWhenStarted,
                addsToRecentItems: target.addsToRecentItemsOnStart
            ) { [weak self] started in
                guard let self else { return }
                guard started else {
                    self.askingTargets.remove(targetID)
                    self.updateRow(targetID: targetID, phase: .didNotStart)
                    return
                }
                guard let firstFeature = target.features.first else {
                    self.askingTargets.remove(targetID)
                    return
                }
                self.askSingleFeature(target: target, feature: firstFeature, afterStart: true)
            }
            return
        }

        guard currentState == .notAsked else { return }
        let feature =
            target.features.first { rows[index].eventStates[$0.eventName] == .notAsked }
            ?? target.features.first
        guard let feature else { return }
        askingTargets.insert(targetID)
        rows[index].phase = .waitingForMacOS
        askSingleFeature(target: target, feature: feature, afterStart: false)
    }

    public func refreshAll() {
        guard isShown else { return }
        isAccessibilityGranted = prompts?.isGranted ?? false
        syncRows()
        refreshPersonalRow(id: "contacts") { contactSource?.authorizationStatus() }
        refreshPersonalRow(id: "reminders") { reminderStore?.authorizationStatus() }
        readGeneration += 1
        let generation = readGeneration
        for index in rows.indices {
            let target = rows[index].target
            guard target.statelessNote == nil else { continue }
            guard !askingTargets.contains(target.id) else { continue }
            rows[index].phase = .checking
            readTarget(target, generation: generation)
        }
    }

    private func syncRows() {
        let existingByID = Dictionary(uniqueKeysWithValues: rows.map { ($0.id, $0) })
        let commands = listedCommands()
        let fresh = Self.buildRows(listedCommands: commands, isAppInstalled: isAppInstalled)
        rows = fresh.map { row in
            guard askingTargets.contains(row.id), let kept = existingByID[row.id] else {
                return row
            }
            var preserved = row
            preserved.phase = kept.phase
            preserved.eventStates = kept.eventStates
            return preserved
        }
        let existingPersonal = Dictionary(uniqueKeysWithValues: personalRows.map { ($0.id, $0) })
        personalRows = Self.buildPersonalRows(
            listedCommands: commands, contactSource: contactSource, reminderStore: reminderStore
        ).map { row in
            guard askingPersonal.contains(row.id), let kept = existingPersonal[row.id] else {
                return row
            }
            return kept
        }
    }

    private func refreshPersonalRow(id: String, readState: () -> PersonalAccess?) {
        guard let state = readState(),
            let index = personalRows.firstIndex(where: { $0.id == id }),
            !askingPersonal.contains(id)
        else { return }
        personalRows[index].state = state
        probe?.write("personal access kind=\(id) state=\(state.logName) ms=0")
    }

    private static func buildPersonalRows(
        listedCommands: [CommandEntry],
        contactSource: (any ContactSource)?,
        reminderStore: (any ReminderStore)?
    ) -> [PersonalAccessRow] {
        var rows: [PersonalAccessRow] = []
        if let contactSource, let cmd = listedCommands.first(where: { $0.iconKey == "contacts.search" }) {
            rows.append(
                PersonalAccessRow(
                    id: "contacts",
                    kind: .contacts,
                    title: PersonalAccessText.contactsRowTitle,
                    featuresText: cmd.title,
                    state: contactSource.authorizationStatus()
                ))
        }
        if let reminderStore {
            let titles = ["reminders.search", "reminders.add"].compactMap { key in
                listedCommands.first(where: { $0.iconKey == key })?.title
            }
            if !titles.isEmpty {
                rows.append(
                    PersonalAccessRow(
                        id: "reminders",
                        kind: .reminders,
                        title: PersonalAccessText.remindersRowTitle,
                        featuresText: titles.joined(separator: ", "),
                        state: reminderStore.authorizationStatus()
                    ))
            }
        }
        return rows
    }

    private func askSingleFeature(target: AutomationTarget, feature: AutomationFeature, afterStart: Bool) {
        reader.ask(feature.request) { [weak self] reading in
            guard let self else { return }
            self.askingTargets.remove(target.id)
            if afterStart,
                reading.state == .notRunning || reading.state == .failed(Int32(connectionInvalid))
            {
                self.probe?.write(
                    "automation ask target=\(target.id) event=\(feature.eventName) state=did_not_start")
                self.updateRow(targetID: target.id, phase: .didNotStart)
                return
            }
            self.probe?.write(
                "automation ask target=\(target.id) event=\(feature.eventName) state=\(reading.state.logName)")
            if let index = self.rows.firstIndex(where: { $0.id == target.id }) {
                self.rows[index].eventStates[feature.eventName] = reading.state
            }
            let remaining = target.features.filter { $0.eventName != feature.eventName }
            if remaining.isEmpty {
                self.finalizeRow(target: target)
            } else {
                self.readRemainingFeatures(target: target, features: remaining)
            }
        }
    }

    private func readRemainingFeatures(target: AutomationTarget, features: [AutomationFeature]) {
        var pending = features.count
        for feature in features {
            reader.read(feature.request) { [weak self] reading in
                guard let self else { return }
                self.probe?.write(
                    "automation read target=\(target.id) event=\(feature.eventName) state=\(reading.state.logName) ms=\(reading.durationMilliseconds)"
                )
                if let index = self.rows.firstIndex(where: { $0.id == target.id }) {
                    self.rows[index].eventStates[feature.eventName] = reading.state
                }
                pending -= 1
                if pending == 0 {
                    self.finalizeRow(target: target)
                }
            }
        }
    }

    private func readTarget(_ target: AutomationTarget, generation: Int) {
        var pending = target.features.count
        guard pending > 0 else { return }
        for feature in target.features {
            reader.read(feature.request) { [weak self] reading in
                guard let self else { return }
                self.probe?.write(
                    "automation read target=\(target.id) event=\(feature.eventName) state=\(reading.state.logName) ms=\(reading.durationMilliseconds)"
                )
                guard self.isShown, self.readGeneration == generation, !self.askingTargets.contains(target.id) else {
                    return
                }
                if let index = self.rows.firstIndex(where: { $0.id == target.id }) {
                    self.rows[index].eventStates[feature.eventName] = reading.state
                }
                pending -= 1
                if pending == 0 {
                    self.finalizeRow(target: target)
                }
            }
        }
    }

    private func finalizeRow(target: AutomationTarget) {
        guard let index = rows.firstIndex(where: { $0.id == target.id }) else { return }
        let states = target.features.compactMap { rows[index].eventStates[$0.eventName] }
        rows[index].phase = .resolved(AppActionsRow.combinedState(from: states))
    }

    private func updateRow(targetID: String, phase: AppActionsRow.Phase) {
        guard let index = rows.firstIndex(where: { $0.id == targetID }) else { return }
        rows[index].phase = phase
    }

    private static func buildRows(
        listedCommands: [CommandEntry],
        isAppInstalled: (String) -> Bool
    ) -> [AppActionsRow] {
        var titleByID: [String: String] = [:]
        for entry in listedCommands {
            titleByID[entry.iconKey] = entry.title
        }
        return AutomationTarget.all.compactMap { target in
            guard target.isListed else { return nil }
            if AutomationTarget.tabBrowserIDs.contains(target.id),
                case .bundle(let bundleID) = target.address,
                !isAppInstalled(bundleID)
            {
                return nil
            }
            var seenIDs: Set<String> = []
            var titles: [String] = []
            for feature in target.features where !seenIDs.contains(feature.commandID) {
                if let title = titleByID[feature.commandID] {
                    seenIDs.insert(feature.commandID)
                    titles.append(title)
                }
            }
            guard !titles.isEmpty else { return nil }
            return AppActionsRow(
                target: target,
                featuresText: titles.joined(separator: ", "),
                phase: target.statelessNote == nil ? .checking : .stateless,
                eventStates: [:])
        }
    }
}
