import AppKit
import FlashCore
import Foundation
import SwiftUI
import Testing

@testable import FlashKit

private final class CalendarFakeCore: CoreClient, @unchecked Sendable {
    var settings: [String: String] = [
        "calendar.enabled": "true",
        "calendar.upcoming_minutes": "10",
    ]
    var accounts: [CalendarAccountRecord] = []
    var calendars: [CalendarRecord] = []
    var events: [CalendarEventRecord] = []
    var addedAccounts: [(CalendarProvider, String, String)] = []
    var removedAccountIDs: [UInt64] = []
    var calendarSetCalls: [(UInt64, UInt64, CalendarFlags)] = []
    var eventActionCalls: [(String, String)] = []
    var formSubmitCalls: [(String, UInt32, [String: String])] = []
    var formSuggestCalls: [(String, UInt32, UInt32, String)] = []
    var closedPages: [(String, UInt32)] = []
    var pageCloseNextTop: UInt32 = 0
    var activateCalls: [(UInt64, UInt64, UInt32, Pick)] = []
    var fakeFormRecords: [FormRecord] = []
    var fakePageState: [PageStateRecord] = []
    var throwOnReload = false
    var refreshCalls = 0
    var panelShownCalls = 0

    func setting(_ key: String) throws(FlashError) -> String {
        if let v = settings[key] { return v }
        throw FlashError(kind: .notFound, message: "missing")
    }
    func setSetting(_ key: String, _ value: String) throws(FlashError) {
        settings[key] = value
    }
    func settingDescriptors() throws(FlashError) -> [SettingDescriptor] { [] }
    func appsSync(_ apps: [AppRecord]) throws(FlashError) {}
    func appsChanged(added: [AppRecord], removed: [String]) throws(FlashError) {}
    func rootSearch(_ text: String) throws(FlashError) -> UInt64 { 0 }
    func search(_ text: String, scope: SearchScope) throws(FlashError) -> UInt64 { 0 }
    func search(_ text: String, scope: SearchScope, clipKinds: ClipKinds) throws(FlashError) -> UInt64 { 0 }
    func activate(queryNo: UInt64, blockNo: UInt64, row: UInt32, pick: Pick) throws(FlashError) -> FlashAction {
        activateCalls.append((queryNo, blockNo, row, pick))
        return .none
    }
    func homeBlock(_ request: HomeRequest) throws(FlashError) -> (any RowBlock, HomeSections) {
        throw FlashError(kind: .notFound, message: "")
    }
    func blockSections(queryNo: UInt64, blockNo: UInt64) throws(FlashError) -> BlockSections {
        BlockSections(results: 0, files: 0, fallbacks: 0)
    }
    func fallbackList() throws(FlashError) -> [FallbackEntry] { [] }
    func editFallback(_ itemKey: String, _ edit: FallbackEdit) throws(FlashError) {}
    func rowItemKey(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> String { "" }
    func hotkeyFired(_ combo: String) throws(FlashError) -> FlashAction { .none }
    func hotkeys() throws(FlashError) -> [(combo: String, itemKey: String)] { [] }
    func setHotkey(_ combo: String, for itemKey: String) throws(FlashError) {}
    func removeHotkey(for itemKey: String) throws(FlashError) {}
    func aliases() throws(FlashError) -> [(alias: String, itemKey: String)] { [] }
    func addAlias(_ alias: String, for itemKey: String) throws(FlashError) {}
    func removeAlias(_ alias: String) throws(FlashError) {}
    func quicklinks() throws(FlashError) -> [Quicklink] { [] }
    func addQuicklink(name: String, urlTemplate: String) throws(FlashError) -> Int64 { 0 }
    func updateQuicklink(id: Int64, name: String, urlTemplate: String) throws(FlashError) {}
    func removeQuicklink(id: Int64) throws(FlashError) {}
    func danglingShortcuts() throws(FlashError) -> DanglingShortcuts { DanglingShortcuts(aliases: 0, hotkeys: 0) }
    func clearLearnedHistory() throws(FlashError) {}
    func setPin(_ itemKey: String, at position: UInt32) throws(FlashError) {}
    func removePin(_ itemKey: String) throws(FlashError) {}
    func pins() throws(FlashError) -> [String] { [] }
    func hideSuggestion(_ itemKey: String) throws(FlashError) {}
    func unhideAllSuggestions() throws(FlashError) {}
    func keyTyped(_ key: KeyEvent) throws(FlashError) -> KeyDecision { .none }
    func clipboardChanged(_ content: ClipContent, sourceApp: String?) throws(FlashError) {}
    func clipPayload(id: String) throws(FlashError) -> ClipPayload { ClipPayload(kind: .text) }
    func deleteClip(id: String) throws(FlashError) {}
    func setClipPinned(id: String, pinned: Bool) throws(FlashError) {}
    func clearClips(_ mode: ClipClear) throws(FlashError) -> UInt64 { 0 }
    func snippetList() throws(FlashError) -> [Snippet] { [] }
    func addSnippet(name: String, keyword: String, text: String) throws(FlashError) -> Int64 { 0 }
    func updateSnippet(id: Int64, name: String, keyword: String, text: String) throws(FlashError) {}
    func removeSnippet(id: Int64) throws(FlashError) {}
    func commandList() throws(FlashError) -> [CommandEntry] { [] }
    func rowActionShortcuts() throws(FlashError) -> [RowShortcut] { [] }
    func rowActions(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> [RowAction] { [] }
    func scanFiles() throws(FlashError) {}
    func filesChanged(_ changes: [FileChange], cursor: UInt64) throws(FlashError) -> Int { 0 }
    func indexStatus() throws(FlashError) -> IndexStatus { throw FlashError(kind: .notFound, message: "") }
    func indexRoots() throws(FlashError) -> [IndexRoot] { [] }
    func setBlockedPaths(_ paths: [String]) throws(FlashError) {}
    func setIndexPriority(_ priority: IndexPriority) throws(FlashError) {}
    func pluginSearch(_ text: String, plugin: String) throws(FlashError) -> UInt64 { 0 }
    func plugins() throws(FlashError) -> [InstalledPlugin] { [] }
    func installPlugin(folder: URL) throws(FlashError) {}
    func installBoxPlugin(folder: URL) throws(FlashError) {}
    func installScripts(folder: URL) throws(FlashError) {}
    func removePlugin(_ id: String) throws(FlashError) {}
    func setPluginEnabled(_ id: String, _ isEnabled: Bool) throws(FlashError) {}
    func panelShown() throws(FlashError) { panelShownCalls += 1 }
    func calendarAccounts() throws(FlashError) -> [CalendarAccountRecord] {
        if throwOnReload { throw FlashError(kind: .internal, message: "boom") }
        return accounts
    }
    func calendarList(accountID: UInt64) throws(FlashError) -> [CalendarRecord] {
        accountID == 0 ? calendars : calendars.filter { $0.accountID == accountID }
    }
    func calendarEvents() throws(FlashError) -> [CalendarEventRecord] { events }
    func calendarAccountAdd(provider: CalendarProvider, user: String, password: String) throws(FlashError) {
        addedAccounts.append((provider, user, password))
    }
    func calendarAccountRemove(accountID: UInt64) throws(FlashError) {
        removedAccountIDs.append(accountID)
        accounts.removeAll { $0.accountID == accountID }
    }
    func calendarSet(accountID: UInt64, calendarID: UInt64, flags: CalendarFlags) throws(FlashError) {
        calendarSetCalls.append((accountID, calendarID, flags))
        if let idx = calendars.firstIndex(where: { $0.accountID == accountID && $0.calendarID == calendarID }) {
            let old = calendars[idx]
            calendars[idx] = CalendarRecord(
                accountID: old.accountID,
                calendarID: old.calendarID,
                flags: flags,
                name: old.name,
                colorHex: old.colorHex
            )
        }
    }
    func calendarRefresh() throws(FlashError) { refreshCalls += 1 }
    func calendarEventAction(itemKey: String, op: String) throws(FlashError) {
        eventActionCalls.append((itemKey, op))
    }
    func pageGet(plugin: String, pageNo: UInt32) throws(FlashError) -> (PageInfo, PagePayload) {
        (
            PageInfo(kind: .form, pageNo: pageNo, depth: 1, filter: false, keepMs: 120_000),
            .form(fakeFormRecords)
        )
    }
    func pageClose(plugin: String, pageNo: UInt32) throws(FlashError) -> UInt32 {
        closedPages.append((plugin, pageNo))
        let top = pageCloseNextTop
        pageCloseNextTop = 0
        return top
    }
    func pageState(plugin: String, pageNo: UInt32) throws(FlashError) -> [PageStateRecord] {
        fakePageState
    }
    func formSubmit(plugin: String, pageNo: UInt32, values: [String: String]) throws(FlashError) {
        formSubmitCalls.append((plugin, pageNo, values))
    }
    func formSuggest(plugin: String, pageNo: UInt32, fieldNo: UInt32, text: String) throws(FlashError) {
        formSuggestCalls.append((plugin, pageNo, fieldNo, text))
    }
}

@MainActor
private final class FakeStatusBarItem: StatusItemHandle {
    var title = ""
    var image: NSImage?
    var menu: NSMenu?
    var toolTip: String?
    var autosaveName: String?
}

@MainActor
private final class FakeStatusBar: StatusBarAccess {
    var items: [FakeStatusBarItem] = []

    func makeItem() -> any StatusItemHandle {
        let item = FakeStatusBarItem()
        items.append(item)
        return item
    }

    func removeItem(_ item: any StatusItemHandle) {
        items.removeAll { $0 === item }
    }
}

@MainActor
private final class FakeCalendarActivator: AppActivator {
    var activateCalls = 0
    func activate() { activateCalls += 1 }
    func activateIgnoringOtherApps() {}
    func setRegularPolicy(_ regular: Bool) {}
}

private func utcCalendar() -> Calendar {
    var cal = Calendar(identifier: .gregorian)
    cal.timeZone = TimeZone(secondsFromGMT: 0)!
    cal.firstWeekday = 2  // Monday
    return cal
}

private func sampleEvent(
    key: String,
    calendarID: UInt64 = 10,
    startSec: Int64,
    endSec: Int64,
    title: String = "Standup",
    joinURL: String = "https://zoom.us/j/123456",
    webURL: String = "https://calendar.google.com/event?eid=1",
    flags: CalendarEventFlags = [],
    startDate: String = "",
    endDate: String = ""
) -> CalendarEventRecord {
    CalendarEventRecord(
        accountID: 1,
        calendarID: calendarID,
        startSeconds: startSec,
        endSeconds: endSec,
        flags: flags,
        response: .accepted,
        itemKey: key,
        title: title,
        calendarName: "Work",
        colorHex: "#3B82F6",
        location: "Room A",
        notes: "Agenda item 1",
        joinURL: joinURL,
        webURL: webURL,
        startDate: startDate,
        endDate: endDate
    )
}

@Suite("Calendar Mac UI and Models")
@MainActor
struct CalendarMacTests {
    @Test("overlap layout splits simultaneous events into columns and keeps separate clusters full width")
    func overlapColumnLayout() {
        let cal = utcCalendar()
        let dayStart = Date(timeIntervalSince1970: 1_796_083_200)  // 2026-12-01 00:00Z
        let dayEnd = dayStart.addingTimeInterval(86_400)

        let e1 = sampleEvent(key: "calendar:1", startSec: 1_796_115_600, endSec: 1_796_119_200, title: "09:00-10:00")
        let e2 = sampleEvent(key: "calendar:2", startSec: 1_796_117_400, endSec: 1_796_121_000, title: "09:30-10:30")
        let e3 = sampleEvent(key: "calendar:3", startSec: 1_796_130_000, endSec: 1_796_133_600, title: "13:00-14:00")

        let placed = CalendarLayoutMath.layoutTimedEvents([e1, e2, e3], dayStart: dayStart, dayEnd: dayEnd)
        #expect(placed.count == 3)
        #expect(placed[0].columnCount == 2)
        #expect(placed[1].columnCount == 2)
        #expect(placed[0].columnIndex != placed[1].columnIndex)
        #expect(placed[2].columnCount == 1)
        #expect(placed[2].columnIndex == 0)

        let details = CalendarLayoutMath.formatDetails(e1, calendar: cal)
        #expect(details.contains("09:00-10:00"))
        #expect(details.contains("https://zoom.us/j/123456"))
        #expect(details.contains("Agenda item 1"))
    }

    @Test("window model supports keyboard navigation, view modes, filtering, and HTTPS-only join")
    func windowModelNavigationAndActions() {
        let core = CalendarFakeCore()
        let baseNow = Date(timeIntervalSince1970: 1_796_119_200)  // 2026-12-01 10:00Z
        let ev1 = sampleEvent(key: "calendar:a", calendarID: 10, startSec: 1_796_119_500, endSec: 1_796_121_000)
        let evBadURL = sampleEvent(
            key: "calendar:b", calendarID: 11, startSec: 1_796_122_800, endSec: 1_796_126_400,
            joinURL: "http://insecure.example.test/join"
        )
        core.events = [ev1, evBadURL]

        var openedURLs: [URL] = []
        var copied: [String] = []
        let model = CalendarWindowModel(
            core: core,
            calendar: utcCalendar(),
            now: { baseNow },
            openURL: {
                openedURLs.append($0)
                return true
            },
            copyText: { copied.append($0) }
        )
        model.reloadFromCore()

        #expect(model.viewMode == .week)
        #expect(model.visibleDays.count == 7)
        #expect(model.handleKeyPress("d"))
        #expect(model.viewMode == .day)
        #expect(model.visibleDays.count == 1)

        let dayBefore = model.anchorDate
        #expect(model.handleKeyPress(.rightArrow))
        #expect(model.anchorDate > dayBefore)
        #expect(model.handleKeyPress(.leftArrow))
        #expect(model.anchorDate == dayBefore)
        #expect(model.handleKeyPress("w"))
        #expect(model.viewMode == .week)
        #expect(model.handleKeyPress("t"))
        #expect(model.isToday(model.anchorDate))

        model.toggleCalendarFilter(11)
        #expect(model.filteredEvents.count == 1)

        #expect(model.joinMeeting(ev1) == true)
        #expect(model.joinMeeting(evBadURL) == false)
        #expect(openedURLs.count == 1)
        model.copyMeetingLink(ev1)
        model.copyDetails(ev1)
        #expect(copied.count == 2)
    }

    @Test("window controller opens off-screen, triggers refresh on open, and drops model on close")
    func windowControllerLifecycle() {
        let core = CalendarFakeCore()
        let registry = HostedWindows()
        let activator = FakeCalendarActivator()
        let ctrl = CalendarWindowController(
            core: core,
            activator: activator,
            scheduler: ManualScheduler(),
            probe: nil,
            registry: registry
        )
        var orderedCount = 0
        ctrl.orderFront = { _ in orderedCount += 1 }
        ctrl.isKey = { _ in true }

        ctrl.show()
        #expect(ctrl.isOpen)
        #expect(orderedCount == 1)
        #expect(core.refreshCalls == 1)
        #expect(ctrl.model != nil)

        ctrl.handleCalendarChanged()
        ctrl.close()
        #expect(!ctrl.isOpen)
        #expect(ctrl.model == nil)
    }

    @Test("menu bar controller shows Up Next inside window and hides outside or when disabled")
    func menuBarUpNext() {
        let core = CalendarFakeCore()
        let bar = FakeStatusBar()
        let host = StatusItemHost(bar: bar)
        var currentNow = Date(timeIntervalSince1970: 1_796_119_200)  // 10:00Z
        core.events = [
            sampleEvent(key: "calendar:soon", startSec: 1_796_119_500, endSec: 1_796_121_000, title: "Design Sync")
        ]

        let ctrl = CalendarMenuBarController(core: core, host: host, now: { currentNow })
        ctrl.refresh()
        #expect(host.isShown(key: CalendarMenuBarController.statusItemKey))
        #expect(bar.items.first?.title == "Design Sync · In 5m")

        // Advance past start time into active meeting -> "Now".
        currentNow = Date(timeIntervalSince1970: 1_796_119_600)
        ctrl.refresh()
        #expect(bar.items.first?.title == "Design Sync · Now")

        // Advance past meeting end -> hidden.
        currentNow = Date(timeIntervalSince1970: 1_796_122_000)
        ctrl.refresh()
        #expect(!host.isShown(key: CalendarMenuBarController.statusItemKey))

        // Disabled setting hides even when within window.
        currentNow = Date(timeIntervalSince1970: 1_796_119_200)
        core.settings["calendar.enabled"] = "false"
        ctrl.refresh()
        #expect(!host.isShown(key: CalendarMenuBarController.statusItemKey))
    }

    @Test("settings model clears iCloud password immediately and opens authorizeURL once")
    func settingsModelSecurityAndAuthorizeOnce() {
        let core = CalendarFakeCore()
        core.accounts = [
            CalendarAccountRecord(
                accountID: 1,
                provider: .google,
                state: .authorizing,
                address: "",
                authorizeURL: "https://accounts.google.com/o/oauth2/v2/auth?state=1"
            )
        ]
        var opened: [URL] = []
        let model = CalendarSettingsModel(
            core: core,
            openURL: { opened.append($0) }
        )
        #expect(opened.count == 1)
        // Reloading with the same URL does not open the browser a second time.
        model.reloadAccountsAndCalendars()
        #expect(opened.count == 1)

        // iCloud sheet submits and clears password immediately.
        model.openIcloudSheet()
        model.icloudEmail = "ada@icloud.test"
        model.icloudPassword = "abcd-efgh-ijkl-mnop"
        model.submitIcloudSheet()
        #expect(model.icloudPassword.isEmpty)
        #expect(!model.showingIcloudSheet)
        #expect(core.addedAccounts.count == 1)
        #expect(core.addedAccounts[0].0 == .icloud)

        // Cancelling sheet clears password too.
        model.openIcloudSheet()
        model.icloudPassword = "secret-typed-value"
        model.cancelIcloudSheet()
        #expect(model.icloudPassword.isEmpty)
    }

    @Test("HomeLayout places Up Next header after flash rows and classifies upcoming section")
    func homeLayoutUpNextSection() {
        let sections = HomeSections(
            flashRows: 1,
            pinned: 2,
            suggested: 1,
            commands: 0,
            notices: 0,
            upcoming: 1,
            upcomingValidSeconds: 300
        )
        let layout = HomeLayout(rowCount: 5, sections: sections)
        #expect(
            layout.lines == [
                .row(0),
                .header("Up Next"),
                .row(1),
                .header("Pinned"),
                .row(2),
                .row(3),
                .header("Suggested"),
                .row(4),
            ])
        #expect(layout.section(ofRow: 0) == .flash)
        #expect(layout.section(ofRow: 1) == .upcoming)
        #expect(layout.section(ofRow: 2) == .pinned)
        #expect(layout.section(ofRow: 4) == .suggested)
    }

    @Test("CalendarWindowModel dispatches create, edit, delete, RSVP, and native form lifecycle")
    func windowModelWriteActionsAndNativeFormSheet() {
        let core = CalendarFakeCore()
        core.fakeFormRecords = [
            FormRecord(
                kind: .title, fieldKind: nil, flags: 0, fieldNo: 0, limit: 0, id: "",
                title: "Create Event", value: "", hint: ""),
            FormRecord(
                kind: .submit, fieldKind: nil, flags: 0, fieldNo: 0, limit: 0, id: "",
                title: "Create Event", value: "", hint: ""),
            FormRecord(
                kind: .field, fieldKind: .text, flags: 1, fieldNo: 0, limit: 1024, id: "title",
                title: "Title", value: "Standup", hint: ""),
        ]
        core.fakePageState = [
            PageStateRecord(kind: .error, fieldNo: 0, text: "Enter a title", value: "")
        ]
        let model = CalendarWindowModel(core: core)
        let ev = CalendarEventRecord(
            accountID: 1,
            calendarID: 10,
            startSeconds: 1_796_810_400,
            endSeconds: 1_796_812_200,
            flags: [.recurring, .organizer, .hasAttendees],
            response: .accepted,
            itemKey: "calendar:1122334455667788",
            title: "Design Review",
            calendarName: "Work"
        )
        #expect(ev.canEdit)
        #expect(ev.canDelete)
        #expect(ev.deleteRequiresConfirmation)
        #expect(!ev.canRespond)

        model.openCreateEvent()
        model.openEditEvent(ev, allEvents: false)
        model.openEditEvent(ev, allEvents: true)
        model.deleteEvent(ev, allEvents: false, confirmed: true)
        model.deleteEvent(ev, allEvents: true, confirmed: true)
        model.respondToEvent(ev, response: .tentative)

        #expect(
            core.eventActionCalls.map(\.1) == [
                "create", "edit", "edit-all", "delete-confirmed", "delete-all-confirmed", "tentative",
            ])

        // Native form sheet lifecycle: show -> pageState -> suggest -> submit -> dismiss.
        model.showNativeForm(pageNo: 7)
        #expect(model.activeFormPageNo == 7)
        #expect(model.activeFormModel?.title == "Create Event")
        model.handleNativePageState(pageNo: 7)
        #expect(model.activeFormModel?.errors[0] == "Enter a title")
        model.requestFormSuggest(fieldNo: 10, text: "ali")
        #expect(core.formSuggestCalls.count == 1)
        model.submitActiveForm()
        #expect(core.formSubmitCalls.count == 1)
        #expect(core.formSubmitCalls[0].0 == "native.calendar")
        #expect(core.formSubmitCalls[0].2["title"] == "Standup")
        model.dismissActiveForm()
        #expect(model.activeFormModel == nil)
        #expect(core.closedPages.count == 1)
        model.handleNativeMessage("Event created")
        #expect(model.statusMessage == "Event created")
    }

