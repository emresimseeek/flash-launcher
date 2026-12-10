import AppKit
import Carbon
import CoreServices
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

@MainActor
private final class ScriptedNotesSource: NotesSource {
    let sourceTag = "os"
    var deferReads = false
    var readOutcomes: [NotesReadOutcome] = []
    var defaultFolderOutcome: NotesDefaultFolderOutcome = .loaded(folder: "Notes")
    var showOutcome: NotesActionOutcome = .ok
    var createOutcome: NotesActionOutcome = .ok
    private(set) var readCount = 0
    private(set) var cancelCount = 0
    private(set) var shownIDs: [String] = []
    private(set) var createdTexts: [String] = []
    private var pendingReads: [(onFirstReply: @MainActor () -> Void, done: @MainActor (NotesReadOutcome) -> Void)] = []

    func read(
        onFirstReply: @escaping @MainActor () -> Void,
        done: @escaping @MainActor (NotesReadOutcome) -> Void
    ) {
        readCount += 1
        if deferReads {
            pendingReads.append((onFirstReply, done))
            return
        }
        onFirstReply()
        let next =
            readOutcomes.isEmpty
            ? .loaded(items: [], eventCount: 7, defaultFolder: "Notes") : readOutcomes.removeFirst()
        done(next)
    }

    func finishNextRead(with outcome: NotesReadOutcome) {
        guard !pendingReads.isEmpty else { return }
        let pending = pendingReads.removeFirst()
        pending.onFirstReply()
        pending.done(outcome)
    }

    func defaultFolderName(done: @escaping @MainActor (NotesDefaultFolderOutcome) -> Void) {
        done(defaultFolderOutcome)
    }

    func show(id: String, done: @escaping @MainActor (NotesActionOutcome) -> Void) {
        shownIDs.append(id)
        done(showOutcome)
    }

    func create(text: String, done: @escaping @MainActor (NotesActionOutcome) -> Void) {
        createdTexts.append(text)
        done(createOutcome)
    }

    func cancelRead() {
        cancelCount += 1
    }
}

@MainActor
private final class StubContactSource: ContactSource {
    let sourceTag = "stub"
    var status: PersonalAccess = .authorized
    var records: [ContactRecord] = [
        ContactRecord(token: "c.0", name: "Ada", value: "ada@example.com", valueKind: .email)
    ]
    private(set) var readCount = 0
    private(set) var activeObservers = 0
    private var nextObserverID = 1
    private var observers: [Int: @MainActor () -> Void] = [:]

    func authorizationStatus() -> PersonalAccess { status }
    func requestAccess(done: @escaping @MainActor (PersonalAccess) -> Void) { done(status) }
    func readContacts(done: @escaping @MainActor (ContactReadOutcome) -> Void) {
        readCount += 1
        done(.loaded(records: records, peopleCount: records.count, truncated: false))
    }
    func addChangeObserver(_ handler: @escaping @MainActor () -> Void) -> AnyObject? {
        let id = nextObserverID
        nextObserverID += 1
        observers[id] = handler
        activeObservers += 1
        return id as NSNumber
    }
    func removeChangeObserver(_ token: AnyObject) {
        guard let num = token as? NSNumber, observers.removeValue(forKey: num.intValue) != nil else { return }
        activeObservers -= 1
    }
}

@MainActor
private final class StubReminderStore: ReminderStore {
    let sourceTag = "stub"
    var items: [RawReminder] = [
        RawReminder(id: "rem-1", title: "Buy milk", listName: "Reminders", dueLocalDay: nil, dueLocalMinute: nil)
    ]
    private(set) var readCount = 0
    private(set) var cancelCount = 0
    private(set) var releaseCount = 0
    private(set) var activeObservers = 0
    private var nextObserverID = 1
    private var observers: [Int: @MainActor () -> Void] = [:]

    func authorizationStatus() -> PersonalAccess { .authorized }
    func requestAccess(done: @escaping @MainActor (PersonalAccess) -> Void) { done(.authorized) }
    func readOpen(done: @escaping @MainActor (ReminderReadOutcome) -> Void) {
        readCount += 1
        done(.loaded(items: items, listCount: 1, defaultList: "Reminders", truncated: false))
    }
    func defaultListName(done: @escaping @MainActor (ReminderDefaultListOutcome) -> Void) {
        done(.loaded(name: "Reminders"))
    }
    func complete(id: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) { done(.ok) }
    func reopen(id: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) { done(.ok) }
    func add(title: String, done: @escaping @MainActor (ReminderMutationOutcome) -> Void) { done(.ok) }
    func cancelRead() { cancelCount += 1 }
    func releaseStore() { releaseCount += 1 }
    func addChangeObserver(_ handler: @escaping @MainActor () -> Void) -> AnyObject? {
        let id = nextObserverID
        nextObserverID += 1
        observers[id] = handler
        activeObservers += 1
        return id as NSNumber
    }
    func removeChangeObserver(_ token: AnyObject) {
        guard let num = token as? NSNumber, observers.removeValue(forKey: num.intValue) != nil else { return }
        activeObservers -= 1
    }
}

@MainActor
@Suite struct PersonalNotesTests {
    nonisolated private static let sampleDate1 = Date(timeIntervalSince1970: 1_700_000_000)
    nonisolated private static let sampleDate2 = Date(timeIntervalSince1970: 1_700_100_000)

    private func makeNotesSession(
        core: any CoreClient = FakeCore(),
        source: any NotesSource,
        log: RecordingLogSink = RecordingLogSink(),
        probe: TimingProbe? = nil
    ) -> PersonalSession {
        PersonalSession(
            core: core,
            contactSource: StubContactSource(),
            reminderStore: nil,
            notesSource: source,
            log: log,
            probe: probe)
    }

