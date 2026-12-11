import AppKit
import FlashCore
import Foundation
import Observation
import SwiftUI

/// Day or Week grid mode of the native Calendar window.
public enum CalendarViewMode: String, CaseIterable, Identifiable, Sendable {
    case day = "Day"
    /// The working days of the shown week, so a busy week gets wider columns.
    case workWeek = "5 Days"
    case week = "Week"

    public var id: String { rawValue }
}

/// One timed event positioned within a single day column with overlap layout slots.
public struct CalendarPositionedEvent: Identifiable, Equatable, Sendable {
    public var id: String { event.itemKey }
    public let event: CalendarEventRecord
    public let startMinutes: Double
    public let durationMinutes: Double
    public let columnIndex: Int
    public let columnCount: Int

    public init(
        event: CalendarEventRecord,
        startMinutes: Double,
        durationMinutes: Double,
        columnIndex: Int,
        columnCount: Int
    ) {
        self.event = event
        self.startMinutes = startMinutes
        self.durationMinutes = durationMinutes
        self.columnIndex = columnIndex
        self.columnCount = columnCount
    }
}

/// Pure overlap column math and date formatting for the day/week grid.
public enum CalendarLayoutMath {
    private static let secondsPerMinute: Int64 = 60
    private static let defaultBlockSeconds: Int64 = 900
    public static let minutesPerDayCount = 1440
    public static var minutesPerDay: Double { Double(minutesPerDayCount) }
    public static var minDisplayDurationMinutes: Double { CalendarMetrics.minDisplayDurationMinutes }

    /// Places timed events overlapping `[dayStart, dayEnd)` into non-overlapping columns per cluster.
    public static func layoutTimedEvents(
        _ events: [CalendarEventRecord],
        dayStart: Date,
        dayEnd: Date
    ) -> [CalendarPositionedEvent] {
        let startSec = Int64(dayStart.timeIntervalSince1970)
        let endSec = Int64(dayEnd.timeIntervalSince1970)
        let matching = events.filter { ev in
            guard !ev.isAllDay else { return false }
            let evEnd = max(ev.endSeconds, ev.startSeconds + secondsPerMinute)
            return ev.startSeconds < endSec && evEnd > startSec
        }.sorted { a, b in
            if a.startSeconds != b.startSeconds { return a.startSeconds < b.startSeconds }
            if a.endSeconds != b.endSeconds { return a.endSeconds > b.endSeconds }
            return a.itemKey < b.itemKey
        }
        guard !matching.isEmpty else { return [] }

        var positioned: [CalendarPositionedEvent] = []
        var cluster: [(event: CalendarEventRecord, startMin: Double, endMin: Double, col: Int)] = []
        var colEnds: [Double] = []

        func flushCluster() {
            let totalCols = max(colEnds.count, 1)
            for item in cluster {
                let dur = max(item.endMin - item.startMin, minDisplayDurationMinutes)
                positioned.append(
                    CalendarPositionedEvent(
                        event: item.event,
                        startMinutes: item.startMin,
                        durationMinutes: min(dur, minutesPerDay - item.startMin),
                        columnIndex: item.col,
                        columnCount: totalCols
                    ))
            }
            cluster.removeAll(keepingCapacity: true)
            colEnds.removeAll(keepingCapacity: true)
        }

        for ev in matching {
            let clippedStart = max(ev.startSeconds, startSec)
            let clippedEnd = min(max(ev.endSeconds, ev.startSeconds + defaultBlockSeconds), endSec)
            let startMin = Double(clippedStart - startSec) / Double(secondsPerMinute)
            let endMin = max(
                Double(clippedEnd - startSec) / Double(secondsPerMinute),
                startMin + minDisplayDurationMinutes
            )

            if !colEnds.isEmpty, let maxEnd = colEnds.max(), startMin >= maxEnd {
                flushCluster()
            }
            let assignedCol: Int
            if let freeCol = colEnds.firstIndex(where: { $0 <= startMin }) {
                assignedCol = freeCol
                colEnds[freeCol] = endMin
            } else {
                assignedCol = colEnds.count
                colEnds.append(endMin)
            }
            cluster.append((ev, startMin, endMin, assignedCol))
        }
        flushCluster()
        return positioned
    }

