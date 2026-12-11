import AppKit
import FlashCore
import Foundation
import SwiftUI

/// Owns the transient macOS menu bar Up Next item (`StatusItemHost` key `"calendar.upnext"`)
/// and its Notion Calendar-style `NSPopover` showing today's schedule and 1-click Join buttons.
/// Keeps zero timers while idle; when an item is visibly shown, schedules a single minute-boundary
/// timer to keep the live countdown fresh and cancels it immediately on `hide()`.
@MainActor
public final class CalendarMenuBarController: NSObject {
    public static let statusItemKey = "calendar.upnext"
    private static let maxTitleLength = 24
    private static let defaultUpcomingMinutes = 10
    private static let secondsPerMinute: Int64 = 60
    private static let minuteRoundingBias: Int64 = 59

    private let core: any CoreClient
    private let host: StatusItemHost
    private let now: () -> Date
    private let openURL: (URL) -> Bool
    private let openCalendarWindow: (String) -> Void
    private let openSchedule: () -> Void
    private let calendar: Calendar
    private var activeEvent: CalendarEventRecord?
    private var todayUpcomingEvents: [CalendarEventRecord] = []
    private var popover: NSPopover?
    private var minuteTimer: Timer?

    public init(
        core: any CoreClient,
        host: StatusItemHost,
        calendar: Calendar = .autoupdatingCurrent,
        now: @escaping () -> Date = Date.init,
        openURL: @escaping (URL) -> Bool = { NSWorkspace.shared.open($0) },
        openCalendarWindow: @escaping (String) -> Void = { _ in },
        openSchedule: @escaping () -> Void = {}
    ) {
        self.core = core
        self.host = host
        self.calendar = calendar
        self.now = now
        self.openURL = openURL
        self.openCalendarWindow = openCalendarWindow
        self.openSchedule = openSchedule
        super.init()
    }

    /// Recomputes whether an Up Next or currently ongoing meeting should appear in the menu bar.
    public func refresh() {
        guard isCalendarEnabled() else {
            clearItem()
            return
        }
        let upcomingMinutes = readUpcomingMinutes()
        guard upcomingMinutes > 0, let events = try? core.calendarEvents() else {
            clearItem()
            return
        }
        let currentDate = now()
        let nowSec = Int64(currentDate.timeIntervalSince1970)
        let windowSec = Int64(upcomingMinutes) * Self.secondsPerMinute
        let dayEndSec = Int64(
            (calendar.date(byAdding: .day, value: 1, to: calendar.startOfDay(for: currentDate))
                ?? currentDate.addingTimeInterval(86_400)).timeIntervalSince1970
        )

        let sortedToday = Self.todayTimedEvents(events, nowSeconds: nowSec, dayEndSeconds: dayEndSec)
        todayUpcomingEvents = sortedToday

        let next = Self.selectUpNextEvent(from: events, nowSeconds: nowSec, windowSeconds: windowSec)
        guard let next else {
            clearItem()
            return
        }

        activeEvent = next
        let title = Self.menuBarTitle(for: next, nowSeconds: nowSec)
        let symbol = next.hasJoinURL ? "video.fill" : "calendar"
        let image = CommandSymbols.image(symbol: symbol, description: "Up Next")
        let fallbackMenu = buildMenu(for: next)
        _ = host.showButton(
            key: Self.statusItemKey,
            title: title,
            image: image,
            toolTip: next.title,
            target: self,
            action: #selector(handleStatusButtonClick),
            fallbackMenu: fallbackMenu
        )
        if popover?.isShown == true {
            updatePopoverContent(nowSeconds: nowSec)
        }
        scheduleNextMinuteRefresh(nowDate: currentDate)
    }

    public func hide() {
        clearItem()
    }

    /// Selects the soonest ongoing or upcoming timed non-declined event within `windowSeconds`.
    /// Ongoing meetings remain visible until they end instead of vanishing mid-call.
    public static func selectUpNextEvent(
        from events: [CalendarEventRecord],
        nowSeconds: Int64,
        windowSeconds: Int64
    ) -> CalendarEventRecord? {
        events
            .filter { ev in
                guard !ev.isAllDay, !ev.isDeclined else { return false }
                let notEnded = ev.endSeconds > nowSeconds || ev.endSeconds <= ev.startSeconds
                let withinOrOngoing = ev.startSeconds <= nowSeconds + windowSeconds
                return withinOrOngoing && notEnded
            }
            .sorted { a, b in
                if a.startSeconds != b.startSeconds { return a.startSeconds < b.startSeconds }
                return a.itemKey < b.itemKey
            }
            .first
    }

    /// Returns all non-declined timed events remaining today (ongoing or starting before midnight).
    public static func todayTimedEvents(
        _ events: [CalendarEventRecord],
        nowSeconds: Int64,
        dayEndSeconds: Int64
    ) -> [CalendarEventRecord] {
        events
            .filter { ev in
                guard !ev.isAllDay, !ev.isDeclined else { return false }
                let notEnded = ev.endSeconds > nowSeconds || ev.endSeconds <= ev.startSeconds
                return ev.startSeconds < dayEndSeconds && notEnded
            }
            .sorted { a, b in
                if a.startSeconds != b.startSeconds { return a.startSeconds < b.startSeconds }
                return a.itemKey < b.itemKey
            }
    }

