import FlashCore
import Foundation
import SwiftUI
import Testing

@testable import FlashKit

@Suite("Calendar Notion-Style Craft Upgrades")
@MainActor
struct CalendarCraftTests {
    private static func utcCalendar() -> Calendar {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(secondsFromGMT: 0)!
        cal.firstWeekday = 2
        return cal
    }

    private static func makeEvent(
        key: String,
        startSec: Int64,
        endSec: Int64,
        title: String = "Design Review",
        location: String = "Studio",
        notes: String = "Walk through slides",
        joinURL: String = "https://meet.google.com/abc-defg-hij",
        flags: CalendarEventFlags = []
    ) -> CalendarEventRecord {
        CalendarEventRecord(
            accountID: 1,
            calendarID: 10,
            startSeconds: startSec,
            endSeconds: endSec,
            flags: flags,
            response: .accepted,
            itemKey: key,
            title: title,
            calendarName: "Work",
            colorHex: "#3B82F6",
            location: location,
            notes: notes,
            joinURL: joinURL,
            webURL: "https://calendar.google.com/event",
            startDate: "",
            endDate: ""
        )
    }

    @Test("Meeting service classifier recognizes Meet, Zoom, Teams, Webex, and rejects non-HTTPS")
    func meetingServiceClassification() {
        #expect(CalendarMeetingService.classify(urlString: "https://meet.google.com/abc-defg-hij") == .googleMeet)
        #expect(CalendarMeetingService.classify(urlString: "https://us02web.zoom.us/j/12345") == .zoom)
        #expect(CalendarMeetingService.classify(urlString: "https://teams.microsoft.com/l/meetup") == .teams)
        #expect(CalendarMeetingService.classify(urlString: "https://teams.live.com/meet/999") == .teams)
        #expect(CalendarMeetingService.classify(urlString: "https://acme.webex.com/meet/room") == .webex)
        #expect(CalendarMeetingService.classify(urlString: "https://example.com/call") == .generic)
        #expect(CalendarMeetingService.classify(urlString: "http://meet.google.com/abc-defg-hij") == .generic)
        #expect(CalendarMeetingService.googleMeet.joinButtonTitle == "Join Google Meet")
        #expect(CalendarMeetingService.zoom.joinButtonTitle == "Join Zoom")
    }

    @Test("Ongoing meeting stays visible in menu bar beyond upcoming window until it ends")
    func ongoingMeetingStaysInMenuBar() {
        let now: Int64 = 1_796_120_000
        let ongoing = Self.makeEvent(
            key: "calendar:ongoing", startSec: now - 1500, endSec: now + 900, title: "Deep Sync")
        let ended = Self.makeEvent(key: "calendar:ended", startSec: now - 3600, endSec: now - 60, title: "Old Call")
        let declined = Self.makeEvent(
            key: "calendar:declined",
            startSec: now + 120,
            endSec: now + 1800,
            title: "Skipped",
            flags: [.declined]
        )

        let picked = CalendarMenuBarController.selectUpNextEvent(
            from: [ended, declined, ongoing],
            nowSeconds: now,
            windowSeconds: 600
        )
        #expect(picked?.itemKey == "calendar:ongoing")
        #expect(CalendarMenuBarController.menuBarTitle(for: ongoing, nowSeconds: now) == "Deep Sync · Now")

        let todayList = CalendarMenuBarController.todayTimedEvents(
            [ended, declined, ongoing],
            nowSeconds: now,
            dayEndSeconds: now + 10_000
        )
        #expect(todayList.map(\.itemKey) == ["calendar:ongoing"])
    }

    @Test("15-minute snap, drag intervals, secondary timezone, and Markdown meeting note template")
    func craftMathAndTemplates() {
        let cal = Self.utcCalendar()
        let day = Date(timeIntervalSince1970: 1_796_083_200)  // 2026-12-01 00:00 UTC

        #expect(CalendarCraftHelpers.snappedMinutes(forY: 56 * 9.2, hourHeight: 56) == 555)
        let interval = CalendarCraftHelpers.normalizedDragInterval(anchorMin: 600, currentMin: 540)
        #expect(interval.startMin == 540)
        #expect(interval.endMin == 600)
        #expect(CalendarCraftHelpers.formatMinuteOfDay(555) == "09:15")

        let nyTZ = TimeZone(identifier: "America/New_York")!
        #expect(
            CalendarCraftHelpers.secondaryHourLabel(
                hour: 14,
                referenceDay: day,
                localCalendar: cal,
                secondaryTimeZone: nyTZ
            ) == "09:00"
        )

        let ev = Self.makeEvent(
            key: "calendar:1",
            startSec: 1_796_115_600,
            endSec: 1_796_119_200,
            title: "Q4 Roadmap",
            joinURL: "https://meet.google.com/abc-defg-hij"
        )
        let note = CalendarCraftHelpers.meetingNoteTemplate(for: ev, calendar: cal)
        #expect(note.title == "Q4 Roadmap (2026-12-01)")
        #expect(note.body.contains("# Q4 Roadmap"))
        #expect(note.body.contains("[Join Google Meet](https://meet.google.com/abc-defg-hij)"))
        #expect(note.body.contains("## Agenda"))
        #expect(note.body.contains("## Action Items"))
    }

    @Test("Mini-month, search filter, secondary TZ persistence, keyboard shortcuts, and meeting note callback")
    func windowModelCraftFeatures() {
        let cal = Self.utcCalendar()
        let suiteName = "flash.calendar.craft.test.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let now = Date(timeIntervalSince1970: 1_796_115_600)  // 2026-12-01 09:00 UTC
        var openedNoteKey: String?
        let model = CalendarWindowModel(
            core: FakeCore(),
            calendar: cal,
            defaults: defaults,
            now: { now },
            openMeetingNote: { ev in openedNoteKey = ev.itemKey }
        )
        model.events = [
            Self.makeEvent(key: "calendar:1", startSec: 1_796_115_600, endSec: 1_796_119_200, title: "Design Sync"),
            Self.makeEvent(key: "calendar:2", startSec: 1_796_202_000, endSec: 1_796_205_600, title: "Budget Review"),
        ]

        // Mini-month renders 42 cells and detects event dots.
        #expect(model.miniMonthDays.count == 42)
        #expect(model.hasEvents(on: now) == true)
        let nextDay = cal.date(byAdding: .day, value: 1, to: now)!
        model.selectDay(nextDay)
        #expect(cal.isDate(model.anchorDate, inSameDayAs: nextDay))

        // Search filters live by title.
        model.searchText = "budget"
        #expect(model.filteredEvents.map(\.itemKey) == ["calendar:2"])
        #expect(model.handleKeyPress(.escape, modifiers: []) == true)
        #expect(model.searchText.isEmpty)

        // Cmd+K and `/` focus search.
        #expect(model.handleKeyPress("k", modifiers: .command) == true)
        #expect(model.isSearchFocused == true)
        #expect(model.handleKeyPress(.escape, modifiers: []) == true)
        #expect(model.isSearchFocused == false)

        // Secondary timezone persists in UserDefaults.
        model.secondaryTimeZoneID = "America/New_York"
        #expect(model.secondaryTimeZoneCode == "NYC")
        #expect(defaults.string(forKey: CalendarWindowModel.secondaryTimeZoneDefaultsKey) == "America/New_York")

        // Meeting note callback fires cleanly.
        model.openMeetingNote(for: model.events[0])
        #expect(openedNoteKey == "calendar:1")
    }
}
