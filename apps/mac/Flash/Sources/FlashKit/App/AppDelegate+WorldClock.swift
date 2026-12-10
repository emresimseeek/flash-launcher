import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the Floating World Clock & Team Timezone Scrubber Strip controller stored on `model`.
    public var worldClock: WorldClockController? {
        get { model.worldClock }
        set { model.worldClock = newValue }
    }

    /// Wires Floating World Clock Strip HUD into `AppDelegate` with zero timers while hidden.
    func wireWorldClock(controller: LauncherController) {
        let isRecordMode = paths?.switches.recordsSystemCommands == true
        let driver: any WorldClockDriver
        if isRecordMode {
            driver = RecordingWorldClockDriver()
        } else {
            driver = LiveWorldClockDriver()
        }
        let strip = WorldClockController(
            driver: driver,
            copyText: { [weak self] text in
                if isRecordMode {
                    self?.probe.write("world_clock_copy chars=\(text.count)")
                } else {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(text, forType: .string)
                }
            },
            log: services.log
        )
        strip.onStateChange = { [weak self] snapshot in
            self?.model.isWorldClockVisible = snapshot.isShown
            self?.model.worldClockSummary = self?.worldClock?.summaryText ?? WorldClockModel().summaryText
            if isRecordMode {
                let shownFlag = snapshot.isShown ? 1 : 0
                self?.probe.write(
                    "world_clock shown=\(shownFlag) preset=\(snapshot.preset.rawValue) cityCount=\(snapshot.cities.count) scrubMinutes=\(snapshot.scrubOffsetMinutes)"
                )
            }
        }
        strip.onStatus = { [weak controller] text in
            controller?.showTransientMessage(text)
        }
        worldClock = strip
        model.isWorldClockVisible = strip.isShown
        model.worldClockSummary = strip.summaryText
    }

    /// Toggles the Floating World Clock Strip HUD visibility.
    public func toggleWorldClock() {
        _ = worldClock?.toggle()
    }

    /// Copies the formatted team timezone summary (current or scrubbed) to the clipboard.
    public func copyWorldClockTimes() {
        _ = worldClock?.copyTimes()
    }

    /// Switches to a team timezone preset and shows the strip if hidden.
    public func selectWorldClockPreset(_ preset: WorldClockPreset) {
        worldClock?.selectPreset(preset)
        if worldClock?.isShown == false {
            worldClock?.show()
        }
    }

    /// Invalidates refresh timer, hides strip, and clears references on app shutdown.
    func shutdownWorldClock() {
        worldClock?.shutdown()
        worldClock = nil
        model.isWorldClockVisible = false
        model.worldClockSummary = WorldClockModel().summaryText
    }
}
