import Foundation

/// Coordinates `ReadAloudModel`, the offline speech driver, and the floating HUD capsule.
/// Never logs spoken text; logs counts, playback state, and speaking rate only.
@MainActor
public final class ReadAloudController {
    public let model: ReadAloudModel
    private let driver: any ReadAloudDriver
    private let hud: any ReadAloudHUD
    private let log: LogSink?

    /// Invoked whenever playback state, rate, or active status changes.
    public var onStateChange: (@MainActor (ReadAloudSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner (never contains spoken text).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isActive: Bool {
        model.isActive
    }

    public var state: ReadAloudState {
        model.state
    }

    public var rate: Double {
        model.rate
    }

    public init(
        model: ReadAloudModel = ReadAloudModel(),
        driver: any ReadAloudDriver,
        hud: any ReadAloudHUD,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.hud = hud
        self.log = log

        hud.onTogglePause = { [weak self] in
            self?.togglePause()
        }
        hud.onCycleRate = { [weak self] in
            self?.cycleRate()
        }
        hud.onStop = { [weak self] in
            self?.stop()
        }
    }

    /// Sanitizes and speaks `text` aloud through the configured offline driver.
    @discardableResult
    public func speak(text: String?) -> Bool {
        let started = model.speak(text: text, driver: driver, hud: hud) { [weak self] in
            guard let self else { return }
            let completed = self.model.snapshot()
            self.log?.write(.info, "read_aloud state=finished")
            self.onStateChange?(completed)
        }
        let snap = model.snapshot()
        if started {
            log?.write(
                .info,
                "read_aloud state=speaking chars=\(snap.characterCount) words=\(snap.wordCount) rate=\(snap.rateLabel)"
            )
        } else {
            log?.write(.info, "read_aloud state=idle started=0")
        }
        onStateChange?(snap)
        onStatus?(snap.statusText)
        return started
    }

    /// Toggles between speaking and paused states when active.
    @discardableResult
    public func togglePause() -> Bool {
        let changed = model.togglePause(driver: driver, hud: hud)
        guard changed else { return false }
        let snap = model.snapshot()
        log?.write(.info, "read_aloud state=\(snap.state.rawValue) rate=\(snap.rateLabel)")
        onStateChange?(snap)
        onStatus?(snap.statusText)
        return true
    }

    /// Cycles to the next speaking rate preset (`0.85x -> 1.0x -> 1.25x -> 1.5x -> 2.0x`).
    /// When active, restarts speech immediately at the new rate.
    @discardableResult
    public func cycleRate() -> Double {
        let wasActive = model.isActive
        let savedText = model.currentText
        let newRate = model.cycleRate(hud: hud)
        if wasActive, !savedText.isEmpty {
            _ = speak(text: savedText)
        } else {
            let snap = model.snapshot()
            log?.write(.info, "read_aloud state=\(snap.state.rawValue) rate=\(snap.rateLabel)")
            onStateChange?(snap)
        }
        return newRate
    }

    /// Stops any active speech immediately and hides the floating HUD.
    public func stop() {
        let wasActive = model.isActive
        model.stop(driver: driver, hud: hud)
        let snap = model.snapshot()
        if wasActive {
            log?.write(.info, "read_aloud state=stopped")
            onStatus?("Stopped reading")
        }
        onStateChange?(snap)
    }

    /// Tears down callbacks, stops speech, and hides the HUD on app quit.
    public func shutdown() {
        hud.onTogglePause = nil
        hud.onCycleRate = nil
        hud.onStop = nil
        model.stop(driver: driver, hud: hud)
        onStateChange = nil
        onStatus = nil
    }
}
