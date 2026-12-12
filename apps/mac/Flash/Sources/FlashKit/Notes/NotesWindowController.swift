import AppKit
import FlashCore
import Foundation
import UniformTypeIdentifiers

/// Owns the always-on-top floating Markdown Notes & Tasks window on demand.
/// Allocates zero window or model state until opened, and releases both cleanly on close or shutdown.
@MainActor
public final class NotesWindowController {
    private let hosted: HostedWindowController
    private let core: any CoreClient
    private let scheduler: Scheduler
    private let now: () -> Date
    private let exportHandler: @MainActor (_ suggestedName: String, _ markdown: String) -> Bool

    public private(set) var model: NotesWindowModel?
    /// Remembered pin-on-top preference across window open/close within this session.
    public private(set) var isAlwaysOnTop: Bool = true

    public var isOpen: Bool { hosted.isOpen }
    public var window: NSWindow? { hosted.window }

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
        exportHandler: (@MainActor (_ suggestedName: String, _ markdown: String) -> Bool)? = nil
    ) {
        self.core = core
        self.scheduler = scheduler
        self.now = now
        self.exportHandler = exportHandler ?? Self.defaultSaveMarkdownPanel
        self.hosted = HostedWindowController(
            spec: HostedWindowSpec(
                title: "Flash Notes & Tasks",
                identifier: "flash.notes",
                size: NSSize(width: NotesMetrics.windowWidth, height: NotesMetrics.windowHeight),
                autosaveName: "FlashNotesWindow",
                showsInDock: true
            ),
            activator: activator,
            scheduler: scheduler,
            probe: probe,
            registry: registry
        )
        self.hosted.onClose = { [weak self] in
            self?.model?.flushAutosaveIfNeeded()
            self?.model = nil
        }
    }

    /// Opens or focuses the floating Notes & Tasks window, optionally routing to a note or tab target.
    public func show(target: String = "") {
        let active: NotesWindowModel
        if let existing = model {
            active = existing
        } else {
            active = NotesWindowModel(
                core: core,
                scheduler: scheduler,
                now: now,
                isAlwaysOnTop: isAlwaysOnTop,
                exportHandler: exportHandler
            )
            active.onAlwaysOnTopChanged = { [weak self] floating in
                self?.applyAlwaysOnTop(floating)
            }
            active.onHideWhenSharingChanged = { [weak self] hide in
                self?.applySharing(hide: hide)
            }
            model = active
        }
        active.reloadSettings()
        active.reloadFromCore()
        active.applyOpenTarget(target)
        hosted.show(NotesWindowView(model: active), model: active)
        applyAlwaysOnTop(active.isAlwaysOnTop)
        applySharing(hide: active.hideWhenSharing)
    }

    /// Opens the window on today's note, creating it first when needed.
    public func showDailyNote() {
        show()
        model?.openOrCreateDailyNote()
    }

    /// `[notes]` changed: the open window follows at once.
    public func settingsChanged() {
        guard let model else { return }
        model.reloadSettings()
        applySharing(hide: model.hideWhenSharing)
    }

    /// `.none` keeps the window out of screen sharing and recording where the capturing app honours
    /// it; `.readOnly` is the default.
    func applySharing(hide: Bool) {
        hosted.window?.sharingType = hide ? .none : .readOnly
    }

    /// Toggles the window between `.floating` (Always on Top) and `.normal` level.
    public func setAlwaysOnTop(_ enabled: Bool) {
        model?.setAlwaysOnTop(enabled)
        applyAlwaysOnTop(enabled)
    }

    /// Refreshes the open window when `EventKind::NotesChanged` arrives from the core.
    public func handleNotesChanged() {
        model?.reloadFromCore()
    }

    /// Flushes any pending debounced note edit, closes the window, and drops its model.
    public func close() {
        model?.flushAutosaveIfNeeded()
        hosted.close()
        model = nil
    }

    private func applyAlwaysOnTop(_ floating: Bool) {
        isAlwaysOnTop = floating
        guard let window = hosted.window else { return }
        window.level = floating ? .floating : .normal
        window.collectionBehavior = floating ? [.canJoinAllSpaces, .fullScreenAuxiliary] : []
    }

    /// Presents a native macOS `NSSavePanel` configured for `.md` (`UTType.markdown`) export.
    private static func defaultSaveMarkdownPanel(suggestedName: String, markdown: String) -> Bool {
        let panel = NSSavePanel()
        if let mdType = UTType(filenameExtension: "md") {
            panel.allowedContentTypes = [mdType]
        }
        panel.canCreateDirectories = true
        panel.nameFieldStringValue = suggestedName
        guard panel.runModal() == .OK, let url = panel.url else {
            return false
        }
        do {
            try markdown.write(to: url, atomically: true, encoding: .utf8)
            return true
        } catch {
            return false
        }
    }
}