    /// Pure formatter for the compact menu bar status title.
    public static func menuBarTitle(for event: CalendarEventRecord, nowSeconds: Int64) -> String {
        let baseTitle = event.title.isEmpty ? "Meeting" : event.title
        let clipped: String
        if baseTitle.count > maxTitleLength {
            clipped = String(baseTitle.prefix(maxTitleLength - 1)) + "\u{2026}"
        } else {
            clipped = baseTitle
        }
        let remainingSec = event.startSeconds - nowSeconds
        let timing: String
        if remainingSec <= 0 {
            timing = "Now"
        } else {
            let mins = max(1, (remainingSec + Self.minuteRoundingBias) / Self.secondsPerMinute)
            timing = "In \(mins)m"
        }
        return "\(clipped) · \(timing)"
    }

    private func clearItem() {
        minuteTimer?.invalidate()
        minuteTimer = nil
        popover?.performClose(nil)
        popover = nil
        activeEvent = nil
        todayUpcomingEvents = []
        host.hide(key: Self.statusItemKey)
    }

    private func scheduleNextMinuteRefresh(nowDate: Date) {
        minuteTimer?.invalidate()
        // Only run a live countdown timer when a real NSStatusBarButton exists (never in unit tests).
        guard host.anchorButton(key: Self.statusItemKey) != nil else {
            minuteTimer = nil
            return
        }
        let delay = CalendarCraftHelpers.secondsUntilNextMinute(from: nowDate)
        minuteTimer = Timer.scheduledTimer(withTimeInterval: delay, repeats: false) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.refresh()
            }
        }
    }

    @objc private func handleStatusButtonClick() {
        if let existing = popover, existing.isShown {
            existing.performClose(nil)
            return
        }
        refresh()
        guard let button = host.anchorButton(key: Self.statusItemKey) else { return }
        let pop = popover ?? makePopover()
        popover = pop
        // The popover is reused, so it takes the theme current at each show.
        pop.appearance = FlashThemeStore.shared.preferredNSAppearance
        updatePopoverContent(nowSeconds: Int64(now().timeIntervalSince1970))
        pop.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
        NSApp.activate(ignoringOtherApps: true)
    }

    private func makePopover() -> NSPopover {
        let pop = NSPopover()
        pop.behavior = .transient
        pop.animates = true
        pop.appearance = FlashThemeStore.shared.preferredNSAppearance
        return pop
    }

    private func updatePopoverContent(nowSeconds: Int64) {
        let view = CalendarMenuBarPopoverView(
            upNext: activeEvent,
            todayEvents: todayUpcomingEvents,
            nowSeconds: nowSeconds,
            calendar: calendar,
            onJoin: { [weak self] event in
                self?.popover?.performClose(nil)
                self?.joinEvent(event)
            },
            onOpenEvent: { [weak self] event in
                self?.popover?.performClose(nil)
                self?.openCalendarWindow(event.itemKey)
            },
            onOpenCalendar: { [weak self] in
                self?.popover?.performClose(nil)
                self?.openCalendarWindow(self?.activeEvent?.itemKey ?? "")
            },
            onOpenSchedule: { [weak self] in
                self?.popover?.performClose(nil)
                self?.openSchedule()
            },
            onRefresh: { [weak self] in
                try? self?.core.calendarRefresh()
                self?.refresh()
            }
        )
        let hosting = NSHostingController(rootView: view)
        hosting.sizingOptions = [.preferredContentSize]
        popover?.contentViewController = hosting
    }

    private func buildMenu(for event: CalendarEventRecord) -> NSMenu {
        let menu = NSMenu()
        let header = NSMenuItem(title: event.title.isEmpty ? "Event" : event.title, action: nil, keyEquivalent: "")
        header.isEnabled = false
        menu.addItem(header)
        menu.addItem(.separator())

        if event.hasJoinURL {
            let service = CalendarMeetingService.classify(urlString: event.joinURL)
            let joinItem = NSMenuItem(title: service.joinButtonTitle, action: #selector(handleJoin), keyEquivalent: "")
            joinItem.target = self
            menu.addItem(joinItem)
        }

        let openWin = NSMenuItem(title: "Open Calendar", action: #selector(handleOpenWindow), keyEquivalent: "")
        openWin.target = self
        menu.addItem(openWin)

        let scheduleItem = NSMenuItem(
            title: "Open My Schedule", action: #selector(handleOpenSchedule), keyEquivalent: "")
        scheduleItem.target = self
        menu.addItem(scheduleItem)

        menu.addItem(.separator())
        let refreshItem = NSMenuItem(title: "Refresh Calendars", action: #selector(handleRefresh), keyEquivalent: "")
        refreshItem.target = self
        menu.addItem(refreshItem)
        return menu
    }

    private func isCalendarEnabled() -> Bool {
        (try? core.setting("calendar.enabled"))?.trimmingCharacters(in: .whitespacesAndNewlines) == "true"
    }

    private func readUpcomingMinutes() -> Int {
        guard let raw = try? core.setting("calendar.upcoming_minutes"),
            let value = Int(raw.trimmingCharacters(in: .whitespacesAndNewlines))
        else {
            return Self.defaultUpcomingMinutes
        }
        return value
    }

    private func joinEvent(_ event: CalendarEventRecord) {
        guard !event.joinURL.isEmpty,
            let url = URL(string: event.joinURL), url.scheme == "https"
        else { return }
        _ = openURL(url)
    }

    @objc private func handleJoin() {
        guard let event = activeEvent else { return }
        joinEvent(event)
    }

    @objc private func handleOpenWindow() {
        openCalendarWindow(activeEvent?.itemKey ?? "")
    }

    @objc private func handleOpenSchedule() {
        openSchedule()
    }

    @objc private func handleRefresh() {
        try? core.calendarRefresh()
    }
}
