import AppKit
import FlashCore
import Foundation
import SwiftUI
import Testing

@testable import FlashKit

/// The roomy pass: wide enough day columns, a cascade that never covers a title, the hideable
/// sidebar, the working-days view, and Settings rows that all fit the window.
@Suite("Calendar and Settings roomy layout")
@MainActor
struct CalendarRoomyLayoutTests {
    private static func calendar() -> Calendar {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(secondsFromGMT: 0)!
        cal.locale = Locale(identifier: "en_GB")
        cal.firstWeekday = 2
        return cal
    }

    private static func model(_ defaults: UserDefaults, now: Date) -> CalendarWindowModel {
        CalendarWindowModel(core: FakeCore(), calendar: calendar(), defaults: defaults, now: { now })
    }

    private static func withDefaults(_ body: (UserDefaults) throws -> Void) rethrows {
        let suite = "flash.calendar.roomy.test.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        try body(defaults)
    }

    /// A cascaded card starts no higher than the earlier card's title and time rows end.
    @Test func theCascadeGapClearsTheEarlierCardsTitleAndTime() {
        let title = FlashFont.lineHeight(NSFont.systemFont(ofSize: 11.5, weight: .medium))
        let time = FlashFont.lineHeight(NSFont.systemFont(ofSize: 10.5, weight: .regular))
        let rows = CalendarMetrics.cardTextTop + title + CalendarMetrics.cardLineGap + time
        let hours = CGFloat(CalendarMetrics.cascadeMinStartGapMinutes / CalendarMetrics.minutesPerHour)
        let gap = hours * CalendarMetrics.hourHeight
        #expect(gap >= rows, "a \(gap) pt cascade step covers \(rows) pt of title and time")
    }

    /// At the default window each of the seven days gets at least 140 pt, and 170 pt with the
    /// sidebar hidden (it was 106 pt).
    @Test func sevenDayColumnsAreRoomyAtTheDefaultSize() {
        let grid = CalendarMetrics.windowWidth - CalendarMetrics.timeColumnWidth
        #expect((grid - CalendarMetrics.sidebarWidth - CalendarMetrics.dividerWidth) / 7 >= 140)
        #expect(grid / 7 >= 170)
        #expect(CalendarMetrics.windowMinWidth < CalendarMetrics.windowWidth)
        #expect(CalendarMetrics.windowMinHeight < CalendarMetrics.windowHeight)
    }

    @Test func theWorkingDaysViewShowsMondayToFriday() throws {
        try Self.withDefaults { defaults in
            let cal = Self.calendar()
            let now = try #require(cal.date(from: DateComponents(year: 2026, month: 12, day: 12, hour: 9)))
            let model = Self.model(defaults, now: now)
            model.goToToday()
            model.setViewMode(.workWeek)
            let days = model.visibleDays.map { cal.component(.day, from: $0) }
            #expect(days == [7, 8, 9, 10, 11])
            model.navigateNext()
            #expect(model.visibleDays.map { cal.component(.day, from: $0) } == [14, 15, 16, 17, 18])
            #expect(CalendarViewMode.allCases == [.day, .workWeek, .week])
        }
    }

    @Test func theBracketKeyHidesTheSidebarAndItIsRemembered() throws {
        try Self.withDefaults { defaults in
            let model = Self.model(defaults, now: Date())
            #expect(!model.isSidebarCollapsed)
            #expect(model.handleKeyPress("[", modifiers: []))
            #expect(model.isSidebarCollapsed)
            #expect(Self.model(defaults, now: Date()).isSidebarCollapsed)
            model.toggleSidebar()
            #expect(!Self.model(defaults, now: Date()).isSidebarCollapsed)
        }
    }

    /// A window that opens large may still be made smaller, down to its own minimum.
    @Test func aHostedWindowResizesDownToItsMinimumNotItsOpeningSize() {
        let hosted = HostedWindowController(
            spec: HostedWindowSpec(
                title: "T", identifier: "flash.test", size: NSSize(width: 1280, height: 780), autosaveName: nil,
                minSize: NSSize(width: 960, height: 640), unifiedToolbar: true),
            activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil, registry: HostedWindows())
        hosted.orderFront = { _ in }
        hosted.isKey = { _ in true }
        hosted.show(EmptyView(), model: nil)
        defer { hosted.close() }
        let window = hosted.window!
        let roomy = NSSize(width: 1000, height: 700)
        #expect(hosted.windowWillResize(window, to: roomy) == roomy)
        let tiny = NSSize(width: 500, height: 300)
        #expect(hosted.windowWillResize(window, to: tiny) == NSSize(width: 960, height: 640))
        #expect(window.toolbar != nil)
        #expect(window.toolbarStyle == .unified)
    }