    /// The events drawn as Notion Calendar's cascade (the later card starts further right and runs
    /// to the column's edge, over the earlier one) instead of side by side. Only a two-way clash
    /// cascades, and only when every overlapping pair in it starts at least `minStartGapMinutes`
    /// apart, so the earlier card's title row stays visible; anything else keeps the even split.
    public static func cascadedEventKeys(
        _ items: [CalendarPositionedEvent], minStartGapMinutes: Double
    ) -> Set<String> {
        let pairs = items.filter { $0.columnCount == 2 }
        func overlaps(_ a: CalendarPositionedEvent, _ b: CalendarPositionedEvent) -> Bool {
            a.startMinutes < b.startMinutes + b.durationMinutes && b.startMinutes < a.startMinutes + a.durationMinutes
        }
        // Group overlapping cards into connected clashes, then cascade a clash only as a whole, so
        // a full-width card never sits under a half-width one.
        var group = Array(pairs.indices)
        func root(_ i: Int) -> Int {
            var i = i
            while group[i] != i { i = group[i] }
            return i
        }
        var tooClose = Set<Int>()
        for i in pairs.indices {
            for j in pairs.indices where j > i && overlaps(pairs[i], pairs[j]) {
                group[root(j)] = root(i)
                if abs(pairs[i].startMinutes - pairs[j].startMinutes) < minStartGapMinutes {
                    tooClose.insert(i)
                }
            }
        }
        let blocked = Set(tooClose.map(root))
        return Set(pairs.indices.filter { !blocked.contains(root($0)) }.map { pairs[$0].event.itemKey })
    }

    /// Returns all-day events covering the civil date `ymd` (`YYYY-MM-DD`).
    public static func allDayEvents(_ events: [CalendarEventRecord], on ymd: String) -> [CalendarEventRecord] {
        events.filter { ev in
            guard ev.isAllDay, !ev.startDate.isEmpty else { return false }
            let end = ev.endDate.isEmpty ? ev.startDate : ev.endDate
            return ev.startDate <= ymd && (ymd < end || (end == ev.startDate && ymd == ev.startDate))
        }
    }

    /// Formats a `Date` as `YYYY-MM-DD` in `calendar`.
    public static func ymdString(for date: Date, calendar: Calendar) -> String {
        let c = calendar.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", c.year ?? 1970, c.month ?? 1, c.day ?? 1)
    }

    /// Formats an event's human-readable details block for Copy Details.
    public static func formatDetails(_ ev: CalendarEventRecord, calendar: Calendar) -> String {
        var lines: [String] = [ev.title.isEmpty ? "(No title)" : ev.title]
        if ev.isAllDay {
            lines.append("All day · \(ev.startDate)")
        } else {
            let start = Date(timeIntervalSince1970: TimeInterval(ev.startSeconds))
            let end = Date(timeIntervalSince1970: TimeInterval(ev.endSeconds))
            let dateFmt = DateFormatter()
            dateFmt.calendar = calendar
            dateFmt.timeZone = calendar.timeZone
            dateFmt.dateStyle = .medium
            dateFmt.timeStyle = .short
            let timeFmt = DateFormatter()
            timeFmt.calendar = calendar
            timeFmt.timeZone = calendar.timeZone
            timeFmt.dateStyle = .none
            timeFmt.timeStyle = .short
            lines.append("\(dateFmt.string(from: start)) – \(timeFmt.string(from: end))")
        }
        if !ev.calendarName.isEmpty {
            lines.append("Calendar: \(ev.calendarName)")
        }
        if !ev.location.isEmpty {
            lines.append("Location: \(ev.location)")
        }
        if !ev.joinURL.isEmpty {
            lines.append("Meeting link: \(ev.joinURL)")
        }
        if !ev.notes.isEmpty {
            lines.append("")
            lines.append(ev.notes)
        }
        return lines.joined(separator: "\n")
    }
}

/// One day cell inside the sidebar mini-month calendar grid.
public struct CalendarMiniMonthCell: Equatable, Sendable {
    public let date: Date
    public let dayNumber: Int
    public let isInDisplayedMonth: Bool

