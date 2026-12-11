import AppKit
@preconcurrency import EventKit
import FlashCore
import Foundation

/// Native macOS EventKit reader bridging Calendar.app accounts (Google, iCloud, Exchange, local)
/// directly into Flash's Calendar window and Settings without requiring external OAuth setup.
/// Opt-in only: never calls EventKit unless the user explicitly connects Apple Calendar.
@MainActor
public final class AppleCalendarStore {
    public static let shared = AppleCalendarStore()

    public static let enabledDefaultsKey = "flash.calendar.apple_enabled"
    public static let hiddenCalendarsDefaultsKey = "flash.calendar.apple_hidden_ids"
    public static let syntheticAccountID: UInt64 = 9_000_000_001
    private static let syntheticCalendarBaseID: UInt64 = 9_000_000_100
    private static let pastWindowDays: Int = -30
    private static let futureWindowDays: Int = 60

    public struct Snapshot: Sendable {
        public let account: CalendarAccountRecord
        public let calendars: [CalendarRecord]
        public let events: [CalendarEventRecord]
        public let calendarIDToIdentifier: [UInt64: String]
    }

    private let defaults: UserDefaults
    private var eventStore: EKEventStore?

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    public var isEnabled: Bool {
        defaults.bool(forKey: Self.enabledDefaultsKey)
    }

    public var authorizationStatus: EKAuthorizationStatus {
        EKEventStore.authorizationStatus(for: .event)
    }

    public var isAuthorized: Bool {
        authorizationStatus == .fullAccess
    }

    /// Requests macOS Calendar full access and enables Apple Calendar sync on grant.
    public func connect() async -> Result<Void, Error> {
        let store = ensureStore()
        do {
            let granted = try await store.requestFullAccessToEvents()
            if granted {
                defaults.set(true, forKey: Self.enabledDefaultsKey)
                return .success(())
            }
            return .failure(
                NSError(
                    domain: "FlashAppleCalendar",
                    code: 1,
                    userInfo: [
                        NSLocalizedDescriptionKey:
                            "Calendar access was denied. Allow Flash in System Settings > Privacy & Security > Calendars."
                    ]
                ))
        } catch {
            return .failure(error)
        }
    }

    /// Disconnects Apple Calendar from Flash (does not alter macOS system calendars).
    public func disconnect() {
        defaults.set(false, forKey: Self.enabledDefaultsKey)
    }

    /// Persists show/hide state for one Apple Calendar source by its EventKit identifier.
    public func setCalendarShown(identifier: String, shown: Bool) {
        var hidden = Set(defaults.stringArray(forKey: Self.hiddenCalendarsDefaultsKey) ?? [])
        if shown {
            hidden.remove(identifier)
        } else {
            hidden.insert(identifier)
        }
        defaults.set(Array(hidden), forKey: Self.hiddenCalendarsDefaultsKey)
    }

    /// Loads current macOS EventKit calendars and events across `[-30d, +60d]`, or `nil` when disabled.
    public func loadSnapshot(now: Date = Date(), calendar: Calendar = .autoupdatingCurrent) -> Snapshot? {
        guard isEnabled, isAuthorized else { return nil }
        let store = ensureStore()
        let ekCalendars = store.calendars(for: .event).sorted {
            $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending
        }
        let hiddenIdentifiers = Set(defaults.stringArray(forKey: Self.hiddenCalendarsDefaultsKey) ?? [])
        let defaultID = store.defaultCalendarForNewEvents?.calendarIdentifier

        var idMap: [String: UInt64] = [:]
        var reverseMap: [UInt64: String] = [:]
        var calRecords: [CalendarRecord] = []
        calRecords.reserveCapacity(ekCalendars.count)

        for (index, ekCal) in ekCalendars.enumerated() {
            let calID = Self.syntheticCalendarBaseID + UInt64(index)
            idMap[ekCal.calendarIdentifier] = calID
            reverseMap[calID] = ekCal.calendarIdentifier
            var flags: CalendarFlags = []
            if !hiddenIdentifiers.contains(ekCal.calendarIdentifier) {
                flags.insert(.shown)
            }
            if ekCal.calendarIdentifier == defaultID {
                flags.insert(.defaultCalendar)
            }
            if ekCal.allowsContentModifications {
                flags.insert(.writable)
            }
            calRecords.append(
                CalendarRecord(
                    accountID: Self.syntheticAccountID,
                    calendarID: calID,
                    flags: flags,
                    name: ekCal.title,
                    colorHex: FlashColor.hexString(from: ekCal.cgColor)
                ))
        }

        let visibleEkCalendars = ekCalendars.filter { !hiddenIdentifiers.contains($0.calendarIdentifier) }
        var eventRecords: [CalendarEventRecord] = []
        if !visibleEkCalendars.isEmpty,
            let start = calendar.date(byAdding: .day, value: Self.pastWindowDays, to: now),
            let end = calendar.date(byAdding: .day, value: Self.futureWindowDays, to: now)
        {
            let predicate = store.predicateForEvents(withStart: start, end: end, calendars: visibleEkCalendars)
            let ekEvents = store.events(matching: predicate)
            eventRecords.reserveCapacity(ekEvents.count)
            for ekEvent in ekEvents {
                guard let ekCal = ekEvent.calendar, let calID = idMap[ekCal.calendarIdentifier] else { continue }
                eventRecords.append(
                    Self.convert(
                        ekEvent: ekEvent,
                        calendarID: calID,
                        calendarName: ekCal.title,
                        colorHex: FlashColor.hexString(from: ekCal.cgColor),
                        calendar: calendar
                    ))
            }
        }

        let account = CalendarAccountRecord(
            accountID: Self.syntheticAccountID,
            provider: .icloud,
            state: .connected,
            reason: .none,
            hostStatus: 0,
            syncedAt: Int64(now.timeIntervalSince1970),
            address: "Apple Calendar (This Mac)",
            authorizeURL: "",
            statusLine: ""
        )
        return Snapshot(
            account: account,
            calendars: calRecords,
            events: eventRecords,
            calendarIDToIdentifier: reverseMap
        )
    }

