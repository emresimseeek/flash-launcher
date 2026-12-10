import AppKit
import EventKit
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

@MainActor
private final class FakeReminderStore: ReminderStore {
    let sourceTag = "os"
    var status: PersonalAccess = .authorized
    var nextRequestStatus: PersonalAccess = .authorized
    var deferRequest = false
    var deferReads = false
    var deferMutations = false
    var swallowReadOnCancel = false
    var defaultList = "Reminders"
    var scriptedItems: [RawReminder] = []
    var completeOutcome: ReminderMutationOutcome = .ok
    var reopenOutcome: ReminderMutationOutcome = .ok
    var addOutcome: ReminderMutationOutcome = .ok

    private(set) var storeInstanceCount = 0
    private var hasLiveStore = false
    var hasActiveStore: Bool { hasLiveStore }
    private(set) var requestCount = 0
    private(set) var readCount = 0
    private(set) var defaultListReadCount = 0
    private(set) var cancelCount = 0
    private(set) var releaseCount = 0
    private(set) var completedIDs: [String] = []
    private(set) var reopenedIDs: [String] = []
    private(set) var addedTitles: [String] = []
    var onReleaseStore: (@Sendable () -> Void)?
    private(set) var activeObservers = 0
    private var nextObserverID = 1
    private var observers: [Int: @MainActor () -> Void] = [:]
    private var pendingRequest: (@MainActor (PersonalAccess) -> Void)?
    private var pendingReads: [@MainActor (ReminderReadOutcome) -> Void] = []
    private var pendingMutations:
        [(defaultOutcome: ReminderMutationOutcome, done: @MainActor (ReminderMutationOutcome) -> Void)] = []

    var pendingReadCount: Int { pendingReads.count }
    var pendingMutationCount: Int { pendingMutations.count }

    private func touchStore() {
        if !hasLiveStore {
            hasLiveStore = true
            storeInstanceCount += 1
        }
    }

    func authorizationStatus() -> PersonalAccess { status }

    func requestAccess(done: @escaping @MainActor (PersonalAccess) -> Void) {
        touchStore()
        requestCount += 1
        if deferRequest {
            pendingRequest = done
            return
        }
        status = nextRequestStatus
        done(nextRequestStatus)
    }

    func finishPendingRequest(_ granted: PersonalAccess) {
        status = granted
        let pending = pendingRequest
        pendingRequest = nil
        pending?(granted)
    }

    func readOpen(done: @escaping @MainActor (ReminderReadOutcome) -> Void) {
        touchStore()
        readCount += 1
        if deferReads {
            pendingReads.append(done)
            return
        }
        let capped = ReminderSourceHelper.capAndNormalize(scriptedItems)
        done(
            .loaded(
                items: capped.items, listCount: capped.listCount, defaultList: defaultList,
                truncated: capped.truncated))
    }

    func finishNextRead(with outcome: ReminderReadOutcome? = nil) {
        guard !pendingReads.isEmpty else { return }
        let completion = pendingReads.removeFirst()
        if let outcome {
            completion(outcome)
            return
        }
        let capped = ReminderSourceHelper.capAndNormalize(scriptedItems)
        completion(
            .loaded(
                items: capped.items, listCount: capped.listCount, defaultList: defaultList,
                truncated: capped.truncated))
    }

    func defaultListName(done: @escaping @MainActor (ReminderDefaultListOutcome) -> Void) {
        touchStore()
        defaultListReadCount += 1
        done(.loaded(name: defaultList))
    }

    func complete(id: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) {
        touchStore()
        completedIDs.append(id)
        if deferMutations {
            pendingMutations.append((completeOutcome, done))
            return
        }
        done(completeOutcome)
    }

    func reopen(id: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) {
        touchStore()
        reopenedIDs.append(id)
        if deferMutations {
            pendingMutations.append((reopenOutcome, done))
            return
        }
        done(reopenOutcome)
    }

    func add(title: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) {
        touchStore()
        addedTitles.append(title)
        if deferMutations {
            pendingMutations.append((addOutcome, done))
            return
        }
        done(addOutcome)
    }

    func finishNextMutation(with outcome: ReminderMutationOutcome? = nil) {
        guard !pendingMutations.isEmpty else { return }
        let pending = pendingMutations.removeFirst()
        pending.done(outcome ?? pending.defaultOutcome)
    }