    private static func notesResponder(
        ids1: [String] = ["id-1", "id-2"],
        names: [String] = ["Alpha", "Beta"],
        dates: [Date] = [sampleDate1, sampleDate2],
        locked: [Bool] = [false, true],
        folders: [String] = ["Notes", "Work"],
        ids2: [String] = ["id-1", "id-2"],
        defaultFolder: String = "Notes"
    ) -> @Sendable (AppleEventRequest) -> AppleEventReply {
        let stepCounter = Mutex(0)
        return { _ in
            let step = stepCounter.withLock { current -> Int in
                let next = current
                current += 1
                return next % 7
            }
            switch step {
            case 0: return AppleEventReply(status: 0, list: ids1.map { .text($0) })
            case 1: return AppleEventReply(status: 0, list: names.map { .text($0) })
            case 2: return AppleEventReply(status: 0, list: dates.map { .date($0) })
            case 3: return AppleEventReply(status: 0, list: locked.map { .boolean($0) })
            case 4: return AppleEventReply(status: 0, list: folders.map { .text($0) })
            case 5: return AppleEventReply(status: 0, list: ids2.map { .text($0) })
            default: return AppleEventReply(status: 0, text: defaultFolder)
            }
        }
    }

    @Test func theReadSendsSevenEventsInOrderOnTheNotesLane() async throws {
        let platform = FakePlatform()
        platform.sendHandler.withLock { $0 = Self.notesResponder() }
        let scheduler = ManualScheduler()
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)
        let source = MacAppleNotesSource(
            channel: channel, scheduler: scheduler, openApplication: { _ in }, notesURLProvider: { nil })

        var gotFirstReply = false
        var outcome: NotesReadOutcome?
        source.read(onFirstReply: { gotFirstReply = true }, done: { outcome = $0 })
        #expect(await eventually { outcome != nil })
        #expect(gotFirstReply)