    /// The pixels of the window's top `height` points, drawn off screen.
    private static func topBand(_ window: NSWindow, height: CGFloat) -> Data? {
        RunLoop.main.run(until: Date().addingTimeInterval(0.4))
        guard let view = window.contentView else { return nil }
        view.layoutSubtreeIfNeeded()
        let band = NSRect(
            x: 0, y: view.isFlipped ? 0 : view.bounds.height - height, width: view.bounds.width, height: height)
        guard let rep = view.bitmapImageRepForCachingDisplay(in: band) else { return nil }
        view.cacheDisplay(in: band, to: rep)
        return rep.bitmapData.map { Data(bytes: $0, count: rep.bytesPerRow * rep.pixelsHigh) }
    }

    /// Clicking an event or an empty slot never moves anything at the top: the toolbar keeps its
    /// full row when the inspector opens (it used to drop to the compact form), and a status
    /// message floats over the grid instead of pushing the day headers down (its background used
    /// to spread up over the toolbar's safe area and blank it).
    @Test func clicksInTheGridNeverMoveTheToolbarOrTheDayHeaders() throws {
        try Self.withDefaults { defaults in
            let cal = Self.calendar()
            let now = try #require(cal.date(from: DateComponents(year: 2026, month: 12, day: 11, hour: 9)))
            let model = Self.model(defaults, now: now)
            let start = Int64(cal.startOfDay(for: now).timeIntervalSince1970)
            model.events = [
                CalendarEventRecord(
                    accountID: 1, calendarID: 1, startSeconds: start + 9 * 3600, endSeconds: start + 10 * 3600,
                    flags: [], response: .accepted, itemKey: "a", title: "Review", calendarName: "Work",
                    colorHex: "#3B82F6", location: "", notes: "", joinURL: "", webURL: "", startDate: "", endDate: "")
            ]
            model.goToToday()
            #expect(CalendarWindowController.windowSpec.contentIgnoresSafeArea)
            var spec = CalendarWindowController.windowSpec
            spec.autosaveName = nil
            let hosted = HostedWindowController(
                spec: spec, activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil,
                registry: HostedWindows())
            hosted.orderFront = { _ in }
            hosted.isKey = { _ in true }
            hosted.show(CalendarWindowView(model: model), model: model)
            defer { hosted.close() }
            let window = try #require(hosted.window)
            let host = try #require(window.contentViewController as? NSHostingController<CalendarWindowView>)
            #expect(host.safeAreaRegions.isEmpty)

            let toolbar = CalendarMetrics.chromeToolbarHeight
            let headers = toolbar + CalendarMetrics.dividerWidth + CalendarMetrics.chromeDayHeaderHeight
            let restingToolbar = try #require(Self.topBand(window, height: toolbar))
            let restingHeaders = try #require(Self.topBand(window, height: headers))

            model.statusMessage = "Connect a writable calendar first."
            #expect(Self.topBand(window, height: headers) == restingHeaders, "a status moved the top")
            model.clearStatusMessage()

            model.selectEvent("a", on: now)
            #expect(model.selectedEvent != nil)
            #expect(Self.topBand(window, height: toolbar) == restingToolbar, "the inspector reflowed the toolbar")
            model.clearSelection()
            #expect(Self.topBand(window, height: headers) == restingHeaders)
        }
    }

    /// The account row, every core page and every extension fit the default Settings window
    /// with nothing half cut at the bottom.
    @Test func everySettingsSidebarRowFitsTheDefaultWindow() {
        let m = SettingsSidebarMetrics.self
        let core = CGFloat(SettingsSidebar.corePages.count)
        let ext = CGFloat(SettingsSidebar.extensionPages.count)
        let rows = core + ext
        let content =
            m.trafficLightClearance + m.accountHeight + m.accountBottomGap + rows * m.rowHeight
            + (rows + 1) * m.rowGap + (m.groupGap - m.rowGap) + m.bottomPad
        #expect(content <= SettingsMetrics.height - 2 * m.inset, "sidebar needs \(content) pt")
    }
}