    func cancelRead() {
        cancelCount += 1
        if swallowReadOnCancel {
            pendingReads.removeAll()
        }
    }

    func releaseStore() {
        releaseCount += 1
        hasLiveStore = false
        onReleaseStore?()
    }

    func addChangeObserver(_ handler: @escaping @MainActor () -> Void) -> AnyObject? {
        let id = nextObserverID
        nextObserverID += 1
        observers[id] = handler
        activeObservers = observers.count
        return NSNumber(value: id)
    }

    func removeChangeObserver(_ token: AnyObject) {
        if let num = token as? NSNumber {
            observers.removeValue(forKey: num.intValue)
        }
        activeObservers = observers.count
    }

    func fireStoreChanged() {
        for handler in observers.values {
            handler()
        }
    }
}

private func sampleRawReminders() -> [RawReminder] {
    [
        RawReminder(id: "ek-1", title: "Pay rent", listName: "Personal", dueLocalDay: 20_500, dueLocalMinute: 600),
        RawReminder(id: "ek-2", title: "Buy milk", listName: "Groceries", dueLocalDay: nil, dueLocalMinute: nil),
    ]
}

@MainActor
private func makeSession(
    core: FakeCore,
    store: FakeReminderStore,
    log: LogSink = RecordingLogSink(),
    probe: TimingProbe? = nil
) -> PersonalSession {
    PersonalSession(
        core: core,
        contactSource: FixtureContactSource(fixtureDirectory: nil, accessOverride: .denied),
        reminderStore: store,
        log: log,
        probe: probe)
}

@MainActor
@Suite struct PersonalRemindersTests {
    @Test func theScopeReadsOncePerShowAndSecondEntryFeedsFromCache() {
        let core = FakeCore()
        let store = FakeReminderStore()
        store.defaultList = "Inbox"
        store.scriptedItems = sampleRawReminders()
        let session = makeSession(core: core, store: store)

        session.enterRemindersScope()
        #expect(store.readCount == 1)
        #expect(store.activeObservers == 1)
        #expect(core.state.withLock { $0.reminderFeeds.last?.records.count } == 2)

        session.leaveRemindersScope()
        #expect(store.activeObservers == 0)
        #expect(core.state.withLock { $0.reminderFeeds.last?.records.isEmpty } == true)

        session.enterRemindersScope()
        #expect(store.readCount == 1)
        #expect(core.state.withLock { $0.reminderFeeds.last?.records.count } == 2)
    }

    @Test func hideEmptiesTheFeedAndDropsCacheAndStoreAfterReminders() {
        let core = FakeCore()
        let store = FakeReminderStore()
        store.scriptedItems = sampleRawReminders()
        let events = Mutex<[String]>([])
        store.onReleaseStore = { events.withLock { $0.append("releaseStore") } }
        core.state.withLock {
            $0.onSetReminders = { feed in
                if feed.records.isEmpty {
                    events.withLock { $0.append("clearFeed") }
                }
            }
        }
        let session = makeSession(core: core, store: store)

        session.enterRemindersScope()
        #expect(store.storeInstanceCount == 1)

        events.withLock { $0.removeAll() }
        session.hide()
        #expect(store.activeObservers == 0)
        #expect(store.releaseCount == 1)
        #expect(events.withLock { $0 } == ["clearFeed", "releaseStore"])

        session.enterRemindersScope()
        #expect(store.readCount == 2)
        #expect(store.storeInstanceCount == 2)
    }

    @Test func oneStorePerShowAcrossReReadAndMutations() {
        let core = FakeCore()
        let store = FakeReminderStore()
        store.scriptedItems = sampleRawReminders()
        let session = makeSession(core: core, store: store)

        session.enterRemindersScope()
        session.completeReminder(token: "r.0")
        store.fireStoreChanged()
        session.leaveRemindersScope()
        session.enterReminderAddScope()
        #expect(store.storeInstanceCount == 1)
        session.hide()
        session.enterRemindersScope()
        #expect(store.storeInstanceCount == 2)
    }

