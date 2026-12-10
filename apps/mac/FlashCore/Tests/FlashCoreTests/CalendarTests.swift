import Foundation
import Testing

@testable import FlashCore
@testable import FlashTestSupport

private final class CalendarTestHostServices: CoreHostServices, @unchecked Sendable {
    private let lock = NSLock()
    var secrets: [String: Data] = [:]

    func readSecret(key: String) throws(HostError) -> Data? {
        lock.lock()
        defer { lock.unlock() }
        return secrets[key]
    }

    func writeSecret(key: String, value: Data) throws(HostError) {
        lock.lock()
        defer { lock.unlock() }
        secrets[key] = value
    }

    func deleteSecret(key: String) throws(HostError) {
        lock.lock()
        defer { lock.unlock() }
        secrets.removeValue(forKey: key)
    }

    func readProxySettings() throws(HostError) -> String {
        throw HostError(status: .notFound, osStatus: 0)
    }
}

private func writeCalendarFixture(at root: URL) throws {
    let icloud = root.appendingPathComponent("icloud", isDirectory: true)
    try FileManager.default.createDirectory(at: icloud, withIntermediateDirectories: true)
    try """
    <d:multistatus xmlns:d="DAV:"><d:response><d:propstat><d:prop>
      <d:current-user-principal><d:href>/7/principal/</d:href></d:current-user-principal>
    </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>
    """.write(to: icloud.appendingPathComponent("principal.xml"), atomically: true, encoding: .utf8)
    try """
    <d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
      <d:response><d:propstat><d:prop>
        <c:calendar-home-set><d:href>https://caldav.icloud.com/7/calendars/</d:href></c:calendar-home-set>
      </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
    </d:multistatus>
    """.write(to: icloud.appendingPathComponent("home.xml"), atomically: true, encoding: .utf8)
    try """
    <d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"
      xmlns:cs="http://calendarserver.org/ns/" xmlns:a="http://apple.com/ns/ical/">
      <d:response>
        <d:href>/7/calendars/work/</d:href>
        <d:propstat><d:prop>
          <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
          <d:displayname>Work</d:displayname>
          <a:calendar-color>#10B981FF</a:calendar-color>
          <cs:getctag>ctag-swift-1</cs:getctag>
          <c:supported-calendar-component-set><c:comp name="VEVENT"/></c:supported-calendar-component-set>
        </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
      </d:response>
    </d:multistatus>
    """.write(to: icloud.appendingPathComponent("calendars.xml"), atomically: true, encoding: .utf8)
    try """
    <d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
      <d:response>
        <d:href>/7/calendars/work/sync.ics</d:href>
        <d:propstat><d:prop>
          <d:getetag>"etag-swift-1"</d:getetag>
          <c:calendar-data>BEGIN:VCALENDAR
    VERSION:2.0
    BEGIN:VEVENT
    UID:swift-standup
    DTSTART:20261201T100500Z
    DTEND:20261201T103000Z
    SUMMARY:Swift Standup
    LOCATION:https://zoom.us/j/555666777
    END:VEVENT
    END:VCALENDAR</c:calendar-data>
        </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
      </d:response>
    </d:multistatus>
    """.write(to: icloud.appendingPathComponent("report.xml"), atomically: true, encoding: .utf8)
}

@Suite("Calendar bridge")
struct CalendarTests {
    @Test("calendar calls throw notFound without feature flag while panelShown succeeds")
    func calendarOffRefused() throws {
        let scratch = Scratch("calendar-off")
        let core = try Core(dataDirectory: scratch.url) { _ in }
        try core.panelShown()
        do {
            _ = try core.calendarAccounts()
            Issue.record("expected notFound without .calendar feature")
        } catch {
            #expect(error.kind == .notFound)
        }
    }

