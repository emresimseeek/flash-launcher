import Foundation

/// Coordinates Global Mic Mute toggling, CoreAudio state reads, floating LED visibility,
/// and safe unmute-on-shutdown of only the devices Flash itself muted.
@MainActor
public final class MicMuteController {
    public private(set) var model: MicMuteModel
    private let driver: any MicMuteDriver
    private let indicator: any MicMuteIndicator
    private let log: LogSink?
    /// When true (default), `shutdown()` unmutes the devices Flash muted that still read muted.
    public var restoreOnShutdown: Bool
    private var isShutDown = false

    /// Invoked whenever mute state or error changes.
    public var onStateChange: (@MainActor (MicMuteModel) -> Void)?
    /// Optional status banner text (never written to logs).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isMuted: Bool { model.isMuted }
    public var didFlashMute: Bool { model.didFlashMute }

    public init(
        model: MicMuteModel = MicMuteModel(),
        driver: any MicMuteDriver = CoreAudioMicMuteDriver(),
        indicator: any MicMuteIndicator = MicMuteOverlayPanel(),
        log: LogSink? = nil,
        restoreOnShutdown: Bool = true
    ) {
        self.model = model
        self.driver = driver
        self.indicator = indicator
        self.log = log
        self.restoreOnShutdown = restoreOnShutdown
    }

    /// Reads the current default microphone mute state without modifying it.
    @discardableResult
    public func refresh() -> Result<MicMuteState, MicMuteError> {
        let result = driver.readState()
        model.applyRead(result)
        forgetDevicesNoLongerMuted()
        syncIndicator()
        syncObservation()
        onStateChange?(model)
        return result
    }

    /// Toggles the default microphone mute state and updates the floating LED indicator.
    @discardableResult
    public func toggle() -> Result<MicMuteState, MicMuteError> {
        changeMute { !$0.isMuted }
    }

    /// Explicitly sets the default microphone mute state to `muted`.
    @discardableResult
    public func setMuted(_ muted: Bool) -> Result<MicMuteState, MicMuteError> {
        changeMute { _ in muted }
    }

    /// Stops listening, hides the floating LED indicator and restores only the devices Flash muted.
    public func shutdown() {
        isShutDown = true
        driver.stopObserving()
        if restoreOnShutdown {
            restoreFlashMutedDevices()
        }
        indicator.hide()
        onStateChange = nil
        onStatus = nil
    }

    /// Reads the default input first so the write targets the device that was read, even if the default
    /// moves between the two calls.
    private func changeMute(to target: (MicMuteState) -> Bool) -> Result<MicMuteState, MicMuteError> {
        let prior: MicMuteState
        switch driver.readState() {
        case .failure(let error):
            model.applyRead(.failure(error))
            log?.write(.warn, "mic_mute read_failed kind=\(error.logKind) status=\(error.logStatusCode)")
            publishUserChange()
            return .failure(error)
        case .success(let state):
            prior = state
        }

        let muted = target(prior)
        let result = driver.setMuted(muted, deviceID: prior.deviceID)
        model.applySet(result, requestedMuted: muted, wasLiveBefore: !prior.isMuted)
        switch result {
        case .success(let state):
            log?.write(.info, "mic_mute muted=\(state.isMuted ? 1 : 0) status=0")
            // Unmuting ends Flash's mute as a whole, so devices it muted before the default moved come back too.
            if !muted {
                restoreFlashMutedDevices()
            }
        case .failure(let error):
            log?.write(.warn, "mic_mute set_failed kind=\(error.logKind) status=\(error.logStatusCode)")
        }
        publishUserChange()
        return result
    }

    /// Re-reads each device before writing, so one the user unmuted, unplugged or no longer exposes is left
    /// alone. A failed write keeps the device so quit tries again.
    private func restoreFlashMutedDevices() {
        for deviceID in model.flashMutedDeviceIDs.sorted() {
            guard case .success(let current) = driver.readState(deviceID: deviceID), current.isMuted else {
                model.flashMutedDeviceIDs.remove(deviceID)
                continue
            }
            let result = driver.setMuted(false, deviceID: deviceID)
            switch result {
            case .success:
                model.flashMutedDeviceIDs.remove(deviceID)
                if deviceID == model.deviceID {
                    model.applySet(result, requestedMuted: false, wasLiveBefore: false)
                }
            case .failure(let error):
                log?.write(.warn, "mic_mute restore_failed kind=\(error.logKind) status=\(error.logStatusCode)")
            }
        }
    }

    /// Drops devices that now read live or cannot be read: a mute the user puts back on them later is the
    /// user's, and quit must not undo it.
    private func forgetDevicesNoLongerMuted() {
        for deviceID in model.flashMutedDeviceIDs where deviceID != model.deviceID {
            if case .success(let current) = driver.readState(deviceID: deviceID), current.isMuted {
                continue
            }
            model.flashMutedDeviceIDs.remove(deviceID)
        }
    }

    /// Listens only while Flash holds a mute or the LED is up, so an idle Flash keeps zero CoreAudio listeners.
    /// Devices Flash muted stay observed after the default moves, so an outside unmute of them is still seen.
    private func syncObservation() {
        guard !isShutDown, model.didFlashMute || model.isMuted else {
            driver.stopObserving()
            return
        }
        var deviceIDs = model.flashMutedDeviceIDs
        if let current = model.deviceID {
            deviceIDs.insert(current)
        }
        driver.startObserving(deviceIDs: deviceIDs) { [weak self] in
            _ = self?.refresh()
        }
    }

    private func publishUserChange() {
        syncIndicator()
        syncObservation()
        onStateChange?(model)
        onStatus?(model.summaryText)
    }

    private func syncIndicator() {
        if model.hasDevice, model.isMuted {
            indicator.showMuted(label: model.statusLabel)
        } else {
            indicator.hide()
        }
    }
}