    @Test func changeWhileOpenAndNoObserverWhileClosedAndLeaveCancelsRead() {
        let core = FakeCore()
        let store = FakeReminderStore()
        store.deferReads = true
        let session = makeSession(core: core, store: store)

        session.enterRemindersScope()
        #expect(store.readCount == 1)
        #expect(store.activeObservers == 1)

        store.fireStoreChanged()
        #expect(store.readCount == 1)

        store.finishNextRead(
            with: .loaded(items: sampleRawReminders(), listCount: 2, defaultList: "Inbox", truncated: false))
        #expect(store.readCount == 2)

        store.finishNextRead(
            with: .loaded(items: [sampleRawReminders()[0]], listCount: 1, defaultList: "Inbox", truncated: false))
        #expect(core.state.withLock { $0.reminderFeeds.last?.records.count } == 1)

        session.leaveRemindersScope()
        #expect(store.cancelCount == 1)
        #expect(store.activeObservers == 0)
        store.fireStoreChanged()
        #expect(store.readCount == 2)

        // Abandoned read completes after leave and must feed nothing.
        session.hide()
        let feedsBefore = core.state.withLock { $0.reminderFeeds.count }
        session.enterRemindersScope()
        #expect(store.readCount == 3)
        session.leaveRemindersScope()
        let feedsAtLeave = core.state.withLock { $0.reminderFeeds.count }
        #expect(feedsAtLeave > feedsBefore)
        store.finishNextRead(
            with: .loaded(items: sampleRawReminders(), listCount: 2, defaultList: "Inbox", truncated: false))
        #expect(core.state.withLock { $0.reminderFeeds.count } == feedsAtLeave)
    }

