import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the on-demand Custom Snap Zones controller stored on `model`.
    public var snapZones: SnapZonesController? {
        get { model.snapZones }
        set { model.snapZones = newValue }
    }

    /// Wires the Custom Snap Zones overlay controller into `AppDelegate`.
    func wireSnapZones(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let storage = KeyValueSnapZonesStorage(store: store)
        let applier: any SnapZonesApplying
        if isRecordMode {
            applier = RecordingSnapZonesApplier()
        } else {
            applier = WindowAccessSnapZonesApplier()
        }
        let zonesController = SnapZonesController(storage: storage, applier: applier)
        if isRecordMode {
            zonesController.presentPanel = { [weak self] _ in
                self?.probe.write("snap_zones shown")
            }
            zonesController.dismissPanel = { [weak self] _ in
                self?.probe.write("snap_zones dismissed")
            }
        }
        zonesController.onStatus = { [weak controller] message in
            controller?.showTransientMessage(message)
        }
        snapZones = zonesController
    }

    /// Hides the launcher panel and opens the Custom Snap Zones preview overlay.
    public func openSnapZones() {
        controller?.hide(.action)
        snapZones?.show()
    }

    /// Dismisses the Custom Snap Zones overlay and releases references on app shutdown.
    func shutdownSnapZones() {
        snapZones?.shutdown()
        snapZones = nil
    }
}