    @Test("CalendarSettingsModel selects default writable calendar and preserves default on show toggle")
    func settingsModelDefaultCalendarPicker() {
        let core = CalendarFakeCore()
        core.calendars = [
            CalendarRecord(accountID: 1, calendarID: 10, flags: [.shown, .writable, .defaultCalendar], name: "Work"),
            CalendarRecord(accountID: 1, calendarID: 11, flags: [.shown, .writable], name: "Personal"),
            CalendarRecord(accountID: 1, calendarID: 12, flags: [.shown], name: "Holidays"),
        ]
        let model = CalendarSettingsModel(core: core)
        #expect(model.writableCalendars.count == 2)
        #expect(model.defaultCalendarID == 10)

        model.setDefaultCalendar(calendarID: 11)
        #expect(core.calendarSetCalls.last?.1 == 11)
        #expect(core.calendarSetCalls.last?.2 == [.shown, .defaultCalendar])

        model.setCalendarShown(core.calendars[0], shown: false)
        #expect(core.calendarSetCalls.last?.1 == 10)
        #expect(core.calendarSetCalls.last?.2 == [.defaultCalendar])
    }

    @Test("Launcher active form submits on ⌘↵ and restores newTop on Esc")
    func launcherFormAlternateSubmitAndEscapeRestore() {
        let core = CalendarFakeCore()
        core.fakeFormRecords = [
            FormRecord(
                kind: .title, fieldKind: nil, flags: 0, fieldNo: 0, limit: 0, id: "",
                title: "Create Event", value: "", hint: ""),
            FormRecord(
                kind: .submit, fieldKind: nil, flags: 0, fieldNo: 0, limit: 0, id: "",
                title: "Create Event", value: "", hint: ""),
            FormRecord(
                kind: .field, fieldKind: .text, flags: 1, fieldNo: 0, limit: 1024, id: "title",
                title: "Title", value: "Demo", hint: ""),
        ]
        let scheduler = ManualScheduler()
        let log = RecordingLogSink()
        let session = SearchSession(core: core, performer: FakePerformer(), scheduler: scheduler, log: log)
        let deps = LauncherDependencies(
            presenter: FakePresenter(),
            decorations: nil,
            announcer: RecordingAnnouncer(),
            probe: TimingProbe(file: nil),
            log: log,
            scheduler: scheduler,
            notificationCenter: NotificationCenter()
        )
        let controller = LauncherController(session: session, dependencies: deps)
        controller.frontAppName = { nil }
        controller.frontAppInfo = { nil }
        controller.core = core
        controller.pageHost = PluginPageHost(core: core)
        controller.show()

        // Present native calendar form page 2 inside launcher.
        controller.performPluginAction(.showPage(plugin: "native.calendar", pageNo: 2), from: "native.calendar")
        #expect(controller.pageHost?.activePage?.pageNo == 2)

        // ⌘↵ submits the active form instead of activating the hidden list row.
        #expect(controller.panel.perform(.alternate))
        #expect(core.formSubmitCalls.count == 1)
        #expect(core.formSubmitCalls[0].0 == "native.calendar")
        #expect(core.formSubmitCalls[0].1 == 2)
        #expect(core.formSubmitCalls[0].2["title"] == "Demo")
        #expect(core.activateCalls.isEmpty)

        // Esc calls pageClose and restores newTop (page 1) when non-zero.
        core.pageCloseNextTop = 1
        controller.panel.cancelOperation(nil)
        #expect(core.closedPages.count == 1)
        #expect(core.closedPages[0].1 == 2)
        #expect(controller.pageHost?.activePage?.pageNo == 1)

        // Next Esc closes page 1 -> newTop == 0 dismisses overlay completely.
        core.pageCloseNextTop = 0
        controller.panel.cancelOperation(nil)
        #expect(core.closedPages.count == 2)
        #expect(controller.pageHost?.activePage == nil)
    }