    @Test func addScopeFeedsOnlyTheDefaultListAndShowsTypeAReminder() throws {
        let scratch = Scratch("reminders-add-scope")
        let store = FakeReminderStore()
        store.defaultList = "Inbox"
        store.scriptedItems = sampleRawReminders()
        let harness = DelegateHarness(scratch: scratch)
        harness.services.reminderStore = { _, _ in store }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.reminderAdd)
        #expect(store.defaultListReadCount == 1)
        #expect(store.readCount == 0)
        let lastFeed = harness.core.state.withLock { $0.reminderFeeds.last }
        #expect(lastFeed?.defaultList == "Inbox")
        #expect(lastFeed?.records.isEmpty == true)
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == PersonalAccessText.typeAReminder)
        #expect(controller.content.header.stringValue == "Add Reminder")
    }

    @Test func notDeterminedAsksDeniedOpensSheetAndFullAccessIsOnlyAllowedState() {
        let core = FakeCore()
        let store = FakeReminderStore()
        store.status = .notDetermined
        store.deferRequest = true
        store.scriptedItems = sampleRawReminders()
        let session = makeSession(core: core, store: store)

        var emptyMessages: [String?] = []
        var deniedPrompts: [String] = []
        session.onRemindersEmptyMessageChanged = { emptyMessages.append($0) }
        session.onRemindersDenied = { deniedPrompts.append($0) }

        session.enterRemindersScope()
        #expect(store.requestCount == 1)
        #expect(store.readCount == 0)
        #expect(emptyMessages.last == PersonalAccessText.waitingForMacOS)
        store.finishPendingRequest(.authorized)
        #expect(store.readCount == 1)

        session.hide()
        store.status = .denied
        session.enterRemindersScope()
        #expect(store.readCount == 1)
        #expect(deniedPrompts == ["Search Reminders"])
        #expect(emptyMessages.last == PersonalAccessText.remindersDeniedStatus)

        #expect(MacReminderStore.mapAuthorizationStatus(.fullAccess) == .authorized)
        #expect(MacReminderStore.mapAuthorizationStatus(.writeOnly) == .denied)
        #expect(MacReminderStore.mapAuthorizationStatus(.denied) == .denied)
        #expect(MacReminderStore.mapAuthorizationStatus(.restricted) == .restricted)
        #expect(MacReminderStore.mapAuthorizationStatus(.notDetermined) == .notDetermined)
    }

    @Test func completeReopenSurvivesReReadAndGoneTriggersReRead() throws {
        let scratch = Scratch("reminders-complete-reopen")
        let store = FakeReminderStore()
        store.scriptedItems = sampleRawReminders()
        let harness = DelegateHarness(scratch: scratch)
        harness.services.reminderStore = { _, _ in store }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.reminders)
        #expect(harness.core.state.withLock { $0.reminderFeeds.last?.records.map(\.isCompleted) } == [false, false])

        // Complete keeps Flash open and marks row completed.
        controller.session(controller.session, perform: .completeReminder(token: "r.0"), row: nil)
        #expect(controller.isShown)
        #expect(store.completedIDs == ["ek-1"])
        #expect(harness.core.state.withLock { $0.reminderFeeds.last?.records.map(\.isCompleted) } == [true, false])
        #expect(harness.core.state.withLock { $0.reminderFeeds.last?.records.first?.title } == "Pay rent")

        // Store re-read omits ek-1 (incomplete predicate), yet completed row survives at earlier spot.
        store.scriptedItems = [sampleRawReminders()[1]]
        store.fireStoreChanged()
        let afterReRead = harness.core.state.withLock { $0.reminderFeeds.last?.records ?? [] }
        #expect(afterReRead.count == 2)
        #expect(afterReRead[0].title == "Pay rent")
        #expect(afterReRead[0].isCompleted)
        #expect(afterReRead[1].title == "Buy milk")
        #expect(!afterReRead[1].isCompleted)

        // Reopen clears the mark.
        controller.session(controller.session, perform: .reopenReminder(token: "r.0"), row: nil)
        #expect(store.reopenedIDs == ["ek-1"])
        #expect(harness.core.state.withLock { $0.reminderFeeds.last?.records.map(\.isCompleted) } == [false, false])

        // Gone reminder shows message in scope without leaking to root statusLine, and triggers one re-read.
        let readsBefore = store.readCount
        store.completeOutcome = .notFound
        controller.session(controller.session, perform: .completeReminder(token: "r.0"), row: nil)
        #expect(controller.personal.truncatedMessage == PersonalAccessText.reminderGone)
        #expect(delegate.model.actionError == nil)
        #expect(controller.statusLine == nil)
        #expect(store.readCount == readsBefore + 1)
        controller.enter(.root)
        #expect(controller.personal.truncatedMessage == nil)
        #expect(controller.statusLine == nil)
    }

    @Test func addUsesDefaultListHidesAndQueuesFailureForNextShow() throws {
        let scratch = Scratch("reminders-add-action")
        let store = FakeReminderStore()
        let harness = DelegateHarness(scratch: scratch)
        harness.services.reminderStore = { _, _ in store }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.reminderAdd)
        controller.session(controller.session, perform: .addReminder(title: "Call Alex"), row: nil)
        #expect(!controller.isShown)
        #expect(store.addedTitles == ["Call Alex"])
        #expect(delegate.model.actionError == nil)

        controller.show()
        store.addOutcome = .noDefaultList
        controller.session(controller.session, perform: .addReminder(title: "Missing list"), row: nil)
        #expect(!controller.isShown)
        #expect(delegate.model.actionError == PersonalAccessText.reminderSaveFailed)
        #expect(controller.statusLine == PersonalAccessText.reminderSaveFailed)
    }

    @Test func localDayAndFloatingOrDateOnlyEventKitRulesMatchCalendarZone() throws {
        #expect(LocalDay.daysFromEpoch(year: 1970, month: 1, day: 1) == 0)
        #expect(LocalDay.daysFromEpoch(year: 1970, month: 1, day: 2) == 1)

        // Floating date keeps civil day & time regardless of timezone.
        let floating = DateComponents(year: 2026, month: 6, day: 15, hour: 14, minute: 30)
        let tokyo = try #require(TimeZone(identifier: "Asia/Tokyo"))
        let losAngeles = try #require(TimeZone(identifier: "America/Los_Angeles"))
        let newYork = try #require(TimeZone(identifier: "America/New_York"))

        let inTokyo = LocalDay.dueDayAndMinute(from: floating, timeZone: tokyo)
        let inLA = LocalDay.dueDayAndMinute(from: floating, timeZone: losAngeles)
        #expect(inTokyo == inLA)
        let minute = try #require(inTokyo.minute)
        #expect(minute == UInt16(14 * 60 + 30))

        // Date-only components have nil minute.
        let dateOnly = DateComponents(year: 2026, month: 6, day: 15)
        let resolvedDateOnly = LocalDay.dueDayAndMinute(from: dateOnly, timeZone: tokyo)
        #expect(resolvedDateOnly.day == inTokyo.day)
        #expect(resolvedDateOnly.minute == nil)

        // Three fixed timezones across DST change day (2026-03-08 06:30 UTC: 01:30 EST in NY -> same day? wait 01:30 NY is Mar 8;
        // at 2026-03-09 03:30 UTC it is Mar 8 23:30 EDT in NY, Mar 8 20:30 PDT in LA, Mar 9 12:30 JST in Tokyo).
        let utc = try #require(TimeZone(secondsFromGMT: 0))
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = utc
        let instant = try #require(
            cal.date(from: DateComponents(year: 2026, month: 3, day: 9, hour: 3, minute: 30)))
        let nyDay = LocalDay.currentDayAndMinute(now: instant, timeZone: newYork)
        let laDay = LocalDay.currentDayAndMinute(now: instant, timeZone: losAngeles)
        let tokyoDay = LocalDay.currentDayAndMinute(now: instant, timeZone: tokyo)
        #expect(nyDay.day == LocalDay.daysFromEpoch(year: 2026, month: 3, day: 8))
        #expect(laDay.day == nyDay.day)
        #expect(tokyoDay.day == nyDay.day + 1)
    }

    @Test func appActionsRowsSettingsSwitchAndDisableWorkCleanly() throws {
        let panes271 = PaneNames.forVersion(OperatingSystemVersion(majorVersion: 27, minorVersion: 1, patchVersion: 0))
        #expect(panes271.remindersName == "Reminders")
        #expect(panes271.remindersURL.absoluteString.hasSuffix("?Privacy_Reminders"))

        let reminderStore = FakeReminderStore()
        reminderStore.status = .restricted
        let listed = [
            CommandEntry(
                itemKey: "commands:reminders.search", title: "Search Reminders",
                iconKey: "reminders.search", accessory: ""),
            CommandEntry(
                itemKey: "commands:reminders.add", title: "Add Reminder",
                iconKey: "reminders.add", accessory: ""),
        ]
        var opened: [URL] = []
        let platform = FakePlatform()
        let scheduler = ManualScheduler()
        let model = AppActionsSettingsModel(
            listedCommands: { listed },
            reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            prompts: nil,
            reminderStore: reminderStore,
            panes: panes271,
            openURL: { opened.append($0) })
        model.onAppear()
        #expect(model.personalRows.count == 1)
        #expect(model.personalRows[0].id == "reminders")
        #expect(model.personalRows[0].featuresText == "Search Reminders, Add Reminder")
        #expect(model.personalRows[0].stateText == "Restricted")
        #expect(model.personalRows[0].noteText(panes: panes271) == "Restricted by a profile or Screen Time")
        model.openRemindersSettings()
        #expect(opened == [panes271.remindersURL])

        let fakeCore = FakeCore()
        let intModel = IntegrationsSettingsModel(core: fakeCore)
        intModel.setRemindersEnabled(true)
        #expect(intModel.remindersEnabled)
        #expect(fakeCore.state.withLock { $0.settings["reminders.enabled"] } == "true")

        // Closing disabled Reminders scope clears cache.
        let scratch = Scratch("reminders-disable-scope")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.reminderStore = { _, _ in reminderStore }
        reminderStore.status = .authorized
        harness.core.state.withLock { $0.commands = listed }
        let delegate = harness.start()
        defer { delegate.shutdown() }
        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.reminders)
        #expect(controller.session.scope == .reminders)
        harness.core.state.withLock { $0.commands = [] }
        delegate.handle(.settingsChanged(section: "reminders"))
        #expect(controller.session.scope == .root)
        #expect(harness.core.state.withLock { $0.reminderFeeds.last?.records.isEmpty } == true)
    }

    @Test func remindersLogNoPersonalTextAndSymbolsExist() {
        let core = FakeCore()
        let store = FakeReminderStore()
        store.defaultList = "SecretDefaultList"
        store.scriptedItems = [
            RawReminder(
                id: "SecretCalendarItemID-999",
                title: "SecretReminderTitle",
                listName: "SecretListName")
        ]
        let log = RecordingLogSink()
        let lines = Mutex<[Data]>([])
        let probe = TimingProbe { chunk in lines.withLock { $0.append(chunk) } }
        let session = makeSession(core: core, store: store, log: log, probe: probe)

        session.enterRemindersScope()
        session.completeReminder(token: "r.0")
        session.addReminder(title: "SecretAddedTitle")
        probe.flush()

        let probeText = lines.withLock { $0.compactMap { String(data: $0, encoding: .utf8) }.joined() }
        #expect(probeText.contains("reminders read items=1 lists=1 source=os"))
        #expect(probeText.contains("reminder complete ok"))
        #expect(probeText.contains("reminder add ok"))
        for secret in [
            "SecretDefaultList", "SecretCalendarItemID-999", "SecretReminderTitle",
            "SecretListName", "SecretAddedTitle",
        ] {
            #expect(log.count { $0.contains(secret) } == 0)
            #expect(!probeText.contains(secret))
        }

        for name in ["checklist", "circle", "checkmark.circle", "plus.circle"] {
            #expect(NSImage(systemSymbolName: name, accessibilityDescription: nil) != nil)
        }
        #expect(MacReminderStore.queueLabel == "flash.personal.reminders")
        #expect(kindLabel(for: ResultRow.reminderKind) == "Reminder")
    }

    @Test func cancelReadSwallowingCompletionAllowsFreshReadOnReentry() {
        let core = FakeCore()
        let store = FakeReminderStore()
        store.deferReads = true
        store.swallowReadOnCancel = true
        store.scriptedItems = sampleRawReminders()
        let session = makeSession(core: core, store: store)

        var messages: [String?] = []
        session.onRemindersEmptyMessageChanged = { messages.append($0) }

        session.enterRemindersScope()
        #expect(store.readCount == 1)
        #expect(store.pendingReadCount == 1)
        #expect(messages.last == PersonalAccessText.readingReminders)

        // EventKit cancels fetch without invoking completion; re-entry must start a fresh read.
        session.leaveRemindersScope()
        #expect(store.cancelCount == 1)
        #expect(store.pendingReadCount == 0)

        session.enterRemindersScope()
        #expect(store.readCount == 2)
        #expect(store.pendingReadCount == 1)
        store.finishNextRead()
        #expect(core.state.withLock { $0.reminderFeeds.last?.records.count } == 2)
        #expect(messages.last == .some(nil))

        // Hide mid-fetch must also reset reading state for the next show.
        session.hide()
        session.enterRemindersScope()
        #expect(store.readCount == 3)
        session.hide()
        #expect(store.pendingReadCount == 0)
        session.enterRemindersScope()
        #expect(store.readCount == 4)
        store.finishNextRead()
        #expect(core.state.withLock { $0.reminderFeeds.last?.records.count } == 2)

        // A stale late completion from read #5 must not clear read #6's active read state.
        store.swallowReadOnCancel = false
        session.hide()
        session.enterRemindersScope()
        #expect(store.readCount == 5)
        session.leaveRemindersScope()
        session.enterRemindersScope()
        #expect(store.readCount == 6)
        #expect(store.pendingReadCount == 2)
        // Finish stale read #5 first; read #6 must stay active and succeed.
        store.finishNextRead(
            with: .loaded(items: [sampleRawReminders()[0]], listCount: 1, defaultList: "Inbox", truncated: false))
        #expect(core.state.withLock { $0.reminderFeeds.last?.records.isEmpty } == true)
        store.finishNextRead(
            with: .loaded(items: sampleRawReminders(), listCount: 2, defaultList: "Inbox", truncated: false))
        #expect(core.state.withLock { $0.reminderFeeds.last?.records.count } == 2)
    }

    @Test func storeChangeKeepsCacheAndMonotonicTokensPreventWrongTarget() {
        let core = FakeCore()
        let store = FakeReminderStore()
        store.scriptedItems = sampleRawReminders()
        let session = makeSession(core: core, store: store)

        session.enterRemindersScope()
        let initialTokens = core.state.withLock { $0.reminderFeeds.last?.records.map(\.token) ?? [] }
        #expect(initialTokens == ["r.0", "r.1"])

        // Start a deferred background store-change re-read; cachedItems stays intact in the meantime.
        store.deferReads = true
        store.fireStoreChanged()
        #expect(store.readCount == 2)
        #expect(store.pendingReadCount == 1)

        // Completing while re-read is in flight works against the intact cache.
        session.completeReminder(token: "r.0")
        #expect(store.completedIDs == ["ek-1"])
        #expect(core.state.withLock { $0.reminderFeeds.last?.records.map(\.isCompleted) } == [true, false])

        // Re-read returns a new item prepended at index 0 plus ek-2; ek-1 stays at index 0 (afterID == nil)
        // with "r.0", Call Bob gets monotonic "r.2", and Buy milk keeps "r.1".
        let inserted = RawReminder(
            id: "ek-0", title: "Call Bob", listName: "Work", dueLocalDay: 20_400, dueLocalMinute: 500)
        store.finishNextRead(
            with: .loaded(
                items: [inserted, sampleRawReminders()[1]], listCount: 2, defaultList: "Inbox", truncated: false))
        let afterRecords = core.state.withLock { $0.reminderFeeds.last?.records ?? [] }
        #expect(afterRecords.map(\.token) == ["r.0", "r.2", "r.1"])
        #expect(afterRecords.map(\.title) == ["Pay rent", "Call Bob", "Buy milk"])

        // When ek-0 shifts open rows down on another re-read, activating "r.1" still targets ek-2,
        // and activating "r.0" targets ek-1 (never Call Bob at index 0).
        store.deferReads = false
        store.scriptedItems = [inserted, sampleRawReminders()[0], sampleRawReminders()[1]]
        session.reopenReminder(token: "r.0")
        store.fireStoreChanged()
        let shifted = core.state.withLock { $0.reminderFeeds.last?.records ?? [] }
        #expect(shifted.map(\.token) == ["r.2", "r.0", "r.1"])
        session.completeReminder(token: "r.0")
        session.completeReminder(token: "r.1")
        #expect(store.completedIDs == ["ek-1", "ek-1", "ek-2"])

        // Tokens reset only on hide.
        session.hide()
        store.deferReads = false
        store.scriptedItems = [inserted]
        session.enterRemindersScope()
        #expect(core.state.withLock { $0.reminderFeeds.last?.records.map(\.token) } == ["r.0"])
    }

    @Test func mutateCompletionChecksGenerationAndSurvivesStoreChangeDuringSave() {
        let core = FakeCore()
        let store = FakeReminderStore()
        store.scriptedItems = sampleRawReminders()
        store.deferMutations = true
        let log = RecordingLogSink()
        let session = makeSession(core: core, store: store, log: log)

        // Leave before mutation finishes: outcome is logged, but state/feeds are not mutated.
        session.enterRemindersScope()
        session.completeReminder(token: "r.0")
        #expect(store.pendingMutationCount == 1)
        session.leaveRemindersScope()
        let feedsAtLeave = core.state.withLock { $0.reminderFeeds.count }
        store.finishNextMutation(with: .notFound)
        #expect(log.count { $0.contains("reminder complete not_found") } == 1)
        #expect(core.state.withLock { $0.reminderFeeds.count } == feedsAtLeave)

        // Store-change notification arriving while save is in flight preserves completed row.
        session.hide()
        session.enterRemindersScope()
        session.completeReminder(token: "r.0")
        store.deferReads = true
        store.fireStoreChanged()
        store.finishNextRead(
            with: .loaded(items: [sampleRawReminders()[1]], listCount: 1, defaultList: "Inbox", truncated: false))
        store.finishNextMutation(with: .ok)
        let after = core.state.withLock { $0.reminderFeeds.last?.records ?? [] }
        #expect(after.map(\.title) == ["Pay rent", "Buy milk"])
        #expect(after.map(\.isCompleted) == [true, false])
    }

    @Test func addReminderAfterHideAndShutdownReleaseStoreCleanly() throws {
        let scratch = Scratch("reminders-release-on-add-shutdown")
        let store = FakeReminderStore()
        store.scriptedItems = sampleRawReminders()
        let harness = DelegateHarness(scratch: scratch)
        harness.services.reminderStore = { _, _ in store }
        let delegate = harness.start()
        let controller = try #require(delegate.controller)

        // Add Reminder hides panel before executor runs add(); completion must release the store.
        controller.show()
        controller.enter(.reminderAdd)
        #expect(store.hasActiveStore)
        controller.session(controller.session, perform: .addReminder(title: "Milk"), row: nil)
        #expect(!controller.isShown)
        #expect(!store.hasActiveStore)

        // Denied request from addReminder when panel is hidden must release the touched store.
        store.status = .notDetermined
        store.deferRequest = true
        delegate.executor?.perform(.addReminder(title: "Blocked"), row: nil, origin: .hotkey)
        #expect(store.hasActiveStore)
        store.finishPendingRequest(.denied)
        #expect(!store.hasActiveStore)

        // Shutdown must release personal session even when panel is already hidden.
        store.status = .authorized
        controller.show()
        controller.enter(.reminders)
        #expect(store.hasActiveStore)
        // Hide presenter state manually or test shutdown while hidden after touching store directly.
        controller.hide(.system)
        #expect(!controller.isShown)
        #expect(!store.hasActiveStore)
        delegate.personalSession?.enterRemindersScope()
        #expect(store.hasActiveStore)
        delegate.shutdown()
        #expect(!store.hasActiveStore)
    }
}
