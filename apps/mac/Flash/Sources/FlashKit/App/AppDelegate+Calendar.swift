import AppKit
import Dispatch
import FlashCore
import Foundation

/// Identifies which macOS UI host currently owns `native.calendar` form pages and write messages.
public enum NativeCalendarHost: Equatable, Sendable {
    case calendarWindow
    case launcher
}

/// Deterministic host router for `native.calendar` pages, page state updates, and write status
/// messages so opening the launcher or calendar window mid-submit never misroutes replies.
@MainActor
public final class NativeCalendarRouter {
    /// Host owning the currently open `native.calendar` form page, or `nil` if no page is open.
    public private(set) var activePageHost: NativeCalendarHost?
    /// Host that initiated the most recent write/page (consumed by the trailing `showMessage`).
    public private(set) var lastWriteHost: NativeCalendarHost?

    public init() {}

    /// Records that a write action started in `host` (covers non-form writes like Delete/RSVP).
    public func noteWriteStarted(in host: NativeCalendarHost) {
        lastWriteHost = host
    }

    /// Clears ownership when `host` closes or tears down.
    public func clearHost(_ host: NativeCalendarHost) {
        if activePageHost == host {
            activePageHost = nil
        }
        if lastWriteHost == host {
            lastWriteHost = nil
        }
    }

    /// Routes `showPage(pageNo)` for `native.calendar`, returning the target host and an optional
    /// opposite host whose stale form overlay should be cleared locally.
    public func routeShowPage(
        pageNo: UInt32,
        calendarWindowOpen: Bool,
        launcherShown: Bool
    ) -> (target: NativeCalendarHost, clearOpposite: NativeCalendarHost?) {
        if pageNo == 0 {
            let host = activePageHost ?? ((calendarWindowOpen && !launcherShown) ? .calendarWindow : .launcher)
            activePageHost = nil
            return (host, nil)
        }
        let target: NativeCalendarHost = (calendarWindowOpen && !launcherShown) ? .calendarWindow : .launcher
        let opposite: NativeCalendarHost = (target == .calendarWindow) ? .launcher : .calendarWindow
        activePageHost = target
        lastWriteHost = target
        return (target, opposite)
    }

    /// Routes `pageState(pageNo)` for `native.calendar` to the active page owner.
    public func routePageState(
        calendarWindowOpen: Bool,
        launcherShown: Bool
    ) -> NativeCalendarHost {
        if let owner = activePageHost {
            return owner
        }
        return (calendarWindowOpen && !launcherShown) ? .calendarWindow : .launcher
    }

    /// Routes a `native.calendar` `showMessage` to the owner of the in-flight page or write.
    public func routeShowMessage(
        calendarWindowOpen: Bool,
        launcherShown: Bool
    ) -> NativeCalendarHost {
        if let owner = activePageHost {
            return owner
        }
        if let last = lastWriteHost {
            lastWriteHost = nil
            if last == .calendarWindow, calendarWindowOpen {
                return .calendarWindow
            }
            if last == .launcher, launcherShown {
                return .launcher
            }
        }
        return (calendarWindowOpen && !launcherShown) ? .calendarWindow : .launcher
    }
}

extension AppDelegate {
    /// Wires the native Calendar day/week window, menu bar Up Next item, and executor callbacks.
    func wireCalendar(
        core: CoreClient,
        controller: LauncherController,
        executor: ActionExecutor,
        statusHost: StatusItemHost
    ) {
        let openURL: (URL) -> Bool = { [weak self] url in
            if self?.paths?.switches.recordsSystemCommands == true {
                self?.probe.write("open_url \(url.scheme ?? "unknown")")
                return true
            }
            return NSWorkspace.shared.open(url)
        }

        let windowCtrl = CalendarWindowController(
            core: core,
            activator: services.activator,
            scheduler: services.scheduler,
            probe: probe,
            registry: hostedWindows,
            openURL: openURL,
            openSettings: { [weak self] in self?.openSettings(.calendar) },
            openMeetingNote: { [weak self] event in
                self?.openMeetingNoteForCalendarEvent(event)
            }
        )
        windowCtrl.orderFront = services.orderWindow
        windowCtrl.onWriteStarted = { [weak self] in
            self?.model.nativeCalendarRouter.noteWriteStarted(in: .calendarWindow)
        }
        windowCtrl.onWindowClosed = { [weak self] in
            self?.model.nativeCalendarRouter.clearHost(.calendarWindow)
        }
        self.calendarWindow = windowCtrl

        let menuBarCtrl = CalendarMenuBarController(
            core: core,
            host: statusHost,
            openURL: openURL,
            openCalendarWindow: { [weak self] key in self?.openCalendarWindow(focusEventKey: key) },
            openSchedule: { [weak controller] in
                guard let controller else { return }
                controller.show()
                _ = controller.enterScope(named: "calendar")
            }
        )
        self.calendarMenuBar = menuBarCtrl
        menuBarCtrl.refresh()

        executor.onOpenCalendarWindow = { [weak self] key in
            self?.openCalendarWindow(focusEventKey: key)
        }
    }