    @Test("NativeCalendarRouter preserves owner across launcher open mid-submit and clears opposite host")
    func nativeCalendarHostRoutingAndWindowClose() {
        let router = NativeCalendarRouter()

        // 1. Form opens in Calendar window while launcher is hidden.
        let open = router.routeShowPage(pageNo: 1, calendarWindowOpen: true, launcherShown: false)
        #expect(open.target == .calendarWindow)
        #expect(open.clearOpposite == .launcher)
        #expect(router.activePageHost == .calendarWindow)

        // 2. Launcher opens mid-submit: pageState, showPage(0), and trailing showMessage still go to calendarWindow.
        #expect(router.routePageState(calendarWindowOpen: true, launcherShown: true) == .calendarWindow)
        let close = router.routeShowPage(pageNo: 0, calendarWindowOpen: true, launcherShown: true)
        #expect(close.target == .calendarWindow)
        #expect(router.activePageHost == nil)
        #expect(router.routeShowMessage(calendarWindowOpen: true, launcherShown: true) == .calendarWindow)

        // 3. New form opened from Launcher while Calendar window is also open clears calendarWindow locally.
        let fromLauncher = router.routeShowPage(pageNo: 1, calendarWindowOpen: true, launcherShown: true)
        #expect(fromLauncher.target == .launcher)
        #expect(fromLauncher.clearOpposite == .calendarWindow)

        // 4. Closing CalendarWindowController dismisses any active form in core before dropping model.
        let core = CalendarFakeCore()
        core.fakeFormRecords = [
            FormRecord(
                kind: .title, fieldKind: nil, flags: 0, fieldNo: 0, limit: 0, id: "",
                title: "Edit Event", value: "", hint: "")
        ]
        let ctrl = CalendarWindowController(
            core: core,
            activator: FakeCalendarActivator(),
            scheduler: ManualScheduler(),
            probe: nil,
            registry: HostedWindows()
        )
        ctrl.orderFront = { _ in }
        ctrl.show()
        ctrl.model?.selectEvent("calendar:1234", on: Date())
        ctrl.handleNativeShowPage(pageNo: 5)
        // Presenting a sheet clears popover selection so popover and sheet never conflict.
        #expect(ctrl.model?.selectedEventKey == nil)
        #expect(ctrl.model?.activeFormPageNo == 5)
        ctrl.close()
        #expect(ctrl.model == nil)
        #expect(core.closedPages.count == 1)
        #expect(core.closedPages[0].0 == "native.calendar")
        #expect(core.closedPages[0].1 == 5)
    }

