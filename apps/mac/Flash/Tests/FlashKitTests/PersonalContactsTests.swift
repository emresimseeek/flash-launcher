import AppKit
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

@MainActor
private final class FakeContactSource: ContactSource {
    let sourceTag = "os"
    var status: PersonalAccess = .authorized
    var nextRequestStatus: PersonalAccess = .authorized
    var scriptedOutcome: ContactReadOutcome = .loaded(records: [], peopleCount: 0, truncated: false)
    var deferReads = false

    private(set) var requestCount = 0
    private(set) var readCount = 0
    private(set) var activeObservers = 0
    private var nextObserverID = 1
    private var observers: [Int: @MainActor () -> Void] = [:]
    private var pendingReads: [@MainActor (ContactReadOutcome) -> Void] = []
    private var pendingRequest: (@MainActor (PersonalAccess) -> Void)?
    var deferRequest = false

    func authorizationStatus() -> PersonalAccess { status }

    func requestAccess(done: @escaping @MainActor (PersonalAccess) -> Void) {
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

    func readContacts(done: @escaping @MainActor (ContactReadOutcome) -> Void) {
        readCount += 1
        if deferReads {
            pendingReads.append(done)
            return
        }
        done(scriptedOutcome)
    }

    func finishNextRead(with outcome: ContactReadOutcome? = nil) {
        guard !pendingReads.isEmpty else { return }
        let completion = pendingReads.removeFirst()
        completion(outcome ?? scriptedOutcome)
    }

    var pendingReadCount: Int { pendingReads.count }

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

private func sampleRecords(_ suffix: String = "a") -> [ContactRecord] {
    [
        ContactRecord(
            token: "0.0",
            name: "Ashley Smith",
            organization: "Acme Corp",
            nickname: "Ash",
            value: "ashley+\(suffix)@acme.com",
            label: "Work",
            valueKind: .email
        ),
        ContactRecord(
            token: "0.1",
            name: "Ashley Smith",
            organization: "Acme Corp",
            nickname: "Ash",
            value: "+90 555 123 45 67",
            label: "Mobile",
            valueKind: .phone
        ),
    ]
}

@MainActor
@Suite struct PersonalContactsTests {
    @Test func theScopeReadsOncePerShowAndSecondEntryFeedsFromCache() {
        let core = FakeCore()
        let source = FakeContactSource()
        let records = sampleRecords()
        source.scriptedOutcome = .loaded(records: records, peopleCount: 1, truncated: false)
        let session = PersonalSession(core: core, contactSource: source, log: RecordingLogSink())

        session.enterContactsScope()
        #expect(source.readCount == 1)
        #expect(source.activeObservers == 1)
        #expect(core.state.withLock { $0.contactFeeds.last } == records)

        session.leaveContactsScope()
        #expect(source.activeObservers == 0)
        #expect(core.state.withLock { $0.contactFeeds.last } == [])

        session.enterContactsScope()
        #expect(source.readCount == 1, "re-entering in the same show reuses the cache")
        #expect(core.state.withLock { $0.contactFeeds.last } == records)
    }

    @Test func hideSendsAnEmptyFeedAndDropsCacheWhileLeaveKeepsCache() {
        let core = FakeCore()
        let source = FakeContactSource()
        let records = sampleRecords()
        source.scriptedOutcome = .loaded(records: records, peopleCount: 1, truncated: false)
        let session = PersonalSession(core: core, contactSource: source, log: RecordingLogSink())

        session.enterContactsScope()
        #expect(source.readCount == 1)

        session.leaveContactsScope()
        #expect(core.state.withLock { $0.contactFeeds.last } == [])
        session.enterContactsScope()
        #expect(source.readCount == 1)

        session.hide()
        #expect(source.activeObservers == 0)
        #expect(core.state.withLock { $0.contactFeeds.last } == [])

        session.enterContactsScope()
        #expect(source.readCount == 2, "hide dropped the cache so the next show reads again")
    }

    @Test func aChangeWhileOpenReadsAgainAndDuringReadQueuesOnceMore() {
        let core = FakeCore()
        let source = FakeContactSource()
        source.deferReads = true
        let session = PersonalSession(core: core, contactSource: source, log: RecordingLogSink())

        session.enterContactsScope()
        #expect(source.readCount == 1)
        #expect(source.pendingReadCount == 1)

        source.fireStoreChanged()
        #expect(source.readCount == 1, "does not start a second read in parallel")

        let first = sampleRecords("v1")
        let second = sampleRecords("v2")
        source.finishNextRead(with: .loaded(records: first, peopleCount: 1, truncated: false))
        #expect(core.state.withLock { $0.contactFeeds.last } == first)
        #expect(source.readCount == 2, "change during read triggers one follow-up read")

        source.finishNextRead(with: .loaded(records: second, peopleCount: 1, truncated: false))
        #expect(core.state.withLock { $0.contactFeeds.last } == second)

        source.fireStoreChanged()
        #expect(source.readCount == 3)
        source.finishNextRead(with: .loaded(records: first, peopleCount: 1, truncated: false))
        #expect(core.state.withLock { $0.contactFeeds.last } == first)
    }

    @Test func noObserverWhileScopeIsClosed() {
        let core = FakeCore()
        let source = FakeContactSource()
        let session = PersonalSession(core: core, contactSource: source, log: RecordingLogSink())

        #expect(source.activeObservers == 0)
        session.enterContactsScope()
        #expect(source.activeObservers == 1)
        session.leaveContactsScope()
        #expect(source.activeObservers == 0)

        source.fireStoreChanged()
        #expect(source.readCount == 1, "closed scope ignores change notifications")
    }

    @Test func notDeterminedAsksThenReadsAndDeniedOrRestrictedReadNothing() {
        let core = FakeCore()
        let source = FakeContactSource()
        let records = sampleRecords()
        source.status = .notDetermined
        source.deferRequest = true
        source.scriptedOutcome = .loaded(records: records, peopleCount: 1, truncated: false)

        let session = PersonalSession(core: core, contactSource: source, log: RecordingLogSink())
        var emptyMessages: [String?] = []
        var deniedCount = 0
        session.onEmptyMessageChanged = { emptyMessages.append($0) }
        session.onContactsDenied = { deniedCount += 1 }

        session.enterContactsScope()
        #expect(source.requestCount == 1)
        #expect(source.readCount == 0)
        #expect(emptyMessages.last == PersonalAccessText.waitingForMacOS)

        source.finishPendingRequest(.authorized)
        #expect(source.readCount == 1)
        #expect(deniedCount == 0)

        source.status = .denied
        session.hide()
        session.enterContactsScope()
        #expect(source.readCount == 1)
        #expect(deniedCount == 1)
        #expect(emptyMessages.last == PersonalAccessText.contactsDeniedStatus)

        source.status = .restricted
        session.hide()
        session.enterContactsScope()
        #expect(source.readCount == 1)
        #expect(deniedCount == 2)
        #expect(emptyMessages.last == PersonalAccessText.contactsDeniedStatus)
    }

    @Test func aReadAfterLeaveFeedsNothingAndCachesNothing() {
        let core = FakeCore()
        let source = FakeContactSource()
        source.deferReads = true
        let session = PersonalSession(core: core, contactSource: source, log: RecordingLogSink())

        session.enterContactsScope()
        #expect(source.pendingReadCount == 1)
        session.leaveContactsScope()

        source.finishNextRead(with: .loaded(records: sampleRecords(), peopleCount: 1, truncated: false))
        #expect(core.state.withLock { $0.contactFeeds.last } == [])

        source.deferReads = false
        source.scriptedOutcome = .loaded(records: [], peopleCount: 0, truncated: false)
        session.enterContactsScope()
        #expect(source.readCount == 2, "abandoned read cached nothing")
    }

    @Test func nameFallbacksEmptyPeopleAndUTF8CharacterBoundaryTruncation() {
        let companyFallback = RawContact(
            fullName: "   ",
            organization: "Acme Lab",
            emails: [RawContactValue(value: "team@acme.example", label: "Work")]
        )
        let valueFallback = RawContact(
            fullName: "",
            organization: "",
            phones: [RawContactValue(value: "+1 555 0100", label: "Mobile")]
        )
        let emptyPerson = RawContact(fullName: "No Values", organization: "Nowhere", emails: [], phones: [])
        let built = ContactFormatterHelper.buildRecords(from: [companyFallback, emptyPerson, valueFallback])
        #expect(built.peopleCount == 2)
        #expect(built.records.count == 2)
        #expect(built.records[0].name == "Acme Lab")
        #expect(built.records[0].token == "0.0")
        #expect(built.records[1].name == "+1 555 0100")
        #expect(built.records[1].token == "1.0")

        let repeated = String(repeating: "\u{011E}\u{1F600}", count: 120)
        let truncated = ContactFormatterHelper.truncateUTF8(repeated, maxBytes: CoreLimits.contactMaxTextBytes)
        #expect(truncated.utf8.count <= CoreLimits.contactMaxTextBytes)
        #expect(!truncated.isEmpty)
        #expect(String(data: Data(truncated.utf8), encoding: .utf8) == truncated)
    }

    @Test func contactsLogNoPersonalText() {
        let core = FakeCore()
        let source = FakeContactSource()
        source.scriptedOutcome = .loaded(
            records: [
                ContactRecord(
                    token: "99.7",
                    name: "SecretPersonName",
                    organization: "SecretOrgTitle",
                    nickname: "SecretNick",
                    value: "secret.person@example.invalid",
                    label: "SecretLabel",
                    valueKind: .email
                )
            ],
            peopleCount: 1,
            truncated: false
        )
        let log = RecordingLogSink()
        let lines = Mutex<[Data]>([])
        let probe = TimingProbe { chunk in lines.withLock { $0.append(chunk) } }
        let session = PersonalSession(core: core, contactSource: source, log: log, probe: probe)

        session.enterContactsScope()
        source.status = .denied
        session.hide()
        session.enterContactsScope()
        probe.flush()

        let probeText = lines.withLock {
            $0.compactMap { String(data: $0, encoding: .utf8) }.joined()
        }
        #expect(probeText.contains("personal access kind=contacts state=authorized"))
        #expect(probeText.contains("contacts read values=1 people=1 source=os"))
        #expect(probeText.contains("personal access kind=contacts state=denied"))
        for secret in [
            "SecretPersonName", "SecretOrgTitle", "SecretNick", "secret.person@example.invalid", "SecretLabel",
            "99.7",
        ] {
            #expect(log.count { $0.contains(secret) } == 0)
            #expect(!probeText.contains(secret))
        }
    }

    @Test func timingModeRecordsCallAndMailLinksAndIsInertWithoutTimingFlag() {
        let recorded = Mutex<[Data]>([])
        let probe = TimingProbe { data in recorded.withLock { $0.append(data) } }
        let inner = FakePerformer()
        let performer = RecordingPerformer(inner: inner, probe: probe, recordAllUrlOpens: false)

        #expect(performer.open(URL(string: "mailto:ada@example.com")!))
        #expect(performer.open(URL(string: "tel:+15551234567")!))
        #expect(performer.open(URL(string: "facetime:+15551234567")!))
        #expect(performer.open(URL(string: "facetime-audio:+15551234567")!))
        #expect(performer.open(URL(string: "flash://settings")!))
        probe.flush()

        let text = recorded.withLock { $0.compactMap { String(data: $0, encoding: .utf8) }.joined() }
        #expect(text.contains("open_url mailto\n"))
        #expect(text.contains("open_url tel\n"))
        #expect(text.contains("open_url facetime\n"))
        #expect(text.contains("open_url facetime-audio\n"))
        #expect(!text.contains("ada@example.com"))
        #expect(!text.contains("15551234567"))
        #expect(inner.urls == [URL(string: "flash://settings")!])

        let withoutTiming = DataPaths.resolve(arguments: [
            "flash", "--personal-fixture", "/tmp/contacts-fixture",
            "--personal-access-override", "denied", "--system-runner", "record",
        ])
        #expect(withoutTiming.switches.personalFixture == nil)
        #expect(withoutTiming.switches.personalAccessOverride == nil)
        #expect(!withoutTiming.switches.recordsSystemCommands)

        let withTiming = DataPaths.resolve(arguments: [
            "flash", "--timing-file", "/tmp/timing.log",
            "--personal-fixture", "/tmp/contacts-fixture",
            "--personal-access-override", "denied", "--system-runner", "record",
        ])
        #expect(withTiming.switches.personalFixture?.path == "/tmp/contacts-fixture")
        #expect(withTiming.switches.personalAccessOverride == .denied)
        #expect(withTiming.switches.recordsSystemCommands)
    }

    @Test func theSheetNamesThePaneAndAppActionsListsContactsRowWhenListed() {
        let panes271 = PaneNames.forVersion(OperatingSystemVersion(majorVersion: 27, minorVersion: 1, patchVersion: 0))
        let panes264 = PaneNames.forVersion(OperatingSystemVersion(majorVersion: 26, minorVersion: 4, patchVersion: 0))
        let panes273 = PaneNames.forVersion(OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0))

        #expect(panes271.contactsName == "Contacts")
        #expect(panes271.contactsURL.absoluteString.hasSuffix("?Privacy_Contacts"))
        #expect(
            PersonalAccessText.contactsDeniedBody(panes: panes271)
                == "Search Contacts needs it. Switch Flash on in System Settings > Privacy & Security > Contacts.")
        #expect(panes264.contactsName == "Privacy & Security settings")
        #expect(panes273.contactsName == "Privacy & Security settings")
        #expect(
            PersonalAccessText.contactsDeniedBody(panes: panes264)
                == "Search Contacts needs it. Allow Flash in Privacy & Security settings.")