    public func openCalendarWindow(focusEventKey: String = "") {
        controller?.hide(.action)
        calendarWindow?.show(focusEventKey: focusEventKey)
        calendarMenuBar?.refresh()
    }

    func openMeetingNoteForCalendarEvent(_ event: CalendarEventRecord) {
        guard let core else { return }
        let cal = calendarWindow?.model?.calendar ?? .autoupdatingCurrent
        let template = CalendarCraftHelpers.meetingNoteTemplate(for: event, calendar: cal)
        if let existing = (try? core.notesList())?.first(where: { $0.title == template.title }) {
            openFlashNotesWindow(target: existing.id)
            return
        }
        if let savedID = try? core.notesSave(id: "", title: template.title, body: template.body, pinned: false),
            !savedID.isEmpty
        {
            openFlashNotesWindow(target: savedID)
        } else {
            openFlashNotesWindow(target: "new")
        }
    }

    func panelShownForCalendar() {
        let core = self.core
        DispatchQueue.main.async { [weak self] in
            self?.calendarMenuBar?.refresh()
        }
        guard let core else { return }
        DispatchQueue.global(qos: .utility).async {
            try? core.panelShown()
        }
    }

    func handleCalendarChanged(notices: CalendarNotices) {
        calendarMenuBar?.refresh()
        calendarWindow?.handleCalendarChanged()
        settingsModel?.calendar.reloadAccountsAndCalendars()
        controller?.homeInputsChanged()
        if notices.contains(.openSettings) {
            openSettings(.calendar)
        }
    }

    /// Routes `pluginAction` events, tracking explicit host ownership for `native.calendar` pages
    /// and status messages so opening the opposite surface mid-submit never misroutes replies.
    func routePluginAction(_ action: FlashAction, from pluginID: String) {
        if pluginID == "native.calendar" {
            let calOpen = calendarWindow?.isOpen == true
            let launcherOpen = controller?.isShown == true
            switch action {
            case .showPage(_, let pageNo):
                let routed = model.nativeCalendarRouter.routeShowPage(
                    pageNo: pageNo,
                    calendarWindowOpen: calOpen,
                    launcherShown: launcherOpen
                )
                if let opposite = routed.clearOpposite {
                    clearOppositeCalendarForm(opposite)
                }
                switch routed.target {
                case .calendarWindow:
                    calendarWindow?.handleNativeShowPage(pageNo: pageNo)
                case .launcher:
                    controller?.performPluginAction(action, from: pluginID)
                }
                return
            case .showMessage(let message):
                let target = model.nativeCalendarRouter.routeShowMessage(
                    calendarWindowOpen: calOpen,
                    launcherShown: launcherOpen
                )
                switch target {
                case .calendarWindow:
                    calendarWindow?.handleNativeMessage(message)
                case .launcher:
                    controller?.performPluginAction(action, from: pluginID)
                }
                return
            default:
                break
            }
        }
        controller?.performPluginAction(action, from: pluginID)
    }

    /// Routes `pageState` updates to the explicit owner host for `native.calendar`.
    func routePageState(plugin: String, pageNo: UInt32) {
        if plugin == "native.calendar" {
            let target = model.nativeCalendarRouter.routePageState(
                calendarWindowOpen: calendarWindow?.isOpen == true,
                launcherShown: controller?.isShown == true
            )
            switch target {
            case .calendarWindow:
                calendarWindow?.handleNativePageState(pageNo: pageNo)
            case .launcher:
                controller?.pageHost?.handlePageState(plugin: plugin, pageNo: pageNo)
            }
            return
        }
        controller?.pageHost?.handlePageState(plugin: plugin, pageNo: pageNo)
    }

    private func clearOppositeCalendarForm(_ opposite: NativeCalendarHost) {
        switch opposite {
        case .calendarWindow:
            calendarWindow?.clearDisplayedForm()
        case .launcher:
            if controller?.pageHost?.activePage?.plugin == "native.calendar" {
                controller?.pageHost?.dismissOverlay()
            }
        }
    }

    func shutdownCalendar() {
        calendarMenuBar?.hide()
        calendarMenuBar = nil
        calendarWindow?.close()
        calendarWindow = nil
    }

    /// Calls `hotkeyFired` with the front app set only for the duration of the lookup when the
    /// panel is hidden, clearing immediately afterward so any panel `show()` performed by the
    /// resulting action keeps its own captured front app.
    static func lookupHiddenPanelHotkey(
        core: CoreClient,
        combo: String,
        wasHidden: Bool,
        frontID: String
    ) throws(FlashError) -> FlashAction {
        if wasHidden {
            try? core.setFrontApp(frontID)
        }
        defer {
            if wasHidden {
                try? core.setFrontApp("")
            }
        }
        return try core.hotkeyFired(combo)
    }
}