    @Test("CalendarWindowModel preserves fresh write status across reloadFromCore")
    func windowModelStatusMessageLifecycle() {
        let core = CalendarFakeCore()
        let model = CalendarWindowModel(core: core)

        model.handleNativeMessage("Event created")
        #expect(model.statusMessage == "Event created")

        // Subsequent .calendarChanged reload must not wipe the fresh write confirmation.
        model.reloadFromCore()
        #expect(model.statusMessage == "Event created")

        // Explicit dismiss clears it.
        model.clearStatusMessage()
        #expect(model.statusMessage == nil)

        // Load error is shown on reload failure and cleared once reload recovers.
        core.throwOnReload = true
        model.reloadFromCore()
        #expect(model.statusMessage == "Calendar data is unavailable.")
        core.throwOnReload = false
        model.reloadFromCore()
        #expect(model.statusMessage == nil)
    }

    @Test("CalendarSettingsModel auto-enables Calendar when action buttons are invoked while disabled")
    func calendarActionsAutoEnableWhenDisabled() async {
        // 1. Open Calendar Window auto-enables and invokes callback.
        do {
            let core = CalendarFakeCore()
            core.settings["calendar.enabled"] = "false"
            let model = CalendarSettingsModel(core: core)
            var opened = 0
            model.onOpenCalendarWindow = { opened += 1 }
            #expect(!model.isEnabled)
            model.openCalendarWindow()
            #expect(model.isEnabled)
            #expect(core.settings["calendar.enabled"] == "true")
            #expect(opened == 1)
        }

        // 2. Refresh Now (user click with autoEnable: true) auto-enables, while passive refreshNow() does not.
        do {
            let core = CalendarFakeCore()
            core.settings["calendar.enabled"] = "false"
            let model = CalendarSettingsModel(core: core)
            model.refreshNow()
            #expect(!model.isEnabled)
            #expect(core.settings["calendar.enabled"] == "false")

            model.refreshNow(autoEnable: true)
            #expect(model.isEnabled)
            #expect(core.settings["calendar.enabled"] == "true")
            #expect(core.refreshCalls == 2)
        }

        // 3. Connect Apple Calendar auto-enables and triggers connect flow.
        do {
            let core = CalendarFakeCore()
            core.settings["calendar.enabled"] = "false"
            var connectedCalls = 0
            let model = CalendarSettingsModel(
                core: core,
                connectAppleCalendar: {
                    connectedCalls += 1
                    return .success(())
                }
            )
            #expect(!model.isEnabled)
            model.connectAppleCalendar()
            #expect(model.isEnabled)
            #expect(core.settings["calendar.enabled"] == "true")
            let finished = await eventually(2) { connectedCalls == 1 && !model.appleCalendarBusy }
            #expect(finished)
            #expect(model.errorMessage == nil)
        }

        // 4. Add Google Calendar auto-enables and starts OAuth add; Outlook (.microsoft) is ignored.
        do {
            let core = CalendarFakeCore()
            core.settings["calendar.enabled"] = "false"
            let model = CalendarSettingsModel(core: core)
            #expect(!model.isEnabled)
            model.addOAuthAccount(provider: .google)
            #expect(model.isEnabled)
            #expect(core.settings["calendar.enabled"] == "true")
            #expect(core.addedAccounts.count == 1)
            #expect(core.addedAccounts[0].0 == .google)
        }
        do {
            let core = CalendarFakeCore()
            core.settings["calendar.enabled"] = "false"
            let model = CalendarSettingsModel(core: core)
            #expect(!model.isEnabled)
            model.addOAuthAccount(provider: .microsoft)
            #expect(!model.isEnabled)
            #expect(core.addedAccounts.isEmpty)
        }

        // 5. Add iCloud opens sheet and auto-enables.
        do {
            let core = CalendarFakeCore()
            core.settings["calendar.enabled"] = "false"
            let model = CalendarSettingsModel(core: core)
            #expect(!model.isEnabled)
            model.openIcloudSheet()
            #expect(model.isEnabled)
            #expect(core.settings["calendar.enabled"] == "true")
            #expect(model.showingIcloudSheet)
        }
    }
}
