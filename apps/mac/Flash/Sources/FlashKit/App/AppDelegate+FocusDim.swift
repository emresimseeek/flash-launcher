import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the on-demand Focus Dimmer controller stored on `model`.
    public var focusDim: FocusDimController? {
        get { model.focusDim }
        set { model.focusDim = newValue }
    }

    /// Wires the Focus Dimmer controller into `AppDelegate` and keeps `AppModel` in sync.
    func wireFocusDim() {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let factory: (@MainActor (NSRect) -> any FocusDimSurfaceControlling)?
        if isRecordMode {
            factory = { frame in RecordingFocusDimSurface(frame: frame) }
        } else {
            factory = nil
        }
        let dimmer = FocusDimController(
            surfaceFactory: factory,
            workspaceCenter: services.workspaceCenter
        )
        dimmer.onStateChange = { [weak self] state in
            self?.model.isFocusDimEnabled = state.isEnabled
            self?.model.focusDimSummary = state.statusSummary
        }
        if isRecordMode {
            dimmer.onVisibilityChange = { [weak self] dimmed, screenCount in
                self?.probe.write("focus_dim dimmed=\(dimmed ? 1 : 0) screens=\(screenCount)")
            }
        }
        focusDim = dimmer
        model.isFocusDimEnabled = dimmer.isEnabled
        model.focusDimSummary = dimmer.statusSummary
    }

    /// Toggles Focus Dimmer on or off.
    public func toggleFocusDim() {
        focusDim?.toggle()
    }

    /// Steps Focus Dimmer opacity up (dimmer) or down (brighter).
    public func stepFocusDim(up: Bool) {
        if up {
            focusDim?.stepUp()
        } else {
            focusDim?.stepDown()
        }
    }

    /// Applies a named Focus Dimmer preset and enables dimming if currently off.
    public func applyFocusDimPreset(_ preset: FocusDimPreset) {
        focusDim?.applyPreset(preset)
        if focusDim?.isEnabled == false {
            focusDim?.enable()
        }
    }

    /// Immediately closes all dimming surfaces and removes observers on app shutdown.
    func shutdownFocusDim() {
        focusDim?.shutdown()
        focusDim = nil
        model.isFocusDimEnabled = false
        model.focusDimSummary = FocusDimModel().statusSummary
    }
}