    public init(date: Date, dayNumber: Int, isInDisplayedMonth: Bool) {
        self.date = date
        self.dayNumber = dayNumber
        self.isInDisplayedMonth = isInDisplayedMonth
    }
}

/// Live drag ghost shown while creating a new time block or extending an existing event on the grid.
public struct CalendarDragDraft: Equatable, Sendable {
    public enum Kind: Equatable, Sendable {
        case create
        case resize(eventKey: String, title: String, colorHex: String)
    }

    public let kind: Kind
    public let day: Date
    public let startMinutes: Int
    public let endMinutes: Int

    public init(kind: Kind, day: Date, startMinutes: Int, endMinutes: Int) {
        self.kind = kind
        self.day = day
        self.startMinutes = startMinutes
        self.endMinutes = endMinutes
    }
}

/// View model for the Notion Calendar-style native macOS day/week window.
/// Never starts background timers: refreshes only when opened or explicitly requested.
@MainActor
@Observable
public final class CalendarWindowModel {
    private let core: any CoreClient
    private let nowProvider: () -> Date
    private let openURLAction: (URL) -> Bool
    private let copyTextAction: (String) -> Void
    private let openSettingsAction: () -> Void
    private let openMeetingNoteAction: (CalendarEventRecord) -> Void
    private let defaults: UserDefaults
    public let calendar: Calendar

    public var viewMode: CalendarViewMode = .week
    /// Hides the sidebar so the grid takes the whole window; remembered across opens.
    public var isSidebarCollapsed: Bool {
        didSet { defaults.set(isSidebarCollapsed, forKey: Self.sidebarCollapsedDefaultsKey) }
    }
    public var anchorDate: Date
    public var displayedMonth: Date
    public var searchText: String = ""
    public var isSearchFocused: Bool = false
    public var secondaryTimeZoneID: String {
        didSet {
            defaults.set(secondaryTimeZoneID, forKey: Self.secondaryTimeZoneDefaultsKey)
        }
    }
    public var accounts: [CalendarAccountRecord] = []
    public var calendars: [CalendarRecord] = []
    public var events: [CalendarEventRecord] = []
    public var hiddenCalendarIDs: Set<UInt64> = []
    public var selectedEventKey: String?
    public var selectedEventDay: Date?
    public var dragDraft: CalendarDragDraft?
    public var statusMessage: String?
    private var isLoadErrorStatus = false
    public var activeFormPageNo: UInt32?
    public var activeFormModel: PluginFormModel?
    @ObservationIgnored public var onWriteStarted: (@MainActor () -> Void)?

    private struct PendingTimeOverride {
        let start: Date
        let end: Date
        let autoSubmit: Bool
    }
    @ObservationIgnored private var pendingTimeOverride: PendingTimeOverride?

    private static let nativeCalendarOwner = "native.calendar"
    public static let secondaryTimeZoneDefaultsKey = "flash.calendar.secondary_timezone"
    public static let sidebarCollapsedDefaultsKey = "flash.calendar.sidebar_collapsed"

    public init(
        core: any CoreClient,
        calendar: Calendar = .autoupdatingCurrent,
        defaults: UserDefaults = .standard,
        now: @escaping () -> Date = Date.init,
        openURL: @escaping (URL) -> Bool = { NSWorkspace.shared.open($0) },
        copyText: @escaping (String) -> Void = { text in
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        },
        openSettings: @escaping () -> Void = {},
        openMeetingNote: @escaping (CalendarEventRecord) -> Void = { _ in }
    ) {
        self.core = core
        self.calendar = calendar
        self.defaults = defaults
        self.nowProvider = now
        self.openURLAction = openURL
        self.copyTextAction = copyText
        self.openSettingsAction = openSettings
        self.openMeetingNoteAction = openMeetingNote
        let today = calendar.startOfDay(for: now())
        self.anchorDate = today
        self.displayedMonth = Self.monthStart(for: today, calendar: calendar)
        self.secondaryTimeZoneID = defaults.string(forKey: Self.secondaryTimeZoneDefaultsKey) ?? ""
        self.isSidebarCollapsed = defaults.bool(forKey: Self.sidebarCollapsedDefaultsKey)
    }

    public var now: Date { nowProvider() }

