import AppKit
import FlashCore
import Foundation

/// Owns the native Notion Calendar-style day/week window on demand; drops the window and model on close.
@MainActor
public final class CalendarWindowController {
    private let hosted: HostedWindowController
    private let core: any CoreClient
    private let openURL: (URL) -> Bool
    private let openSettings: () -> Void
    private let openMeetingNote: (CalendarEventRecord) -> Void
    private let now: () -> Date
    public private(set) var model: CalendarWindowModel?
    /// Invoked whenever a write action starts from inside the Calendar window.
    public var onWriteStarted: (@MainActor () -> Void)?
    /// Invoked after the Calendar window closes and dismisses any open form.
    public var onWindowClosed: (@MainActor () -> Void)?

    public var isOpen: Bool { hosted.isOpen }

    /// The window: a unified toolbar for the traffic lights, and SwiftUI content with no safe
    /// area, because the view draws its own toolbar row under the unified one.
    public static let windowSpec = HostedWindowSpec(
        title: "Calendar",
        identifier: "flash.calendar",
        size: NSSize(width: CalendarMetrics.windowWidth, height: CalendarMetrics.windowHeight),
        // Renamed with the 1280 x 780 default, so a frame saved at the old cramped size is
        // not restored over it.
        autosaveName: "FlashCalendarWindow.v2",
        minSize: NSSize(width: CalendarMetrics.windowMinWidth, height: CalendarMetrics.windowMinHeight),
        unifiedToolbar: true,
        contentIgnoresSafeArea: true,
        showsInDock: true
    )

    public var isKey: @MainActor (NSWindow) -> Bool {
        get { hosted.isKey }
        set { hosted.isKey = newValue }
    }

    public var orderFront: @MainActor (NSWindow) -> Void {
        get { hosted.orderFront }
        set { hosted.orderFront = newValue }
    }

    public init(
        core: any CoreClient,
        activator: AppActivator,
        scheduler: Scheduler,
        probe: TimingProbe?,
        registry: HostedWindows,
        now: @escaping () -> Date = Date.init,
        openURL: @escaping (URL) -> Bool = { NSWorkspace.shared.open($0) },
        openSettings: @escaping () -> Void = {},
        openMeetingNote: @escaping (CalendarEventRecord) -> Void = { _ in }
    ) {
        self.core = core
        self.now = now
        self.openURL = openURL
        self.openSettings = openSettings
        self.openMeetingNote = openMeetingNote
        self.hosted = HostedWindowController(
            spec: Self.windowSpec,
            activator: activator,
            scheduler: scheduler,
            probe: probe,
            registry: registry
        )
        self.hosted.fallbackDelay = SettingsMetrics.activationDelay
        self.hosted.onClose = { [weak self] in
            self?.model?.dismissActiveForm()
            self?.onWindowClosed?()
            self?.model = nil
        }
    }

    /// Opens or focuses the Calendar window, optionally selecting an event by item key.
    /// Triggers one on-demand refresh when opened (never a background timer).
    public func show(focusEventKey: String = "") {
        let active: CalendarWindowModel
        if let existing = model {
            active = existing
        } else {
            active = CalendarWindowModel(
                core: core,
                now: now,
                openURL: openURL,
                openSettings: openSettings,
                openMeetingNote: openMeetingNote
            )
            active.onWriteStarted = { [weak self] in
                self?.onWriteStarted?()
            }
            model = active
        }
        active.reloadFromCore()
        if !focusEventKey.isEmpty {
            active.focusEvent(itemKey: focusEventKey)
        }
        active.requestRefresh()
        hosted.show(CalendarWindowView(model: active), model: active)
    }

    /// Refreshes the open window's event snapshot in RAM when `.calendarChanged` arrives.
    public func handleCalendarChanged() {
        model?.reloadFromCore()
    }

    /// Presents or dismisses a core-owned `native.calendar` form sheet in the Calendar window.
    public func handleNativeShowPage(pageNo: UInt32) {
        model?.showNativeForm(pageNo: pageNo)
    }

    /// Updates form errors, submitting state, or suggestions on the active Calendar window form sheet.
    public func handleNativePageState(pageNo: UInt32) {
        model?.handleNativePageState(pageNo: pageNo)
    }

    /// Displays a calendar write status message in the open Calendar window.
    public func handleNativeMessage(_ message: String) {
        model?.handleNativeMessage(message)
    }

    /// Clears a stale displayed form locally when the opposite host takes over `native.calendar`.
    public func clearDisplayedForm() {
        model?.clearDisplayedForm()
    }

    public func close() {
        model?.dismissActiveForm()
        hosted.close()
        onWindowClosed?()
        model = nil
    }
}
