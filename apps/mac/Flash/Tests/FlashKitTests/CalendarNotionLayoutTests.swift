import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// The Notion Calendar pass: clash cascading, the toolbar title against the mini month, the
/// two-letter weekdays, and every Settings page being reachable from the one sidebar.
@Suite("Calendar Notion layout and Settings reachability")
@MainActor
struct CalendarNotionLayoutTests {
    private static let gap = CalendarMetrics.cascadeMinStartGapMinutes

    private static func calendar() -> Calendar {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(secondsFromGMT: 0)!
        cal.locale = Locale(identifier: "en_GB")
        cal.firstWeekday = 2
        return cal
    }

    private static func event(_ key: String, _ startMin: Int, _ endMin: Int) -> CalendarEventRecord {
        let day: Int64 = 1_796_083_200  // 2026-12-01 00:00Z
        return CalendarEventRecord(
            accountID: 1, calendarID: 1, startSeconds: day + Int64(startMin * 60),
            endSeconds: day + Int64(endMin * 60), flags: [], response: .accepted, itemKey: key, title: key,
            calendarName: "Work", colorHex: "#3B82F6", location: "", notes: "", joinURL: "", webURL: "",
            startDate: "", endDate: "")
    }

    private static func positioned(_ events: [CalendarEventRecord]) -> [CalendarPositionedEvent] {
        let start = Date(timeIntervalSince1970: 1_796_083_200)
        return CalendarLayoutMath.layoutTimedEvents(events, dayStart: start, dayEnd: start.addingTimeInterval(86_400))
    }

    @Test func aStaggeredClashCascades() {
        let items = Self.positioned([Self.event("a", 540, 600), Self.event("b", 570, 630)])
        #expect(CalendarLayoutMath.cascadedEventKeys(items, minStartGapMinutes: Self.gap) == ["a", "b"])
    }

    /// 9:00 Daily Standup and 9:15 Hiring Sync: the later card would cover the earlier one's
    /// title, so they share the column side by side instead.
    @Test func aClashCloserThanTheGapSplits() {
        let items = Self.positioned([Self.event("a", 540, 570), Self.event("b", 555, 600)])
        #expect(CalendarLayoutMath.cascadedEventKeys(items, minStartGapMinutes: Self.gap).isEmpty)
        let edge = Self.positioned([Self.event("a", 540, 600), Self.event("b", 540 + Int(Self.gap) - 1, 630)])
        #expect(CalendarLayoutMath.cascadedEventKeys(edge, minStartGapMinutes: Self.gap).isEmpty)
    }

    /// Cards that start together split the column, so neither title is left with a sliver.
    @Test func aSameStartClashSplitsEvenly() {
        let items = Self.positioned([Self.event("a", 540, 570), Self.event("b", 540, 600)])
        #expect(CalendarLayoutMath.cascadedEventKeys(items, minStartGapMinutes: Self.gap).isEmpty)
    }

    /// A 9-10, B 9:30-11, C 10-11: every overlapping pair is far enough apart, so the whole chain
    /// cascades, and C (back in column 0) paints before B.
    @Test func aChainedClashCascadesAsAWhole() {
        let items = Self.positioned([Self.event("a", 540, 600), Self.event("b", 570, 660), Self.event("c", 600, 660)])
        #expect(items.first { $0.event.itemKey == "c" }?.columnIndex == 0)
        #expect(CalendarLayoutMath.cascadedEventKeys(items, minStartGapMinutes: Self.gap) == ["a", "b", "c"])
    }

    /// One tight pair keeps its whole clash split, so a full-width card never sits under a half one.
    @Test func oneTightPairKeepsTheWholeClashSplit() {
        let items = Self.positioned([Self.event("a", 540, 660), Self.event("b", 540, 570), Self.event("c", 600, 630)])
        #expect(CalendarLayoutMath.cascadedEventKeys(items, minStartGapMinutes: Self.gap).isEmpty)
    }

    @Test func aThreeWayClashNeverCascades() {
        let items = Self.positioned([Self.event("a", 540, 660), Self.event("b", 570, 660), Self.event("c", 600, 660)])
        #expect(items.allSatisfy { $0.columnCount == 3 })
        #expect(CalendarLayoutMath.cascadedEventKeys(items, minStartGapMinutes: Self.gap).isEmpty)
    }

    /// The week of Mon 30 Nov - Sun 6 Dec anchored on 1 Dec: the toolbar and the mini month both
    /// name December (the toolbar used to say November from the week's first day).
    @Test func theToolbarAndMiniMonthNameTheSameMonthAcrossAMonthBoundary() {
        let cal = Self.calendar()
        let now = cal.date(from: DateComponents(year: 2026, month: 12, day: 1, hour: 9))!
        let suite = "flash.calendar.notion.test.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = CalendarWindowModel(core: FakeCore(), calendar: cal, defaults: defaults, now: { now })
        model.goToToday()
        #expect(cal.component(.month, from: model.visibleDays.first!) == 11)
        #expect(model.headerTitle == "December 2026")
        #expect(model.headerTitle == model.miniMonthTitle)
        #expect(model.headerMonthYear.month == "December" && model.headerMonthYear.year == "2026")
    }

    @Test func theMiniMonthUsesTwoLetterWeekdaysFromTheFirstWeekday() {
        let suite = "flash.calendar.notion.test.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let model = CalendarWindowModel(core: FakeCore(), calendar: Self.calendar(), defaults: defaults)
        #expect(model.miniMonthWeekdaySymbols == ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"])
    }

    /// The account row, the core rows (Import & Export included) and the extension rows together
    /// reach every Settings page, each from exactly one row.
    @Test func everySettingsPageHasExactlyOneSidebarRow() {
        let rows = [SettingsPage.account] + SettingsSidebar.corePages.map(\.page) + SettingsSidebar.extensionPages
        #expect(Set(rows) == Set(SettingsPage.allCases))
        #expect(rows.count == SettingsPage.allCases.count)
        #expect(SettingsSidebar.corePages.map(\.tab).contains("import-export"))
    }
}