    private func ensureStore() -> EKEventStore {
        if let existing = eventStore {
            return existing
        }
        let created = EKEventStore()
        eventStore = created
        return created
    }

    private static func convert(
        ekEvent: EKEvent,
        calendarID: UInt64,
        calendarName: String,
        colorHex: String,
        calendar: Calendar
    ) -> CalendarEventRecord {
        let startSec = Int64(ekEvent.startDate.timeIntervalSince1970)
        let endSec = Int64(ekEvent.endDate.timeIntervalSince1970)
        var flags: CalendarEventFlags = [.readOnly]
        if ekEvent.isAllDay {
            flags.insert(.allDay)
        }
        if ekEvent.hasRecurrenceRules {
            flags.insert(.recurring)
        }
        if let attendees = ekEvent.attendees, !attendees.isEmpty {
            flags.insert(.hasAttendees)
        }
        let rawID = ekEvent.eventIdentifier ?? "\(startSec)-\(ekEvent.title ?? "")"
        let itemKey = "applecal:\(rawID):\(startSec)"
        let location = ekEvent.location ?? ""
        let notes = ekEvent.notes ?? ""
        let joinURL = extractMeetingLink(url: ekEvent.url?.absoluteString, location: location, notes: notes) ?? ""
        let startYmd = ekEvent.isAllDay ? ymd(ekEvent.startDate, calendar: calendar) : ""
        let endYmd: String
        if ekEvent.isAllDay, let exclusiveEnd = calendar.date(byAdding: .day, value: 1, to: ekEvent.endDate) {
            endYmd = ymd(exclusiveEnd, calendar: calendar)
        } else {
            endYmd = ""
        }
        return CalendarEventRecord(
            accountID: syntheticAccountID,
            calendarID: calendarID,
            startSeconds: startSec,
            endSeconds: endSec,
            flags: flags,
            response: .accepted,
            itemKey: itemKey,
            title: ekEvent.title?.isEmpty == false ? (ekEvent.title ?? "") : "(No title)",
            calendarName: calendarName,
            colorHex: colorHex,
            location: location,
            notes: notes,
            joinURL: joinURL,
            webURL: ekEvent.url?.absoluteString ?? "",
            startDate: startYmd,
            endDate: endYmd
        )
    }

    private static func ymd(_ date: Date, calendar: Calendar) -> String {
        let comps = calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", comps.year ?? 0, comps.month ?? 0, comps.day ?? 0)
    }

    private static func extractMeetingLink(url: String?, location: String, notes: String) -> String? {
        let candidates = [url ?? "", location, notes]
        let patterns = [
            #"https://meet\.google\.com/[a-z]{3}-[a-z]{4}-[a-z]{3}"#,
            #"https://[a-z0-9.-]*zoom\.us/j/[^\s<>")']+"#,
            #"https://teams\.microsoft\.com/l/meetup-join/[^\s<>")']+"#,
        ]
        for text in candidates where !text.isEmpty {
            for pattern in patterns {
                if let regex = try? NSRegularExpression(pattern: pattern, options: [.caseInsensitive]),
                    let match = regex.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)),
                    let range = Range(match.range, in: text)
                {
                    return String(text[range])
                }
            }
        }
        return nil
    }
}