        let events = platform.recorded.events
        #expect(events.count == 7)
        #expect(events.allSatisfy { $0.queue == .notes && $0.target == .bundle(NotesScripting.bundleID) })
        #expect(
            events.allSatisfy { $0.eventClass == AEEventClass(kAECoreSuite) && $0.eventID == AEEventID(kAEGetData) })

        let expectedSteps: [[SpecifierStep]] = [
            [.everyElement(NotesScripting.noteClass), .property(NotesScripting.idProp)],
            [.everyElement(NotesScripting.noteClass), .property(NotesScripting.nameProp)],
            [.everyElement(NotesScripting.noteClass), .property(NotesScripting.modDateProp)],
            [.everyElement(NotesScripting.noteClass), .property(NotesScripting.lockedProp)],
            [
                .everyElement(NotesScripting.noteClass),
                .property(NotesScripting.containerProp),
                .property(NotesScripting.nameProp),
            ],
            [.everyElement(NotesScripting.noteClass), .property(NotesScripting.idProp)],
            [
                .property(NotesScripting.defaultAccountProp),
                .property(NotesScripting.defaultFolderProp),
                .property(NotesScripting.nameProp),
            ],
        ]
        for (idx, steps) in expectedSteps.enumerated() {
            #expect(events[idx].directObject == .specifier(SpecifierPath(steps: steps)))
        }
        #expect(events[0].expectedReply == .listOf(.text))
        #expect(events[2].expectedReply == .listOf(.date))
        #expect(events[3].expectedReply == .listOf(.boolean))
        #expect(events[6].expectedReply == .text)

        guard case .loaded(let items, let eventCount, let defaultFolder) = outcome else {
            Issue.record("expected .loaded outcome")
            return
        }
        #expect(eventCount == 7)
        #expect(defaultFolder == "Notes")
        #expect(items.count == 2)
        #expect(items[0].id == "id-1" && items[0].title == "Alpha" && items[0].folder == "Notes" && !items[0].isLocked)
        #expect(items[1].id == "id-2" && items[1].title == "Beta" && items[1].folder == "Work" && items[1].isLocked)
        let converted = LocalDay.currentDayAndMinute(now: Self.sampleDate1)
        #expect(items[0].modifiedLocalDay == converted.day && items[0].modifiedLocalMinute == UInt16(converted.minute))
    }

    @Test func notesSendsNeverUseTheSystemQueue() async {
        let platform = FakePlatform()
        let notesEntered = DispatchSemaphore(value: 0)
        let notesGate = DispatchSemaphore(value: 0)
        platform.sendEntered.withLock { $0[NotesScripting.bundleID] = notesEntered }
        platform.sendGate.withLock { $0[NotesScripting.bundleID] = notesGate }

        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let source = MacAppleNotesSource(
            channel: channel, scheduler: ManualScheduler(), openApplication: { _ in }, notesURLProvider: { nil })
        var notesDone = false
        source.show(id: "note-1") { _ in notesDone = true }
        #expect(await eventually { notesEntered.wait(timeout: .now()) == .success })

        var finderOutcome: SendOutcome?
        channel.send(LiveSystemRunner.finderTrash) { finderOutcome = $0 }
        #expect(await eventually { finderOutcome == .sent(AppleEventReply(status: 0)) })
        #expect(!notesDone)

        notesGate.signal()
        #expect(await eventually { notesDone })
    }

    @Test func listRepliesDecodeTextDatesAndBooleansAndRejectWrongKinds() {
        let textList = NSAppleEventDescriptor.list()
        textList.insert(NSAppleEventDescriptor(string: "one"), at: 1)
        textList.insert(NSAppleEventDescriptor(string: "two"), at: 2)
        let decodedTexts = MacAppleEventPlatform.decodeReply(directObject: textList, expected: .listOf(.text))
        #expect(decodedTexts == AppleEventReply(status: 0, list: [.text("one"), .text("two")]))

        let badTextList = NSAppleEventDescriptor.list()
        badTextList.insert(NSAppleEventDescriptor(string: "one"), at: 1)
        badTextList.insert(NSAppleEventDescriptor(int32: 42), at: 2)
        #expect(
            MacAppleEventPlatform.decodeReply(directObject: badTextList, expected: .listOf(.text)).status
                == Int32(errAECoercionFail))

        let dateList = NSAppleEventDescriptor.list()
        dateList.insert(NSAppleEventDescriptor(date: Self.sampleDate1), at: 1)
        let decodedDates = MacAppleEventPlatform.decodeReply(directObject: dateList, expected: .listOf(.date))
        #expect(decodedDates.status == 0 && decodedDates.list?.count == 1)

        let badDateList = NSAppleEventDescriptor.list()
        badDateList.insert(NSAppleEventDescriptor(string: "not-a-date"), at: 1)
        #expect(
            MacAppleEventPlatform.decodeReply(directObject: badDateList, expected: .listOf(.date)).status
                == Int32(errAECoercionFail))

        let boolList = NSAppleEventDescriptor.list()
        boolList.insert(NSAppleEventDescriptor(boolean: true), at: 1)
        boolList.insert(NSAppleEventDescriptor(boolean: false), at: 2)
        let decodedBools = MacAppleEventPlatform.decodeReply(directObject: boolList, expected: .listOf(.boolean))
        #expect(decodedBools == AppleEventReply(status: 0, list: [.boolean(true), .boolean(false)]))

        let badBoolList = NSAppleEventDescriptor.list()
        badBoolList.insert(NSAppleEventDescriptor(int32: 1), at: 1)
        #expect(
            MacAppleEventPlatform.decodeReply(directObject: badBoolList, expected: .listOf(.boolean)).status
                == Int32(errAECoercionFail))

        let emptyList = NSAppleEventDescriptor.list()
        #expect(
            MacAppleEventPlatform.decodeReply(directObject: emptyList, expected: .listOf(.date))
                == AppleEventReply(status: 0, list: []))
    }

    @Test func aMismatchedReadIsReadOnceMoreAndSecondMismatchFeedsNothing() async {
        let platformRetry = FakePlatform()
        let passCounter = Mutex(0)
        platformRetry.sendHandler.withLock {
            $0 = { _ in
                let idx = passCounter.withLock { c -> Int in
                    let cur = c
                    c += 1
                    return cur
                }
                let step = idx % 7
                let attempt = idx / 7
                switch step {
                case 0: return AppleEventReply(status: 0, list: [.text("a")])
                case 1: return AppleEventReply(status: 0, list: [.text("Title A")])
                case 2: return AppleEventReply(status: 0, list: [.date(Self.sampleDate1)])
                case 3: return AppleEventReply(status: 0, list: [.boolean(false)])
                case 4: return AppleEventReply(status: 0, list: [.text("Inbox")])
                case 5: return AppleEventReply(status: 0, list: [.text(attempt == 0 ? "b" : "a")])
                default: return AppleEventReply(status: 0, text: "Notes")
                }
            }
        }
        let sourceRetry = MacAppleNotesSource(
            channel: AppleEventChannel(platform: platformRetry, scheduler: ManualScheduler()),
            scheduler: ManualScheduler(),
            openApplication: { _ in },
            notesURLProvider: { nil })
        var retryOutcome: NotesReadOutcome?
        sourceRetry.read(onFirstReply: {}, done: { retryOutcome = $0 })
        #expect(await eventually { retryOutcome != nil })
        guard case .loaded(let items, let count, _) = retryOutcome else {
            Issue.record("expected second attempt to succeed")
            return
        }
        #expect(count == 14 && items.map(\.id) == ["a"])

        let platformFail = FakePlatform()
        platformFail.sendHandler.withLock {
            $0 = Self.notesResponder(
                ids1: ["a"], names: ["Title"], dates: [Self.sampleDate1], locked: [false], folders: ["F"],
                ids2: ["other"])
        }
        let channelFail = AppleEventChannel(platform: platformFail, scheduler: ManualScheduler())
        let core = FakeCore()
        let session = makeNotesSession(
            core: core,
            source: MacAppleNotesSource(
                channel: channelFail, scheduler: ManualScheduler(), openApplication: { _ in },
                notesURLProvider: { nil }))
        var emptyMessages: [String?] = []
        session.onNotesEmptyMessageChanged = { emptyMessages.append($0) }
        session.enterAppNotesScope()
        #expect(await eventually { emptyMessages.last == PersonalAccessText.notesChanged })
        #expect(platformFail.recorded.events.count == 14)
        #expect(core.state.withLock { $0.appNoteFeeds.isEmpty })
        #expect(!session.notesState.hasRead)
    }

    @Test func theReadPastItsDeadlineSaysNotesDidNotAnswerAndStartsAtFirstReply() async {
        let platform = FakePlatform()
        let firstReplyCounter = Mutex(0)
        let stepGate = DispatchSemaphore(value: 0)
        platform.sendHandler.withLock {
            $0 = { _ in
                let call = firstReplyCounter.withLock { c -> Int in
                    let cur = c
                    c += 1
                    return cur
                }
                if call == 0 {
                    stepGate.wait()
                    return AppleEventReply(status: 0, list: [.text("id-1")])
                }
                stepGate.wait()
                return AppleEventReply(status: 0, list: [.text("Note 1")])
            }
        }
        let scheduler = ManualScheduler()
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)
        let source = MacAppleNotesSource(
            channel: channel, scheduler: scheduler, openApplication: { _ in }, notesURLProvider: { nil })
        let core = FakeCore()
        let session = makeNotesSession(core: core, source: source)
        var messages: [String?] = []
        session.onNotesEmptyMessageChanged = { messages.append($0) }

        session.enterAppNotesScope()
        #expect(messages.last == PersonalAccessText.waitingForMacOS)
        #expect(await eventually { !platform.recorded.events.isEmpty })

        // Waiting on Event 1 must NOT trip notesReadDeadline.
        scheduler.advance(by: MacAppleNotesSource.notesReadDeadline)
        #expect(messages.last == PersonalAccessText.waitingForMacOS)

        // Release Event 1; status turns to "Reading notes…" and the 15 s deadline starts now.
        stepGate.signal()
        #expect(await eventually { messages.last == PersonalAccessText.readingNotes })
        #expect(await eventually { platform.recorded.events.count == 2 })

        scheduler.advance(by: MacAppleNotesSource.notesReadDeadline)
        #expect(messages.last == PersonalAccessText.notesDidNotAnswer)
        #expect(!session.notesState.hasRead)
        #expect(core.state.withLock { $0.appNoteFeeds.isEmpty })

        // Unblock in-flight Event 2; it must not chain Event 3 or cache anything.
        stepGate.signal()
        await Task.yield()
        #expect(platform.recorded.events.count == 2)
        #expect(messages.last == PersonalAccessText.notesDidNotAnswer)
    }

    @Test func firstEventTimeoutBeforeFirstReplySaysOpenListAgain() async {
        let platform = FakePlatform()
        platform.sendHandler.withLock { $0 = { _ in AppleEventReply(status: Int32(errAETimeout)) } }
        let scheduler = ManualScheduler()
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)
        let core = FakeCore()
        let session = makeNotesSession(
            core: core,
            source: MacAppleNotesSource(
                channel: channel, scheduler: scheduler, openApplication: { _ in }, notesURLProvider: { nil }))
        var messages: [String?] = []
        session.onNotesEmptyMessageChanged = { messages.append($0) }
        session.enterAppNotesScope()
        #expect(await eventually { messages.last == PersonalAccessText.notesDidNotAnswerOpenAgain })
        #expect(core.state.withLock { $0.appNoteFeeds.isEmpty })
    }

    @Test func aStoppedNotesStartsHiddenOnEntryAndPageReadNeverStartsNotes() async throws {
        let platform = FakePlatform()
        platform.runningBundles.withLock { $0 = [] }
        platform.sendHandler.withLock { $0 = Self.notesResponder() }
        let scheduler = ManualScheduler()
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)
        let session = makeNotesSession(
            source: MacAppleNotesSource(
                channel: channel, scheduler: scheduler, openApplication: { _ in }, notesURLProvider: { nil }))

        session.enterAppNotesScope()
        #expect(
            await eventually {
                platform.recorded.startedHiddenOptions.contains(
                    FakePlatform.HiddenStartRecord(
                        bundleID: NotesScripting.bundleID, activates: false, hides: true, addsToRecentItems: false))
            })

        // Settings > App Actions onAppear with stopped Notes never calls startHidden.
        let pagePlatform = FakePlatform()
        pagePlatform.runningBundles.withLock { $0 = [] }
        let pageScheduler = ManualScheduler()
        let notesCmds = [
            CommandEntry(
                itemKey: "commands:app_notes.search", title: "Search Apple Notes",
                iconKey: "app_notes.search", accessory: ""),
            CommandEntry(
                itemKey: "commands:app_notes.create", title: "Create Apple Note",
                iconKey: "app_notes.create", accessory: ""),
        ]
        let model = AppActionsSettingsModel(
            listedCommands: { notesCmds },
            reader: ConsentReader(platform: pagePlatform, scheduler: pageScheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: pagePlatform, scheduler: pageScheduler),
            prompts: nil)
        model.onAppear()
        #expect(
            await eventually {
                model.rows.first { $0.id == AutomationTarget.notesID }?.phase == .resolved(.notRunning)
            })
        #expect(pagePlatform.recorded.startedHidden.isEmpty)
        let row = try #require(model.rows.first { $0.id == AutomationTarget.notesID })
        #expect(row.featuresText == "Search Apple Notes, Create Apple Note")
        #expect(row.showsAllowButton)

        // Case -600/-609 right after start reports "Notes did not start".
        for code in [Int32(procNotFound), Int32(connectionInvalid)] {
            let p = FakePlatform()
            p.runningBundles.withLock { $0 = [] }
            p.permissionStatuses.withLock {
                $0[AEEventID(kAEGetData)] = code
                $0[AEEventID(kAECreateElement)] = 0
            }
            let s = ManualScheduler()
            let m = AppActionsSettingsModel(
                listedCommands: { notesCmds },
                reader: ConsentReader(platform: p, scheduler: s, log: RecordingLogSink()),
                channel: AppleEventChannel(platform: p, scheduler: s),
                prompts: nil)
            m.onAppear()
            #expect(await eventually { m.rows.first?.phase == .resolved(.notRunning) })
            m.allow(targetID: AutomationTarget.notesID)
            #expect(await eventually { m.rows.first?.phase == .didNotStart })
            #expect(m.rows.first?.stateText == "Notes did not start")
        }
    }

    @Test func openShowsTheNoteThenBringsNotesForwardAndGoneNoteSaysSo() async throws {
        let platform = FakePlatform()
        let order = Mutex<[String]>([])
        platform.sendHandler.withLock {
            $0 = { req in
                if req.eventClass == NotesScripting.showSuite && req.eventID == NotesScripting.showEventID {
                    order.withLock { $0.append("show") }
                }
                return AppleEventReply(status: 0)
            }
        }
        let notesURL = URL(filePath: "/System/Applications/Notes.app", directoryHint: .isDirectory)
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let source = MacAppleNotesSource(
            channel: channel,
            scheduler: ManualScheduler(),
            openApplication: { url in
                #expect(url == notesURL)
                order.withLock { $0.append("openApplication") }
            },
            notesURLProvider: { notesURL })
        var outcome: NotesActionOutcome?
        source.show(id: "note-abc") { outcome = $0 }
        #expect(await eventually { outcome == .ok })
        #expect(order.withLock { $0 } == ["show", "openApplication"])

        let showReq = try #require(platform.recorded.events.first)
        #expect(showReq.eventClass == NotesScripting.showSuite)
        #expect(showReq.eventID == NotesScripting.showEventID)
        #expect(
            showReq.directObject
                == .specifier(SpecifierPath(steps: [.element(NotesScripting.noteClass, id: "note-abc")])))
        #expect(MacAppleEventPlatform.makeEventDescriptor(for: showReq) != nil)

        // errAENoSuchObject maps to "That note is gone".
        platform.sendHandler.withLock { $0 = { _ in AppleEventReply(status: Int32(errAENoSuchObject)) } }
        let session = makeNotesSession(source: source)
        var finishedStatus: String? = "unset"
        session.onNoteActionFinished = { finishedStatus = $0 }
        session.notesState.tokenToID["n.0"] = "gone-id"
        session.showAppNote(token: "n.0")
        #expect(await eventually { finishedStatus == PersonalAccessText.noteGone })
    }

    @Test func createMakesAtTheDefaultFolderOfTheDefaultAccountAndDropsCache() async throws {
        let rawCreate = MacAppleNotesSource.createRequest(text: "A & B <tag> \"q\"")
        let desc = try #require(MacAppleEventPlatform.makeEventDescriptor(for: rawCreate))
        #expect(desc.eventClass == AEEventClass(kAECoreSuite))
        #expect(desc.eventID == AEEventID(kAECreateElement))
        #expect(
            desc.paramDescriptor(forKeyword: AEKeyword(keyAEObjectClass))?.typeCodeValue == NotesScripting.noteClass)
        let props = try #require(desc.paramDescriptor(forKeyword: AEKeyword(keyAEPropData)))
        #expect(
            props.forKeyword(AEKeyword(NotesScripting.bodyProp))?.stringValue
                == "<div>A &amp; B &lt;tag&gt; &quot;q&quot;</div>")

        let insh = try #require(desc.paramDescriptor(forKeyword: AEKeyword(keyAEInsertHere)))
        let decodedInsh = MacAppleEventPlatform.decodeReply(directObject: insh, expected: .specifier)
        #expect(
            decodedInsh.specifier
                == SpecifierPath(steps: [
                    .property(NotesScripting.defaultAccountProp),
                    .property(NotesScripting.defaultFolderProp),
                ]))

        // Verify live create -> show -> openApplication and cache drop.
        let platform = FakePlatform()
        let createdSpec = SpecifierPath(steps: [.element(NotesScripting.noteClass, id: "new-1")])
        platform.sendHandler.withLock {
            $0 = { req in
                if req.eventID == AEEventID(kAECreateElement) {
                    return AppleEventReply(status: 0, specifier: createdSpec)
                }
                return AppleEventReply(status: 0)
            }
        }
        var activatedCount = 0
        let macSource = MacAppleNotesSource(
            channel: AppleEventChannel(platform: platform, scheduler: ManualScheduler()),
            scheduler: ManualScheduler(),
            openApplication: { _ in activatedCount += 1 },
            notesURLProvider: { URL(filePath: "/System/Applications/Notes.app") })
        var createOutcome: NotesActionOutcome?
        macSource.create(text: "Hello") { createOutcome = $0 }
        #expect(await eventually { createOutcome == .ok })
        #expect(activatedCount == 1)
        #expect(platform.recorded.events.map(\.eventID) == [AEEventID(kAECreateElement), NotesScripting.showEventID])
        #expect(platform.recorded.events[1].directObject == .specifier(createdSpec))

        // Session cache drop + create failure status wording.
        let scripted = ScriptedNotesSource()
        scripted.readOutcomes = [
            .loaded(
                items: [RawAppNote(id: "id-1", title: "Old", folder: "Inbox")], eventCount: 7, defaultFolder: "Inbox"),
            .loaded(
                items: [RawAppNote(id: "id-2", title: "New", folder: "Inbox")], eventCount: 7, defaultFolder: "Inbox"),
        ]
        let core = FakeCore()
        let session = makeNotesSession(core: core, source: scripted)
        session.enterAppNotesScope()
        #expect(scripted.readCount == 1)
        session.leaveAppNotesScope()
        session.createAppNote(text: "New")
        session.enterAppNotesScope()
        #expect(scripted.readCount == 2)

        scripted.createOutcome = .failed(errorCode: -50)
        var statusLine: String?
        session.onNoteActionFinished = { statusLine = $0 }
        session.createAppNote(text: "Bad")
        #expect(statusLine == PersonalAccessText.createNoteError(-50))
    }

    @Test func theBodyEscapesHTML() {
        #expect(NotesBody.html(for: "") == "<div></div>")
        #expect(NotesBody.html(for: "plain text") == "<div>plain text</div>")
        #expect(NotesBody.html(for: "A & B <tag> \"quote\"") == "<div>A &amp; B &lt;tag&gt; &quot;quote&quot;</div>")
        #expect(
            NotesBody.html(for: "Line 1 & <one>\nLine 2 \"two\"\r\n\r\nLine 4\rLine 5")
                == "<div>Line 1 &amp; &lt;one&gt;</div><div>Line 2 &quot;two&quot;</div><div><br></div><div>Line 4</div><div>Line 5</div>"
        )
    }

    @Test func refusedSendOpensTheAutomationSheetAndLifecycleGuardsHold() throws {
        let scratch = Scratch("notes-denied-lifecycle")
        let source = ScriptedNotesSource()
        source.deferReads = true
        let harness = DelegateHarness(scratch: scratch)
        harness.services.notesSource = { _, _, _ in source }
        harness.core.state.withLock {
            $0.commands = [
                CommandEntry(
                    itemKey: "commands:app_notes.search", title: "Search Apple Notes",
                    iconKey: "app_notes.search", accessory: ""),
                CommandEntry(
                    itemKey: "commands:app_notes.create", title: "Create Apple Note",
                    iconKey: "app_notes.create", accessory: ""),
            ]
        }
        let delegate = harness.start()
        defer { delegate.shutdown() }
        let controller = try #require(delegate.controller)

        // Generation guard drops late read after leave.
        controller.show()
        controller.enter(.appNotes)
        #expect(source.readCount == 1)
        controller.leaveScope()
        #expect(source.cancelCount == 1)
        source.finishNextRead(
            with: .loaded(
                items: [RawAppNote(id: "late", title: "Late", folder: "F")], eventCount: 7, defaultFolder: "F"))
        #expect(harness.core.state.withLock { $0.appNoteFeeds.last?.records.isEmpty } == true)

        // Denied read sets status and opens Automation denied sheet without looping.
        controller.enter(.appNotes)
        source.finishNextRead(with: .denied)
        #expect(delegate.automationDenied?.model?.title == "Flash may not control Notes")
        #expect(delegate.automationDenied?.model?.bodyText.contains("Search Apple Notes needs it.") == true)
        #expect(controller.personal.emptyMessage == PersonalAccessText.notesDeniedStatus(panes: PaneNames.current))

        // Cached read feeds once per show; disabling [app_notes] from .root clears cache.
        source.deferReads = false
        source.readOutcomes = [
            .loaded(
                items: [RawAppNote(id: "n1", title: "Keep", folder: "Inbox")], eventCount: 7, defaultFolder: "Inbox"),
            .loaded(
                items: [RawAppNote(id: "n2", title: "Fresh", folder: "Inbox")], eventCount: 7, defaultFolder: "Inbox"),
        ]
        controller.enter(.appNotes)
        #expect(source.readCount == 3)
        controller.leaveScope()
        controller.enter(.appNotes)
        #expect(source.readCount == 3)
        controller.leaveScope()
        harness.core.state.withLock { $0.commands = [] }
        delegate.handle(.settingsChanged(section: "app_notes"))
        controller.enter(.appNotes)
        #expect(source.readCount == 4)

        // Panel hides before showAppNote and clears cache.
        let freshToken = try #require(harness.core.state.withLock { $0.appNoteFeeds.last?.records.first?.token })
        #expect(freshToken == "n.0")
        controller.session(controller.session, perform: .showAppNote(token: freshToken), row: nil)
        #expect(!controller.isShown)
        #expect(source.shownIDs == ["n2"])
        #expect(harness.core.state.withLock { $0.appNoteFeeds.last?.records.isEmpty } == true)
    }

    @Test func notesLogNoPersonalTextSettingsAndSymbolsHold() throws {
        let log = RecordingLogSink()
        let lines = Mutex<[Data]>([])
        let probe = TimingProbe { chunk in lines.withLock { $0.append(chunk) } }
        let source = ScriptedNotesSource()
        source.readOutcomes = [
            .loaded(
                items: [RawAppNote(id: "SecretNoteID-99", title: "SecretNoteTitle", folder: "SecretFolder")],
                eventCount: 7, defaultFolder: "SecretDefaultFolder")
        ]
        let session = makeNotesSession(source: source, log: log, probe: probe)
        session.enterAppNotesScope()
        session.showAppNote(token: "n.0")
        session.createAppNote(text: "SecretNewNote")
        probe.flush()

        let probeText = lines.withLock { $0.compactMap { String(data: $0, encoding: .utf8) }.joined() }
        #expect(probeText.contains("app_notes read notes=1 events=7 source=os"))
        #expect(probeText.contains("app_note show ok"))
        #expect(probeText.contains("app_note create ok"))
        for secret in ["SecretNoteID-99", "SecretNoteTitle", "SecretFolder", "SecretDefaultFolder", "SecretNewNote"] {
            #expect(log.count { $0.contains(secret) } == 0)
            #expect(!probeText.contains(secret))
        }

        let fakeCore = FakeCore()
        let intModel = IntegrationsSettingsModel(core: fakeCore)
        intModel.setAppNotesEnabled(true)
        #expect(intModel.appNotesEnabled)
        #expect(fakeCore.state.withLock { $0.settings["app_notes.enabled"] } == "true")

        for name in ["note.text", "lock", "square.and.pencil"] {
            #expect(NSImage(systemSymbolName: name, accessibilityDescription: nil) != nil)
        }
        #expect(kindLabel(for: ResultRow.appNoteKind) == "Note")
        #expect(StoreMarketplaceModel.symbolName(for: "storeicon:native.apple_notes") == "note.text")
    }

    @Test func fixtureNotesSourceReadsOpensCreatesAndRespectsOverride() async throws {
        let scratch = Scratch("notes-fixture-test")
        let fixtureJSON = """
            {
              "defaultFolder": "Inbox",
              "items": [
                { "id": "fx-1", "title": "First Note", "folder": "Work", "modifiedDayOffset": 0, "modifiedMinute": 600, "locked": true }
              ]
            }
            """
        try fixtureJSON.write(
            to: scratch.url.appending(path: "notes.json", directoryHint: .notDirectory),
            atomically: true, encoding: .utf8)
        let lines = Mutex<[Data]>([])
        let probe = TimingProbe { chunk in lines.withLock { $0.append(chunk) } }

        let fixture = FixtureNotesSource(
            fixtureDirectory: scratch.url, automationOverride: nil, probe: probe)
        var readResult: NotesReadOutcome?
        fixture.read(onFirstReply: {}, done: { readResult = $0 })
        #expect(await eventually { readResult != nil })
        guard case .loaded(let items, _, let folder) = readResult else {
            Issue.record("expected fixture .loaded")
            return
        }
        #expect(folder == "Inbox" && items.count == 1 && items[0].isLocked)

        var showOut: NotesActionOutcome?
        fixture.show(id: "fx-1") { showOut = $0 }
        #expect(await eventually { showOut == .ok })

        var createOut: NotesActionOutcome?
        fixture.create(text: "Second Note") { createOut = $0 }
        #expect(await eventually { createOut == .ok })
        probe.flush()

        let recorded = lines.withLock { $0.compactMap { String(data: $0, encoding: .utf8) }.joined() }
        #expect(recorded.contains("app_note show recorded"))
        #expect(recorded.contains("app_note create recorded"))

        let deniedFixture = FixtureNotesSource(
            fixtureDirectory: scratch.url, automationOverride: .denied, probe: nil)
        var deniedOut: NotesReadOutcome?
        deniedFixture.read(onFirstReply: {}, done: { deniedOut = $0 })
        #expect(await eventually { deniedOut == .denied })
    }

    nonisolated private static func makeDescriptorList(
        _ items: [NSAppleEventDescriptor]
    ) -> NSAppleEventDescriptor {
        let list = NSAppleEventDescriptor.list()
        for (idx, item) in items.enumerated() {
            list.insert(item, at: idx + 1)
        }
        return list
    }

    nonisolated private static func makeAnswerEvent(
        directObject: NSAppleEventDescriptor?, errorNumber: Int32? = nil
    ) -> NSAppleEventDescriptor {
        let event = NSAppleEventDescriptor.appleEvent(
            withEventClass: AEEventClass(kCoreEventClass),
            eventID: AEEventID(kAEAnswer),
            targetDescriptor: nil,
            returnID: AEReturnID(kAutoGenerateReturnID),
            transactionID: AETransactionID(kAnyTransactionID))
        if let directObject {
            event.setParam(directObject, forKeyword: AEKeyword(keyDirectObject))
        }
        if let errorNumber {
            event.setParam(NSAppleEventDescriptor(int32: errorNumber), forKeyword: AEKeyword(keyErrorNumber))
        }
        return event
    }

    @Test func missingValuesInNoteListsReadCleanlyAndDisplayUntitledNote() async throws {
        let replyStep = Mutex(0)
        let platform = FakePlatform()
        platform.sendHandler.withLock {
            $0 = { req in
                let idx = replyStep.withLock { cur -> Int in
                    defer { cur += 1 }
                    return cur
                }
                let missing = NSAppleEventDescriptor(typeCode: OSType(cMissingValue))
                let null = NSAppleEventDescriptor.null()
                let idsList = Self.makeDescriptorList([
                    NSAppleEventDescriptor(string: "n-miss"),
                    NSAppleEventDescriptor(string: "n-null"),
                ])
                let pair = Self.makeDescriptorList([missing, null])
                let direct: NSAppleEventDescriptor =
                    switch idx % 7 {
                    case 0, 5: idsList
                    case 1, 2, 3, 4: pair
                    default: missing
                    }
                return MacAppleEventPlatform.decodeReplyEvent(
                    Self.makeAnswerEvent(directObject: direct), expected: req.expectedReply)
            }
        }
        let source = MacAppleNotesSource(
            channel: AppleEventChannel(platform: platform, scheduler: ManualScheduler()),
            scheduler: ManualScheduler(),
            openApplication: { _ in },
            notesURLProvider: { nil })
        var readOutcome: NotesReadOutcome?
        source.read(onFirstReply: {}, done: { readOutcome = $0 })
        #expect(await eventually { readOutcome != nil })
        guard case .loaded(let items, _, let defaultFolder) = readOutcome else {
            Issue.record("expected .loaded for cMissingValue/typeNull lists")
            return
        }
        #expect(defaultFolder == "")
        #expect(
            items == [
                RawAppNote(id: "n-miss", title: "", folder: "", modifiedAt: nil, isLocked: false),
                RawAppNote(id: "n-null", title: "", folder: "", modifiedAt: nil, isLocked: false),
            ])

        let scratch = Scratch("notes-missing-untitled")
        let box = SessionBox()
        let core = try Core(
            dataDirectory: scratch.url.appending(path: "data"),
            features: [.appNotes, .appNoteCreate]
        ) { event in
            if case .results(let block) = event {
                box.session?.deliver(CoreRowBlock(block))
            } else if case .resultsStale = event {
                box.staleEvents += 1
                box.session?.resultsStale(visible: true)
            }
        }
        try core.setSetting("app_notes.enabled", "true")
        let searchSession = SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
        box.session = searchSession
        searchSession.enter(.appNotes)
        let session = makeNotesSession(core: core, source: source)
        session.enterAppNotesScope()
        #expect(await eventually { session.notesState.hasRead })
        #expect(await eventually { searchSession.rowCount == 2 })
        let row0 = try #require(searchSession.block?.row(at: 0))
        #expect(row0.title == "Untitled Note" && row0.subtitle == "" && row0.iconKey == "app_notes.note")
    }

    @Test func missingIDsAndKeyErrorNumberFailNotesReadAndShow() async {
        let badIDs = Self.makeDescriptorList([NSAppleEventDescriptor(typeCode: OSType(cMissingValue))])
        #expect(
            MacAppleEventPlatform.decodeReplyEvent(
                Self.makeAnswerEvent(directObject: badIDs), expected: .listOf(.text))
                == AppleEventReply(status: 0, list: [.missing]))

        let strictPlatform = FakePlatform()
        strictPlatform.sendHandler.withLock {
            $0 = { req in
                let missingIDs = Self.makeDescriptorList([NSAppleEventDescriptor(typeCode: OSType(cMissingValue))])
                return MacAppleEventPlatform.decodeReplyEvent(
                    Self.makeAnswerEvent(directObject: missingIDs), expected: req.expectedReply)
            }
        }
        let failSource = MacAppleNotesSource(
            channel: AppleEventChannel(platform: strictPlatform, scheduler: ManualScheduler()),
            scheduler: ManualScheduler(),
            openApplication: { _ in },
            notesURLProvider: { nil })
        var badOutcome: NotesReadOutcome?
        failSource.read(onFirstReply: {}, done: { badOutcome = $0 })
        #expect(await eventually { badOutcome == .failed(errorCode: Int(errAECoercionFail)) })

        let errPlatform = FakePlatform()
        errPlatform.sendHandler.withLock {
            $0 = { req in
                MacAppleEventPlatform.decodeReplyEvent(
                    Self.makeAnswerEvent(directObject: nil, errorNumber: Int32(errAENoSuchObject)),
                    expected: req.expectedReply)
            }
        }
        let errSource = MacAppleNotesSource(
            channel: AppleEventChannel(platform: errPlatform, scheduler: ManualScheduler()),
            scheduler: ManualScheduler(),
            openApplication: { _ in },
            notesURLProvider: { nil })
        var showOutcome: NotesActionOutcome?
        errSource.show(id: "missing-id") { showOutcome = $0 }
        #expect(await eventually { showOutcome == .notFound })
    }

    @Test func hideContactsAndRemindersLeaveAppNotesOpenAndViceVersa() {
        let contacts = StubContactSource()
        let reminders = StubReminderStore()
        let notes = ScriptedNotesSource()
        notes.deferReads = true
        let core = FakeCore()
        let session = PersonalSession(
            core: core, contactSource: contacts, reminderStore: reminders, notesSource: notes,
            log: RecordingLogSink())

        session.enterAppNotesScope()
        #expect(notes.readCount == 1)
        session.hideContacts()
        session.hideReminders()
        #expect(notes.cancelCount == 0 && session.notesState.isScopeOpen)
        notes.finishNextRead(
            with: .loaded(
                items: [RawAppNote(id: "n1", title: "Keep Open", folder: "Inbox")], eventCount: 7,
                defaultFolder: "Inbox"))
        #expect(session.notesState.hasRead)
        #expect(core.state.withLock { $0.appNoteFeeds.last?.records.map(\.title) } == ["Keep Open"])

        session.hideContacts()
        session.hideReminders()
        #expect(session.notesState.hasRead && session.notesState.cachedItems?.count == 1)
        session.leaveAppNotesScope()
        session.enterAppNotesScope()
        #expect(notes.readCount == 1)

        let cancelBefore = reminders.cancelCount
        let releaseBefore = reminders.releaseCount
        session.enterContactsScope()
        session.enterRemindersScope()
        #expect(contacts.readCount == 1 && contacts.activeObservers == 1)
        #expect(reminders.readCount == 1 && reminders.activeObservers == 1 && reminders.releaseCount == releaseBefore)
        session.hideNotes()
        #expect(!session.notesState.hasRead)
        #expect(contacts.activeObservers == 1)
        #expect(
            reminders.cancelCount == cancelBefore && reminders.releaseCount == releaseBefore
                && reminders.activeObservers == 1)
        session.leaveContactsScope()
        session.enterContactsScope()
        #expect(contacts.readCount == 1)
        session.leaveRemindersScope()
        session.enterRemindersScope()
        #expect(reminders.readCount == 1)
    }

    @Test func disablingRemindersViaAppDelegateKeepsAppNotesCache() throws {
        let scratch = Scratch("notes-per-scope-disable")
        let harnessNotes = ScriptedNotesSource()
        harnessNotes.readOutcomes = [
            .loaded(
                items: [RawAppNote(id: "n-keep", title: "Stay", folder: "Inbox")],
                eventCount: 7, defaultFolder: "Inbox")
        ]
        let harness = DelegateHarness(scratch: scratch)
        harness.services.notesSource = { _, _, _ in harnessNotes }
        harness.core.state.withLock {
            $0.commands = [
                CommandEntry(
                    itemKey: "commands:app_notes.search", title: "Search Apple Notes",
                    iconKey: "app_notes.search", accessory: "")
            ]
        }
        let delegate = harness.start()
        defer { delegate.shutdown() }
        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.appNotes)
        #expect(harnessNotes.readCount == 1)
        delegate.handle(.settingsChanged(section: "reminders"))
        #expect(harnessNotes.cancelCount == 0)
        #expect(delegate.personalSession?.notesState.hasRead == true)
        controller.leaveScope()
        controller.enter(.appNotes)
        #expect(harnessNotes.readCount == 1)
    }
}