        let source = FakeContactSource()
        source.status = .notDetermined
        var listed = [
            CommandEntry(
                itemKey: "commands:contacts.search", title: "Search Contacts",
                iconKey: "contacts.search", accessory: "")
        ]
        var openedURLs: [URL] = []
        let platform = FakePlatform()
        let scheduler = ManualScheduler()
        let model = AppActionsSettingsModel(
            listedCommands: { listed },
            reader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            prompts: nil,
            contactSource: source,
            panes: panes271,
            openURL: { openedURLs.append($0) })

        model.onAppear()
        #expect(model.personalRows.count == 1)
        #expect(model.personalRows[0].id == "contacts")
        #expect(model.personalRows[0].stateText == "Not asked yet")
        #expect(model.personalRows[0].showsAllowButton)

        source.nextRequestStatus = .denied
        model.allowPersonal(id: "contacts")
        #expect(model.personalRows[0].stateText == "Not allowed")
        #expect(!model.personalRows[0].showsAllowButton)
        #expect(
            model.personalRows[0].noteText(panes: panes271)
                == "Switch Flash on in System Settings > Privacy & Security > Contacts")

        model.openContactsSettings()
        #expect(openedURLs == [panes271.contactsURL])

        listed = []
        model.refreshAll()
        #expect(model.personalRows.isEmpty)
    }

    @Test func leaveAndReenterMidEnumerationShowsReadingAndStartsFreshRead() {
        let core = FakeCore()
        let source = FakeContactSource()
        source.deferReads = true
        let session = PersonalSession(core: core, contactSource: source, log: RecordingLogSink())
        var emptyMessages: [String?] = []
        session.onEmptyMessageChanged = { emptyMessages.append($0) }

        session.enterContactsScope()
        #expect(source.readCount == 1)
        #expect(source.pendingReadCount == 1)
        #expect(emptyMessages.last == PersonalAccessText.readingContacts)

        session.leaveContactsScope()
        #expect(source.activeObservers == 0)
        #expect(core.state.withLock { $0.contactFeeds.last } == [])

        session.enterContactsScope()
        #expect(source.readCount == 1, "does not start a parallel read")
        #expect(source.activeObservers == 1)
        #expect(emptyMessages.last == PersonalAccessText.readingContacts)

        let stale = sampleRecords("stale")
        let fresh = sampleRecords("fresh")
        source.finishNextRead(with: .loaded(records: stale, peopleCount: 1, truncated: false))
        #expect(core.state.withLock { $0.contactFeeds.last } == [])
        #expect(source.readCount == 2, "re-entering mid-enumeration starts a fresh read when the old read finishes")
        #expect(source.pendingReadCount == 1)
        #expect(emptyMessages.last == PersonalAccessText.readingContacts)

        source.finishNextRead(with: .loaded(records: fresh, peopleCount: 1, truncated: false))
        #expect(core.state.withLock { $0.contactFeeds.last } == fresh)
        #expect(emptyMessages.last == .some(nil))

        session.leaveContactsScope()
        session.enterContactsScope()
        #expect(source.readCount == 2, "fresh read populated the per-show cache")
        #expect(core.state.withLock { $0.contactFeeds.last } == fresh)
    }

    @Test func truncatedNoticeStaysInContactsHeaderAndNeverReachesModelStatusLine() throws {
        let scratch = Scratch("personal-truncated-header")
        let source = FakeContactSource()
        source.scriptedOutcome = .loaded(records: sampleRecords(), peopleCount: 1, truncated: true)

        let harness = DelegateHarness(scratch: scratch)
        harness.core.state.withLock {
            $0.commands = [
                CommandEntry(
                    itemKey: "commands:contacts.search", title: "Search Contacts",
                    iconKey: "contacts.search", accessory: "")
            ]
        }
        harness.services.contactSource = { _ in source }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.contacts)
        #expect(controller.personal.truncatedMessage == PersonalAccessText.someContactsOmitted)
        #expect(controller.content.header.stringValue == "Contacts \u{00B7} \(PersonalAccessText.someContactsOmitted)")
        #expect(delegate.model.statusLine == nil)
        #expect(controller.statusLine == nil)

        controller.leaveScope()
        #expect(controller.session.scope == .root)
        #expect(controller.personal.truncatedMessage == nil)
        #expect(delegate.model.statusLine == nil)
        #expect(controller.statusLine == nil)
        #expect(controller.session.showsHome)
        #expect(controller.content.content == .list)
    }

    @Test func disablingContactsWhileOnRootClearsSessionCache() throws {
        let scratch = Scratch("personal-disable-on-root")
        let source = FakeContactSource()
        source.scriptedOutcome = .loaded(records: sampleRecords(), peopleCount: 1, truncated: false)

        let contactsCommand = CommandEntry(
            itemKey: "commands:contacts.search", title: "Search Contacts",
            iconKey: "contacts.search", accessory: "")
        let harness = DelegateHarness(scratch: scratch)
        harness.core.state.withLock { $0.commands = [contactsCommand] }
        harness.services.contactSource = { _ in source }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.contacts)
        #expect(source.readCount == 1)

        controller.leaveScope()
        #expect(controller.session.scope == .root)
        controller.enter(.contacts)
        #expect(source.readCount == 1, "cache holds while enabled")

        controller.leaveScope()
        #expect(controller.session.scope == .root)

        harness.core.state.withLock { $0.commands = [] }
        delegate.handle(.settingsChanged(section: "contacts"))
        #expect(harness.core.state.withLock { $0.contactFeeds.last } == [])

        harness.core.state.withLock { $0.commands = [contactsCommand] }
        delegate.handle(.settingsChanged(section: "contacts"))
        controller.enter(.contacts)
        #expect(source.readCount == 2, "disabling [contacts] while on .root cleared the per-show cache")
    }

    @Test func loadingNonEmptyContactsDoesNotFlashNoContactsFoundBeforeBlockDelivery() throws {
        let scratch = Scratch("personal-no-empty-flash")
        let source = FakeContactSource()
        source.deferReads = true

        let harness = DelegateHarness(scratch: scratch)
        harness.services.contactSource = { _ in source }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.contacts)
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == PersonalAccessText.readingContacts)

        source.finishNextRead(with: .loaded(records: sampleRecords(), peopleCount: 1, truncated: false))
        #expect(controller.personal.emptyMessage == nil)
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == PersonalAccessText.readingContacts)

        controller.session.deliver(
            FakeBlock(queryNo: controller.session.latestQueryNo, titles: ["Ashley Smith"]))
        #expect(controller.content.content == .list)

        controller.hide(.escape)
        source.deferReads = false
        source.scriptedOutcome = .loaded(records: [], peopleCount: 0, truncated: false)
        controller.show()
        controller.enter(.contacts)
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == PersonalAccessText.noContactsFound)
    }
}