    /// The days currently shown by the grid: 1 in `.day`, the week's 7 in `.week`, and the week's
    /// working days (the locale's weekend left out) in `.workWeek`.
    public var visibleDays: [Date] {
        switch viewMode {
        case .day:
            return [calendar.startOfDay(for: anchorDate)]
        case .week, .workWeek:
            let start = weekStart(for: anchorDate)
            let days = (0..<7).compactMap { calendar.date(byAdding: .day, value: $0, to: start) }
            return viewMode == .week ? days : days.filter { !calendar.isDateInWeekend($0) }
        }
    }

    public func toggleSidebar() {
        isSidebarCollapsed.toggle()
    }

    /// Title shown in the top toolbar (e.g. `"December 2026"`).
    /// The month of the anchored day, so the toolbar and the mini month always name the same month
    /// even when the shown week starts in the previous one.
    public var headerTitle: String {
        let fmt = DateFormatter()
        fmt.calendar = calendar
        fmt.timeZone = calendar.timeZone
        fmt.setLocalizedDateFormatFromTemplate("MMMM yyyy")
        return fmt.string(from: anchorDate)
    }

    /// The toolbar title split as Notion Calendar sets it: the month strong, the year lighter.
    public var headerMonthYear: (month: String, year: String) {
        let fmt = DateFormatter()
        fmt.calendar = calendar
        fmt.timeZone = calendar.timeZone
        fmt.setLocalizedDateFormatFromTemplate("MMMM")
        let month = fmt.string(from: anchorDate)
        fmt.setLocalizedDateFormatFromTemplate("yyyy")
        return (month, fmt.string(from: anchorDate))
    }

    /// Resolved secondary `TimeZone` when configured, or `nil` when single-timezone mode is active.
    public var secondaryTimeZone: TimeZone? {
        guard !secondaryTimeZoneID.isEmpty else { return nil }
        return TimeZone(identifier: secondaryTimeZoneID)
    }

    public var localTimeZoneCode: String {
        calendar.timeZone.abbreviation(for: anchorDate) ?? "LOC"
    }

    public var secondaryTimeZoneCode: String? {
        guard !secondaryTimeZoneID.isEmpty else { return nil }
        return CalendarTimeZonePreset.shortCode(for: secondaryTimeZoneID)
    }

    /// Events filtered by local sidebar visibility checkboxes and optional search query.
    public var filteredEvents: [CalendarEventRecord] {
        let trimmed = searchText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return events.filter { ev in
            guard !hiddenCalendarIDs.contains(ev.calendarID) else { return false }
            guard !trimmed.isEmpty else { return true }
            return ev.title.lowercased().contains(trimmed)
                || ev.location.lowercased().contains(trimmed)
                || ev.notes.lowercased().contains(trimmed)
                || ev.calendarName.lowercased().contains(trimmed)
        }
    }

    // MARK: - Mini-Month Navigation

    public var miniMonthTitle: String {
        let fmt = DateFormatter()
        fmt.calendar = calendar
        fmt.timeZone = calendar.timeZone
        fmt.setLocalizedDateFormatFromTemplate("MMMM yyyy")
        return fmt.string(from: displayedMonth)
    }

    /// Two-letter weekday names (`Su Mo Tu`), as Notion Calendar's mini month shows them.
    public var miniMonthWeekdaySymbols: [String] {
        let symbols = calendar.shortStandaloneWeekdaySymbols.map { String($0.prefix(2)) }
        let start = max(0, calendar.firstWeekday - 1)
        return (0..<7).map { symbols[(start + $0) % symbols.count] }
    }

    public var miniMonthDays: [CalendarMiniMonthCell] {
        let monthStart = Self.monthStart(for: displayedMonth, calendar: calendar)
        let gridStart = weekStart(for: monthStart)
        let targetMonth = calendar.component(.month, from: monthStart)
        return (0..<42).compactMap { dayIndex in
            guard let date = calendar.date(byAdding: .day, value: dayIndex, to: gridStart) else { return nil }
            let dayNum = calendar.component(.day, from: date)
            let inMonth = calendar.component(.month, from: date) == targetMonth
            return CalendarMiniMonthCell(date: date, dayNumber: dayNum, isInDisplayedMonth: inMonth)
        }
    }