    @Test("offline fixture syncs accounts, calendars, events, home Up Next, and My Schedule scope")
    func calendarOfflineEndToEnd() async throws {
        let scratch = Scratch("calendar-e2e")
        let fixtureDir = scratch.url.appendingPathComponent("fixtures", isDirectory: true)
        let dataDir = scratch.url.appendingPathComponent("data", isDirectory: true)
        try FileManager.default.createDirectory(at: dataDir, withIntermediateDirectories: true)
        try writeCalendarFixture(at: fixtureDir)

        let events = EventLog()
        let host = CalendarTestHostServices()
        let core = try Core(
            dataDirectory: dataDir,
            features: [.calendar],
            hostServices: host
        ) { events.record($0) }

        try core.testSetClock(unixMs: 1_796_119_200_000)
        try core.setLocale(timeZone: "UTC", hourCycle: .twentyFour)
        try core.setSetting("calendar.enabled", "true")
        try core.testSetCalendarSource(fixtureDir.path(percentEncoded: false))

        try core.calendarAccountAdd(provider: .icloud, user: "ada@icloud.test", password: "app-pw-value")

        let synced = try await waitUntil {
            (try? core.calendarEvents().count) == 1
        }
        #expect(synced)

        let accounts = try core.calendarAccounts()
        #expect(accounts.count == 1)
        #expect(accounts[0].provider == .icloud)
        #expect(accounts[0].state == .connected)
        #expect(accounts[0].address == "ada@icloud.test")

        let calendars = try core.calendarList(accountID: accounts[0].accountID)
        #expect(calendars.count == 1)
        #expect(calendars[0].name == "Work")
        #expect(calendars[0].colorHex == "#10B981")
        #expect(calendars[0].isShown)
        #expect(calendars[0].isWritable)
        #expect(calendars[0].isDefault)

        let evs = try core.calendarEvents()
        #expect(evs.count == 1)
        #expect(evs[0].title == "Swift Standup")
        #expect(evs[0].joinURL == "https://zoom.us/j/555666777")

        try core.calendarEventAction(itemKey: "", op: "create")
        let (pageInfo, payload) = try core.pageGet(plugin: "native.calendar", pageNo: 1)
        #expect(pageInfo.kind == .form)
        if case .form(let records) = payload {
            #expect(!records.isEmpty)
        } else {
            Issue.record("expected native calendar form payload")
        }
        let closedTop = try core.pageClose(plugin: "native.calendar", pageNo: 1)
        #expect(closedTop == 0)

        #expect(RowActionKind.calendarEditEvent.rawValue == 64)
        #expect(RowActionKind.calendarEditAll.rawValue == 65)
        #expect(RowActionKind.calendarDeleteEvent.rawValue == 66)
        #expect(RowActionKind.calendarDeleteAll.rawValue == 67)
        #expect(RowActionKind.calendarRespondAccept.rawValue == 68)
        #expect(RowActionKind.calendarRespondTentative.rawValue == 69)
        #expect(RowActionKind.calendarRespondDecline.rawValue == 70)

        let (_, sections) = try core.home()
        #expect(sections.upcoming == 1)
        #expect(sections.upcomingValidSeconds == 300)

        let q = try core.search("", scope: .calendar)
        let block = try await events.block(q)
        #expect(block.count == 1)
        let row = try block.record(at: 0)
        #expect(row.title == "Swift Standup")
        let action = try core.activate(queryNo: q, blockNo: block.blockNo, row: 0, pick: .primary)
        #expect(action == .openURL("https://zoom.us/j/555666777"))

        try core.calendarSet(accountID: accounts[0].accountID, calendarID: calendars[0].calendarID, flags: [])
        let hidden = try await waitUntil {
            (try? core.calendarEvents().isEmpty) == true
        }
        #expect(hidden)

        try core.calendarRefresh()
        try core.panelShown()
        try core.calendarAccountRemove(accountID: accounts[0].accountID)
    }

    @Test("CalendarEventRecord permissions cover 1-on-1 invitations and guestsCanModify")
    func eventRecordInvitationPermissions() {
        let oneOnOne = CalendarEventRecord(
            accountID: 1,
            calendarID: 10,
            startSeconds: 100,
            endSeconds: 200,
            flags: [.invitation],
            response: .needsAction,
            itemKey: "calendar:1111111111111111",
            title: "1-on-1",
            calendarName: "Work"
        )
        #expect(oneOnOne.isInvitation)
        #expect(!oneOnOne.hasAttendees)
        #expect(oneOnOne.canRespond)
        #expect(!oneOnOne.canEdit)
        #expect(!oneOnOne.canDelete)
        #expect(!oneOnOne.deleteRequiresConfirmation)

        let guestMod = CalendarEventRecord(
            accountID: 1,
            calendarID: 10,
            startSeconds: 100,
            endSeconds: 200,
            flags: [.invitation, .guestCanModify],
            response: .accepted,
            itemKey: "calendar:2222222222222222",
            title: "Editable Invite",
            calendarName: "Work"
        )
        #expect(guestMod.isInvitation)
        #expect(guestMod.guestCanModify)
        #expect(guestMod.canEdit)
        #expect(guestMod.canRespond)
        #expect(!guestMod.canDelete)

        let personal = CalendarEventRecord(
            accountID: 1,
            calendarID: 10,
            startSeconds: 100,
            endSeconds: 200,
            flags: [],
            response: .accepted,
            itemKey: "calendar:3333333333333333",
            title: "Focus Block",
            calendarName: "Home"
        )
        #expect(!personal.isInvitation)
        #expect(personal.canEdit)
        #expect(personal.canDelete)
        #expect(!personal.deleteRequiresConfirmation)
        #expect(!personal.canRespond)
    }
}
