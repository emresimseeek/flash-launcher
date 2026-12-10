import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Menu Bar Organizer & Auto-Hide Spacer HUD controller stored on `model`.
    public var menuBarOrganizer: MenuBarOrganizerController? {
        get { model.menuBarOrganizer }
        set { model.menuBarOrganizer = newValue }
    }

    /// Wires Menu Bar Organizer into `AppDelegate` (default off -> zero extra status items or timers).
    func wireMenuBarOrganizer(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let usesMemoryStore = paths?.switches.usesMemorySettingsStore == true
        let store: any MenuBarOrganizerStore
        if usesMemoryStore || isRecordMode {
            store = MemoryMenuBarOrganizerStore()
        } else if let dataFolder = paths?.dataFolder {
            store = FileMenuBarOrganizerStore(
                fileURL: dataFolder.appending(path: MenuBarOrganizerMetrics.configFileName)
            )
        } else {
            store = MemoryMenuBarOrganizerStore()
        }

        let driver: any MenuBarOrganizerDriver
        if isRecordMode {
            driver = RecordingMenuBarOrganizerDriver()
        } else {
            driver = LiveMenuBarOrganizerDriver()
        }

        let organizer = MenuBarOrganizerController(
            driver: driver,
            store: store,
            log: services.log
        )
        organizer.onStateChange = { [weak self] snapshot, action in
            self?.model.isMenuBarOrganizerVisible = snapshot.isShown
            self?.model.isMenuBarOrganizerEnabled = snapshot.isEnabled
            self?.model.isMenuBarOrganizerCollapsed = snapshot.isCollapsed
            self?.model.menuBarOrganizerSummary =
                self?.menuBarOrganizer?.summaryText ?? MenuBarOrganizerModel().summaryText
            if isRecordMode {
                let enabledFlag = snapshot.isEnabled ? 1 : 0
                let collapsedFlag = snapshot.isCollapsed ? 1 : 0
                self?.probe.write(
                    "menubar_organizer enabled=\(enabledFlag) collapsed=\(collapsedFlag) style=\(snapshot.dividerStyle.rawValue) auto_hide=\(snapshot.autoRehide.logToken) action=\(action)"
                )
            }
        }
        organizer.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        menuBarOrganizer = organizer
        model.isMenuBarOrganizerVisible = organizer.isShown
        model.isMenuBarOrganizerEnabled = organizer.model.isEnabled
        model.isMenuBarOrganizerCollapsed = organizer.model.isCollapsed
        model.menuBarOrganizerSummary = organizer.summaryText
    }

    /// Toggles the Menu Bar Organizer configuration HUD visibility.
    public func toggleMenuBarOrganizerHud() {
        _ = menuBarOrganizer?.toggleHud()
    }

    /// Toggles Menu Bar Organizer collapse/expand (enables organizer if currently off).
    public func toggleMenuBarOrganizerCollapsed() {
        _ = menuBarOrganizer?.toggleCollapsed()
    }

    /// Toggles Menu Bar Organizer enabled state (disabling removes all extra status items).
    public func toggleMenuBarOrganizerEnabled() {
        _ = menuBarOrganizer?.toggleEnabled()
    }

    /// Unconditionally removes status items, cancels timers, tears down HUD, and clears references.
    func shutdownMenuBarOrganizer() {
        menuBarOrganizer?.shutdown()
        menuBarOrganizer = nil
        model.isMenuBarOrganizerVisible = false
        model.isMenuBarOrganizerEnabled = false
        model.isMenuBarOrganizerCollapsed = false
        model.menuBarOrganizerSummary = MenuBarOrganizerModel().summaryText
    }
}