    public func selectDay(_ day: Date) {
        let start = calendar.startOfDay(for: day)
        anchorDate = start
        displayedMonth = Self.monthStart(for: start, calendar: calendar)
    }

    public func shiftMiniMonth(by months: Int) {
        if let shifted = calendar.date(byAdding: .month, value: months, to: displayedMonth) {
            displayedMonth = Self.monthStart(for: shifted, calendar: calendar)
        }
    }

    public func hasEvents(on day: Date) -> Bool {
        let start = calendar.startOfDay(for: day)
        let end = calendar.date(byAdding: .day, value: 1, to: start) ?? start.addingTimeInterval(86_400)
        let ymd = CalendarLayoutMath.ymdString(for: start, calendar: calendar)
        if !CalendarLayoutMath.allDayEvents(filteredEvents, on: ymd).isEmpty { return true }
        let startSec = Int64(start.timeIntervalSince1970)
        let endSec = Int64(end.timeIntervalSince1970)
        let oneMinuteSec: Int64 = 60
        return filteredEvents.contains { ev in
            guard !ev.isAllDay else { return false }
            let evEnd = max(ev.endSeconds, ev.startSeconds + oneMinuteSec)
            return ev.startSeconds < endSec && evEnd > startSec
        }
    }

    public func openMeetingNote(for event: CalendarEventRecord) {
        openMeetingNoteAction(event)
    }

    /// Currently selected event for the inspector popover, if still present.
    public var selectedEvent: CalendarEventRecord? {
        guard let key = selectedEventKey else { return nil }
        return events.first(where: { $0.itemKey == key })
    }

    /// Reloads accounts, calendars, and cached events from core RAM.
    /// Preserves a fresh write status message (e.g. `"Event created"`); only clears prior load errors.
    public func reloadFromCore() {
        do {
            var loadedAccounts = try core.calendarAccounts()
            var loadedCalendars = try core.calendarList(accountID: 0)
            var loadedEvents = try core.calendarEvents()
            if let appleSnap = AppleCalendarStore.shared.loadSnapshot(now: nowProvider(), calendar: calendar) {
                loadedAccounts.insert(appleSnap.account, at: 0)
                loadedCalendars.insert(contentsOf: appleSnap.calendars, at: 0)
                loadedEvents.append(contentsOf: appleSnap.events)
            }
            accounts = loadedAccounts
            calendars = loadedCalendars
            events = loadedEvents
            if isLoadErrorStatus {
                statusMessage = nil
                isLoadErrorStatus = false
            }
        } catch {
            if let appleSnap = AppleCalendarStore.shared.loadSnapshot(now: nowProvider(), calendar: calendar) {
                accounts = [appleSnap.account]
                calendars = appleSnap.calendars
                events = appleSnap.events
                statusMessage = nil
                isLoadErrorStatus = false
            } else {
                statusMessage = "Calendar data is unavailable."
                isLoadErrorStatus = true
            }
        }
    }

    /// Clears the displayed status banner message.
    public func clearStatusMessage() {
        statusMessage = nil
        isLoadErrorStatus = false
    }

    /// Queues an on-demand sync on the core's lazy calendar worker (no background timer).
    public func requestRefresh() {
        do {
            try core.calendarRefresh()
            if AppleCalendarStore.shared.isEnabled {
                reloadFromCore()
            }
            statusMessage = nil
        } catch {
            if AppleCalendarStore.shared.isEnabled {
                reloadFromCore()
                statusMessage = nil
            } else {
                statusMessage = "Could not refresh calendars."
            }
        }
    }

