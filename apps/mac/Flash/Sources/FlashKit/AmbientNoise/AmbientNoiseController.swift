import Foundation

/// Coordinates `AmbientNoiseModel` and `AmbientNoiseDriver` with monotonic sleep-timer ticks
/// and privacy-safe logging (logs `shown`, `playing`, `preset`, `master`, and audio failure counts and codes only).
@MainActor
public final class AmbientNoiseController {
    public let model: AmbientNoiseModel
    private let driver: any AmbientNoiseDriver
    private let nowMs: @MainActor () -> Int64
    private let log: LogSink?

    /// Invoked whenever visibility, playback, preset, mix levels, or sleep countdown changes.
    public var onStateChange: (@MainActor (AmbientNoiseSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner.
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var isPlaying: Bool {
        model.isPlaying
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: AmbientNoiseModel = AmbientNoiseModel(),
        driver: any AmbientNoiseDriver,
        nowMs: @escaping @MainActor () -> Int64 = {
            Int64((ProcessInfo.processInfo.systemUptime * AmbientNoiseMetrics.msPerSecondDouble).rounded())
        },
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.nowMs = nowMs
        self.log = log

        driver.onTogglePlayPause = { [weak self] in _ = self?.togglePlayPause() }
        driver.onSelectPreset = { [weak self] preset in self?.selectPreset(preset) }
        driver.onSetLayerVolume = { [weak self] layer, vol in self?.setLayerVolume(layer, volume: vol) }
        driver.onSetMasterVolume = { [weak self] vol in self?.setMasterVolume(vol) }
        driver.onSelectSleepTimer = { [weak self] timer in self?.selectSleepTimer(timer) }
        driver.onSleepTick = { [weak self] in _ = self?.tickSleepTimer() }
        driver.onClose = { [weak self] in self?.hidePanel() }
        driver.onAudioFailure = { [weak self] failure in self?.handleAudioFailure(failure) }
    }

    /// Toggles the Ambient Focus Noise mini mixer panel visibility (does not stop audio if playing).
    @discardableResult
    public func togglePanel() -> Bool {
        if driver.isShown {
            hidePanel()
            return false
        }
        showPanel()
        return true
    }

    /// Shows the mini mixer panel cleanly.
    public func showPanel() {
        let snap = model.snapshot(isShown: true)
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
    }

    /// Hides the mini mixer panel while preserving background audio if playing.
    public func hidePanel() {
        driver.hidePanel()
        let snap = model.snapshot(isShown: false)
        logState(snap)
        onStateChange?(snap)
    }

    /// Toggles ambient audio playback on or off without forcing the mixer panel open.
    @discardableResult
    public func togglePlayPause() -> Bool {
        let playing = model.togglePlayPause(nowMs: nowMs())
        let snap = model.snapshot(isShown: driver.isShown)
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
        onStatus?(playing ? model.summaryText : "Ambient noise paused")
        return playing
    }

    /// Stops ambient audio playback immediately, tearing down the audio engine.
    public func stop() {
        model.setPlaying(false, nowMs: nowMs())
        driver.stopAudio()
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
    }

    /// Applies one of the 3 studio presets (`Deep Focus`, `Rainy Study`, `Cabin Rumble`).
    public func selectPreset(_ preset: AmbientPreset) {
        model.applyPreset(preset)
        let snap = model.snapshot(isShown: driver.isShown)
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
        onStatus?("Preset: \(preset.title)")
    }

    /// Updates one sound layer's volume (`0...100%`).
    public func setLayerVolume(_ layer: AmbientLayer, volume: Int) {
        model.setLayerVolume(layer, volume: volume)
        let snap = model.snapshot(isShown: driver.isShown)
        driver.showOrUpdate(snapshot: snap)
        onStateChange?(snap)
    }

    /// Updates master output volume (`0...100%`).
    public func setMasterVolume(_ volume: Int) {
        model.setMasterVolume(volume)
        let snap = model.snapshot(isShown: driver.isShown)
        driver.showOrUpdate(snapshot: snap)
        onStateChange?(snap)
    }

    /// Sets the optional auto-stop sleep timer (`Off`, `15m`, `30m`, `60m`).
    public func selectSleepTimer(_ timer: AmbientSleepTimer) {
        model.setSleepTimer(timer, nowMs: nowMs())
        let snap = model.snapshot(isShown: driver.isShown)
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
    }

    /// Advances the auto-stop sleep countdown; stops audio engine when the timer reaches zero.
    @discardableResult
    public func tickSleepTimer() -> AmbientNoiseSnapshot {
        let snap = model.tick(nowMs: nowMs(), isShown: driver.isShown)
        driver.showOrUpdate(snapshot: snap)
        if snap.justAutoStopped {
            logState(snap)
            onStatus?("Ambient sleep timer finished")
        }
        onStateChange?(snap)
        return snap
    }

    /// Unconditionally stops the audio engine, invalidates timers, closes panel, and clears callbacks.
    public func shutdown() {
        driver.onTogglePlayPause = nil
        driver.onSelectPreset = nil
        driver.onSetLayerVolume = nil
        driver.onSetMasterVolume = nil
        driver.onSelectSleepTimer = nil
        driver.onSleepTick = nil
        driver.onClose = nil
        driver.onAudioFailure = nil
        model.setPlaying(false, nowMs: nowMs())
        driver.tearDown()
        onStateChange = nil
        onStatus = nil
    }

    /// The driver gave up restarting the output, so the panel must stop claiming playback.
    private func handleAudioFailure(_ failure: AmbientAudioFailure) {
        log?.write(.warn, "ambient_noise audio_failed=1 attempts=\(failure.attempts) code=\(failure.errorCode)")
        guard model.isPlaying else { return }
        stop()
        onStatus?("Ambient audio unavailable")
    }

    private func logState(_ snap: AmbientNoiseSnapshot) {
        let shownFlag = snap.isShown ? 1 : 0
        let playingFlag = snap.isPlaying ? 1 : 0
        let presetRaw = snap.activePreset?.rawValue ?? "custom"
        log?.write(
            .info,
            "ambient_noise shown=\(shownFlag) playing=\(playingFlag) preset=\(presetRaw) master=\(snap.levels.master)"
        )
    }
}
