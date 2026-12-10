import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the on-demand Menu Bar Mini System Monitor controller stored on `model`.
    public var menuBarMonitor: MenuBarMonitorController? {
        get { model.menuBarMonitor }
        set { model.menuBarMonitor = newValue }
    }

    /// Wires the Menu Bar Mini System Monitor controller into `AppDelegate` and keeps `AppModel` in sync.
    /// Starts disabled (`isEnabled == false`) so idle launches create zero timers and zero status items.
    func wireMenuBarMonitor(controller: LauncherController, statusHost: StatusItemHost) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let presenter: any MenuBarMonitorStatusPresenting
        if isRecordMode {
            presenter = RecordingMenuBarMonitorPresenter()
        } else {
            presenter = StatusHostMenuBarMonitorPresenter(statusHost: statusHost)
        }
        let monitor = MenuBarMonitorController(
            sampler: MacSystemSampler(),
            presenter: presenter,
            scheduler: services.scheduler
        )
        monitor.onStateChange = { [weak self] state in
            self?.model.isMenuBarMonitorEnabled = state.isEnabled
            self?.model.menuBarMonitorMode = state.mode
        }
        monitor.onOpenSystemMonitor = { [weak controller] in
            guard let controller else { return }
            controller.show()
            _ = controller.enterScope(named: "monitor")
        }
        menuBarMonitor = monitor
        model.isMenuBarMonitorEnabled = monitor.isEnabled
        model.menuBarMonitorMode = monitor.mode
    }

    /// Toggles the Menu Bar Mini System Monitor on or off.
    public func toggleMenuBarMonitor() {
        menuBarMonitor?.toggle()
    }

    /// Switches the Menu Bar Mini System Monitor display mode and enables it if currently off.
    public func setMenuBarMonitorMode(_ mode: MenuBarMonitorMode) {
        menuBarMonitor?.setMode(mode)
        if menuBarMonitor?.isEnabled == false {
            menuBarMonitor?.enable()
        }
    }

    /// Immediately stops sampling, removes the transient status bar item, and clears references on shutdown.
    func shutdownMenuBarMonitor() {
        menuBarMonitor?.shutdown()
        menuBarMonitor = nil
        model.isMenuBarMonitorEnabled = false
        model.menuBarMonitorMode = .compact
    }
}