    /// Focuses an event by item key, navigating `anchorDate` to its day and opening its popover.
    public func focusEvent(itemKey: String) {
        guard !itemKey.isEmpty, let ev = events.first(where: { $0.itemKey == itemKey }) else { return }
        if ev.isAllDay {
            let parts = ev.startDate.split(separator: "-").compactMap { Int($0) }
            if parts.count == 3,
                let d = calendar.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2]))
            {
                anchorDate = calendar.startOfDay(for: d)
            }
        } else {
            let d = Date(timeIntervalSince1970: TimeInterval(ev.startSeconds))
            anchorDate = calendar.startOfDay(for: d)
        }
        selectedEventKey = ev.itemKey
        selectedEventDay = anchorDate
    }

    public func selectEvent(_ itemKey: String, on day: Date) {
        selectedEventKey = itemKey
        selectedEventDay = calendar.startOfDay(for: day)
    }

    public func clearSelection() {
        selectedEventKey = nil
        selectedEventDay = nil
    }

    public func navigatePrevious() {
        let step = viewMode == .day ? -1 : -7
        if let next = calendar.date(byAdding: .day, value: step, to: anchorDate) {
            anchorDate = calendar.startOfDay(for: next)
            displayedMonth = Self.monthStart(for: anchorDate, calendar: calendar)
        }
    }

    public func navigateNext() {
        let step = viewMode == .day ? 1 : 7
        if let next = calendar.date(byAdding: .day, value: step, to: anchorDate) {
            anchorDate = calendar.startOfDay(for: next)
            displayedMonth = Self.monthStart(for: anchorDate, calendar: calendar)
        }
    }

    public func goToToday() {
        anchorDate = calendar.startOfDay(for: nowProvider())
        displayedMonth = Self.monthStart(for: anchorDate, calendar: calendar)
    }

    public func setViewMode(_ mode: CalendarViewMode) {
        viewMode = mode
    }

    /// Handles window keyboard navigation (`←`, `→`, `T`, `D`, `W`, `[`, `Esc`). Returns `true` if handled.
    @discardableResult
    public func handleKeyPress(_ key: KeyEquivalent) -> Bool {
        handleKeyPress(key, modifiers: [])
    }

    /// Modifiers-aware keyboard shortcut handler adding `N` (new event), `/` and `⌘K` (focus search).
    @discardableResult
    public func handleKeyPress(_ key: KeyEquivalent, modifiers: EventModifiers) -> Bool {
        if modifiers.contains(.command), key == "k" || key == "K" {
            isSearchFocused = true
            return true
        }
        if isSearchFocused {
            if key == .escape {
                if !searchText.isEmpty {
                    searchText = ""
                } else {
                    isSearchFocused = false
                }
                return true
            }
            return false
        }
        if modifiers.isEmpty {
            switch key {
            case .leftArrow:
                navigatePrevious()
                return true
            case .rightArrow:
                navigateNext()
                return true
            case "t", "T":
                goToToday()
                return true
            case "d", "D":
                setViewMode(.day)
                return true
            case "w", "W":
                setViewMode(.week)
                return true
            case "[":
                toggleSidebar()
                return true
            case "n", "N":
                openCreateEvent()
                return true
            case "/":
                isSearchFocused = true
                return true
            case .escape:
                if !searchText.isEmpty {
                    searchText = ""
                    return true
                }
                if selectedEventKey != nil {
                    clearSelection()
                    return true
                }
                return false
            default:
                return false
            }
        }
        return false
    }

    public func toggleCalendarFilter(_ calendarID: UInt64) {
        if hiddenCalendarIDs.contains(calendarID) {
            hiddenCalendarIDs.remove(calendarID)
        } else {
            hiddenCalendarIDs.insert(calendarID)
        }
    }

    public func positionedEvents(for day: Date) -> [CalendarPositionedEvent] {
        let start = calendar.startOfDay(for: day)
        let end = calendar.date(byAdding: .day, value: 1, to: start) ?? start.addingTimeInterval(86_400)
        return CalendarLayoutMath.layoutTimedEvents(filteredEvents, dayStart: start, dayEnd: end)
    }

    public func allDayEvents(for day: Date) -> [CalendarEventRecord] {
        CalendarLayoutMath.allDayEvents(filteredEvents, on: CalendarLayoutMath.ymdString(for: day, calendar: calendar))
    }

    public func isToday(_ day: Date) -> Bool {
        calendar.isDate(day, inSameDayAs: nowProvider())
    }

    /// Current minute offset from midnight on today (`0..<1440`), or `nil` if `day` is not today.
    public func currentTimeMinutes(for day: Date) -> Double? {
        guard isToday(day) else { return nil }
        let current = nowProvider()
        let start = calendar.startOfDay(for: current)
        return max(0, min(CalendarLayoutMath.minutesPerDay, current.timeIntervalSince(start) / 60.0))
    }

    @discardableResult
    public func joinMeeting(_ event: CalendarEventRecord) -> Bool {
        guard !event.joinURL.isEmpty, let url = URL(string: event.joinURL), url.scheme == "https" else {
            return false
        }
        return openURLAction(url)
    }

    @discardableResult
    public func openInBrowser(_ event: CalendarEventRecord) -> Bool {
        guard !event.webURL.isEmpty, let url = URL(string: event.webURL), url.scheme == "https" else {
            return false
        }
        return openURLAction(url)
    }

    public func copyMeetingLink(_ event: CalendarEventRecord) {
        guard !event.joinURL.isEmpty else { return }
        copyTextAction(event.joinURL)
    }

    public func copyDetails(_ event: CalendarEventRecord) {
        copyTextAction(CalendarLayoutMath.formatDetails(event, calendar: calendar))
    }

    public func openCalendarSettings() {
        openSettingsAction()
    }

    /// Triggers the native Create Event form via core (`native.calendar`).
    public func openCreateEvent() {
        pendingTimeOverride = nil
        clearSelection()
        onWriteStarted?()
        do {
            try core.calendarEventAction(itemKey: "", op: "create")
            clearStatusMessage()
        } catch {
            statusMessage = "Connect a writable calendar first."
            isLoadErrorStatus = false
        }
    }

    /// Opens the Create Event form pre-populated with a dragged `[startDate, endDate]` time slot.
    public func openCreateEvent(startDate: Date, endDate: Date) {
        pendingTimeOverride = PendingTimeOverride(start: startDate, end: endDate, autoSubmit: false)
        clearSelection()
        onWriteStarted?()
        do {
            try core.calendarEventAction(itemKey: "", op: "create")
            clearStatusMessage()
        } catch {
            pendingTimeOverride = nil
            statusMessage = "Connect a writable calendar first."
            isLoadErrorStatus = false
        }
    }

    /// Resizes an editable timed event's end time via the core edit form (pre-filled with the new end).
    public func resizeEvent(_ event: CalendarEventRecord, newEndDate: Date) {
        guard event.canEdit, !event.isAllDay else { return }
        let startDate = Date(timeIntervalSince1970: TimeInterval(event.startSeconds))
        guard newEndDate > startDate else { return }
        pendingTimeOverride = PendingTimeOverride(start: startDate, end: newEndDate, autoSubmit: !event.isRecurring)
        clearSelection()
        onWriteStarted?()
        do {
            try core.calendarEventAction(itemKey: event.itemKey, op: "edit")
            clearStatusMessage()
        } catch {
            pendingTimeOverride = nil
            statusMessage = "Could not resize this event."
            isLoadErrorStatus = false
        }
    }

    /// Triggers the native Edit Event / Edit This Event / Edit All Events form via core.
    public func openEditEvent(_ event: CalendarEventRecord, allEvents: Bool) {
        clearSelection()
        onWriteStarted?()
        let op = allEvents ? "edit-all" : "edit"
        do {
            try core.calendarEventAction(itemKey: event.itemKey, op: op)
            clearStatusMessage()
        } catch {
            statusMessage = "Could not edit this event."
            isLoadErrorStatus = false
        }
    }

    /// Deletes or cancels an event (`confirmed: true` skips pushing a second confirmation page
    /// when the Calendar window already confirmed via `.confirmationDialog`).
    public func deleteEvent(_ event: CalendarEventRecord, allEvents: Bool, confirmed: Bool) {
        clearSelection()
        onWriteStarted?()
        let op: String
        if confirmed {
            op = allEvents ? "delete-all-confirmed" : "delete-confirmed"
        } else {
            op = allEvents ? "delete-all" : "delete"
        }
        do {
            try core.calendarEventAction(itemKey: event.itemKey, op: op)
            clearStatusMessage()
        } catch {
            statusMessage = "Could not delete this event."
            isLoadErrorStatus = false
        }
    }

    /// Responds to a received invitation (`Accept`, `Maybe`, `Decline`).
    public func respondToEvent(_ event: CalendarEventRecord, response: CalendarAttendeeResponse) {
        let op: String =
            switch response {
            case .accepted: "accept"
            case .tentative: "tentative"
            case .declined: "decline"
            case .needsAction: ""
            }
        guard !op.isEmpty else { return }
        onWriteStarted?()
        do {
            try core.calendarEventAction(itemKey: event.itemKey, op: op)
            clearStatusMessage()
        } catch {
            statusMessage = "Could not update invitation response."
            isLoadErrorStatus = false
        }
    }

    /// Presents or dismisses a `native.calendar` form page inside the Calendar window sheet.
    public func showNativeForm(pageNo: UInt32) {
        if pageNo == 0 {
            clearDisplayedForm()
            return
        }
        clearSelection()
        guard let (info, payload) = try? core.pageGet(plugin: Self.nativeCalendarOwner, pageNo: pageNo),
            info.kind == .form,
            case .form(let records) = payload
        else {
            clearDisplayedForm()
            return
        }
        activeFormPageNo = pageNo
        let form = PluginFormModel(records: records, timeZone: calendar.timeZone)
        if let override = pendingTimeOverride {
            pendingTimeOverride = nil
            applyTimeOverride(override, to: form)
            activeFormModel = form
            if override.autoSubmit {
                submitActiveForm()
            }
        } else {
            activeFormModel = form
        }
    }

    private func applyTimeOverride(_ override: PendingTimeOverride, to form: PluginFormModel) {
        for field in form.fields {
            switch field.id {
            case "start":
                form.dateValues[field.fieldNo] = override.start
                form.dateEnabled[field.fieldNo] = true
            case "end":
                form.dateValues[field.fieldNo] = override.end
                form.dateEnabled[field.fieldNo] = true
            case "all_day":
                form.boolValues[field.fieldNo] = false
            default:
                break
            }
        }
    }

    /// Applies updated validation errors, submitting state, or attendee suggestions to the open form.
    public func handleNativePageState(pageNo: UInt32) {
        guard activeFormPageNo == pageNo, let formModel = activeFormModel else { return }
        if let records = try? core.pageState(plugin: Self.nativeCalendarOwner, pageNo: pageNo) {
            formModel.apply(state: records)
        }
    }

    /// Records a core status message (`"Event created"`, `"Event saved"`, `"Event deleted"`, etc.).
    public func handleNativeMessage(_ message: String) {
        statusMessage = message
        isLoadErrorStatus = false
    }

    /// Clears the locally displayed form without calling `core.pageClose` (used when another host
    /// takes ownership of `native.calendar`).
    public func clearDisplayedForm() {
        activeFormPageNo = nil
        activeFormModel = nil
    }

    /// Submits the open native form sheet to the core.
    public func submitActiveForm() {
        guard let pageNo = activeFormPageNo, let formModel = activeFormModel else { return }
        let values = formModel.encodeValues()
        try? core.formSubmit(plugin: Self.nativeCalendarOwner, pageNo: pageNo, values: values)
    }

    /// Requests RAM-cached attendee suggestions for `fieldNo`.
    public func requestFormSuggest(fieldNo: UInt32, text: String) {
        guard let pageNo = activeFormPageNo else { return }
        try? core.formSuggest(plugin: Self.nativeCalendarOwner, pageNo: pageNo, fieldNo: fieldNo, text: text)
    }

    /// Closes the open native form sheet and clears the core's `native.calendar` page stack.
    public func dismissActiveForm() {
        if let pageNo = activeFormPageNo {
            _ = try? core.pageClose(plugin: Self.nativeCalendarOwner, pageNo: pageNo)
        }
        activeFormPageNo = nil
        activeFormModel = nil
    }

    private func weekStart(for date: Date) -> Date {
        let dayStart = calendar.startOfDay(for: date)
        let weekday = calendar.component(.weekday, from: dayStart)
        let daysInWeek = 7
        let shift = (weekday - calendar.firstWeekday + daysInWeek) % daysInWeek
        return calendar.date(byAdding: .day, value: -shift, to: dayStart) ?? dayStart
    }

    private static func monthStart(for date: Date, calendar: Calendar) -> Date {
        let comps = calendar.dateComponents([.year, .month], from: date)
        return calendar.date(from: comps) ?? calendar.startOfDay(for: date)
    }
}
