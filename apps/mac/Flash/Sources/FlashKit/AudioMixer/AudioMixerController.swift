import Foundation

/// Coordinates `AudioMixerModel` and `AudioMixerDriver` with strict zero-idle and privacy rules:
/// installs CoreAudio listeners ONLY while visible, removes all listeners and tears down the panel
/// on hide/Esc/shutdown, enforces read-only hardware volume protection, and logs numeric counts only.
@MainActor
public final class AudioMixerController {
    public let model: AudioMixerModel
    private let driver: any AudioMixerDriver
    private let log: LogSink?

    /// Invoked whenever visibility, active tab, devices, or action state changes.
    public var onStateChange: (@MainActor (AudioMixerSnapshot, String) -> Void)?
    /// Invoked with a short privacy-safe status message (never includes device names or UIDs).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var isListening: Bool {
        driver.isListening
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: AudioMixerModel = AudioMixerModel(),
        driver: any AudioMixerDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.log = log

        driver.onDevicesChangedExternally = { [weak self] in self?.handleExternalChange() }
        driver.onSwitchTab = { [weak self] tab in self?.switchTab(tab) }
        driver.onSelectIndex = { [weak self] idx in self?.selectIndex(idx) }
        driver.onSetDefault = { [weak self] id in _ = self?.setDefaultDevice(deviceID: id) }
        driver.onSetVolume = { [weak self] id, pct in _ = self?.setVolume(deviceID: id, percent: pct) }
        driver.onToggleMute = { [weak self] id in _ = self?.toggleMute(deviceID: id) }
        driver.onApplyPreset = { [weak self] preset in _ = self?.applyPresetToSelected(preset) }
        driver.onStepVolume = { [weak self] delta in _ = self?.stepSelectedVolume(delta: delta) }
        driver.onMoveSelection = { [weak self] down in
            if down {
                _ = self?.selectNext()
            } else {
                _ = self?.selectPrevious()
            }
        }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the Audio Device Mixer HUD open or closed.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Loads current audio devices, installs live listeners while visible, and presents the HUD.
    public func show(tab: AudioMixerTab? = nil) {
        if let tab {
            model.switchTab(tab)
        }
        let list = driver.loadDevices()
        model.applyDevices(list, shown: true)
        let allIDs = (list.outputs + list.inputs).map(\.deviceID)
        driver.startListening(deviceIDs: allIDs)
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        emit(snap, action: "open")
    }

    /// Removes all CoreAudio listeners, destroys the panel, and clears in-memory device lists.
    public func hide() {
        driver.stopListening()
        driver.hide()
        model.clearAndHide()
        let snap = model.snapshot()
        emit(snap, action: "hide")
    }

    /// Switches between Outputs and Inputs tabs.
    public func switchTab(_ tab: AudioMixerTab) {
        model.switchTab(tab)
        guard driver.isShown else { return }
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        emit(snap, action: "tab")
    }

    /// Toggles between Outputs and Inputs tabs.
    public func toggleTab() {
        switchTab(model.activeTab.toggled)
    }

    @discardableResult
    public func selectNext() -> Int {
        let idx = model.selectNext()
        renderIfShown()
        return idx
    }

    @discardableResult
    public func selectPrevious() -> Int {
        let idx = model.selectPrevious()
        renderIfShown()
        return idx
    }

    public func selectIndex(_ index: Int) {
        guard model.selectIndex(index) else { return }
        renderIfShown()
    }

    /// Sets `deviceID` as the system default output or input device for the active tab.
    @discardableResult
    public func setDefaultDevice(deviceID: UInt32) -> Bool {
        guard let target = model.device(withID: deviceID) else { return false }
        let ok = driver.setDefaultDevice(deviceID: deviceID, isOutput: target.isOutput)
        if ok {
            let list = driver.loadDevices()
            model.applyDevices(list, shown: driver.isShown)
            model.setStatus(target.isOutput ? "Default output updated" : "Default input updated")
            let snap = model.snapshot()
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            emit(snap, action: "set_default")
            return true
        }
        model.setStatus("Could not switch default device")
        let snap = model.snapshot()
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: "set_default_failed")
        return false
    }

    /// Sets the currently selected device as default.
    @discardableResult
    public func setDefaultSelected() -> Bool {
        guard let selected = model.selectedDevice else { return false }
        return setDefaultDevice(deviceID: selected.deviceID)
    }

    /// Sets volume (`0...100`) for `deviceID`, refusing read-only hardware devices safely.
    @discardableResult
    public func setVolume(deviceID: UInt32, percent: Int) -> Bool {
        guard let target = model.device(withID: deviceID) else { return false }
        guard target.isVolumeSettable else {
            model.setStatus("Volume is fixed by hardware")
            let snap = model.snapshot()
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            emit(snap, action: "volume_readonly")
            return false
        }
        let clamped = AudioMixerModel.clampVolume(percent)
        let ok = driver.setVolume(deviceID: deviceID, isOutput: target.isOutput, percent: clamped)
        if ok {
            let list = driver.loadDevices()
            model.applyDevices(list, shown: driver.isShown)
            model.setStatus("Volume set to \(clamped)%")
            let snap = model.snapshot()
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            emit(snap, action: "set_volume")
            return true
        }
        model.setStatus("Could not change device volume")
        let snap = model.snapshot()
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: "set_volume_failed")
        return false
    }

    /// Adjusts the currently selected device's volume by `delta` (`±5%` or `±1%`), clamped to `0...100`.
    @discardableResult
    public func stepSelectedVolume(delta: Int) -> Bool {
        guard let selected = model.selectedDevice else { return false }
        guard let nextPercent = AudioMixerModel.steppedVolume(for: selected, delta: delta) else {
            return setVolume(deviceID: selected.deviceID, percent: selected.volumePercent)
        }
        return setVolume(deviceID: selected.deviceID, percent: nextPercent)
    }

    /// Applies a quick volume preset (`Mute`, `25%`, `50%`, `75%`, `100%`) to the selected device.
    @discardableResult
    public func applyPresetToSelected(_ preset: AudioMixerVolumePreset) -> Bool {
        guard let selected = model.selectedDevice else { return false }
        if preset == .mute {
            if selected.isMuteSettable {
                return setMuted(deviceID: selected.deviceID, muted: !selected.isMuted)
            }
            return setVolume(deviceID: selected.deviceID, percent: AudioMixerMetrics.volumeMinPercent)
        }
        return setVolume(deviceID: selected.deviceID, percent: preset.rawValue)
    }

    /// Toggles mute on `deviceID`.
    @discardableResult
    public func toggleMute(deviceID: UInt32) -> Bool {
        guard let target = model.device(withID: deviceID) else { return false }
        return setMuted(deviceID: deviceID, muted: !target.isMuted)
    }

    /// Toggles mute on the currently selected device.
    @discardableResult
    public func toggleMuteSelected() -> Bool {
        guard let selected = model.selectedDevice else { return false }
        return toggleMute(deviceID: selected.deviceID)
    }

    /// Explicitly sets mute state on `deviceID`.
    @discardableResult
    public func setMuted(deviceID: UInt32, muted: Bool) -> Bool {
        guard let target = model.device(withID: deviceID) else { return false }
        guard target.isMuteSettable else {
            model.setStatus("Mute is not supported by this device")
            let snap = model.snapshot()
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            emit(snap, action: "mute_unsupported")
            return false
        }
        let ok = driver.setMuted(deviceID: deviceID, isOutput: target.isOutput, muted: muted)
        if ok {
            let list = driver.loadDevices()
            model.applyDevices(list, shown: driver.isShown)
            model.setStatus(muted ? "Device muted" : "Device unmuted")
            let snap = model.snapshot()
            if driver.isShown {
                driver.showOrUpdate(snapshot: snap)
            }
            emit(snap, action: "toggle_mute")
            return true
        }
        model.setStatus("Could not toggle device mute")
        let snap = model.snapshot()
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: "toggle_mute_failed")
        return false
    }

    /// Reloads device inventory while visible.
    public func refresh() {
        guard driver.isShown else { return }
        let list = driver.loadDevices()
        model.applyDevices(list, shown: true)
        let allIDs = (list.outputs + list.inputs).map(\.deviceID)
        driver.startListening(deviceIDs: allIDs)
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        emit(snap, action: "refresh")
    }

    /// Unconditionally removes listeners, tears down panel, and clears all callbacks on shutdown.
    public func shutdown() {
        driver.onDevicesChangedExternally = nil
        driver.onSwitchTab = nil
        driver.onSelectIndex = nil
        driver.onSetDefault = nil
        driver.onSetVolume = nil
        driver.onToggleMute = nil
        driver.onApplyPreset = nil
        driver.onStepVolume = nil
        driver.onMoveSelection = nil
        driver.onClose = nil
        driver.stopListening()
        driver.tearDown()
        model.clearAndHide()
        onStateChange = nil
        onStatus = nil
    }

    private func handleExternalChange() {
        guard driver.isShown else { return }
        let list = driver.loadDevices()
        model.applyDevices(list, shown: true)
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        emit(snap, action: "external_sync")
    }

    private func renderIfShown() {
        guard driver.isShown else { return }
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        onStateChange?(snap, "select")
    }

    private func emit(_ snap: AudioMixerSnapshot, action: String) {
        let shownFlag = snap.isShown ? 1 : 0
        log?.write(
            .info,
            "audio_mixer shown=\(shownFlag) outputs=\(snap.outputs.count) inputs=\(snap.inputs.count) action=\(action)"
        )
        onStateChange?(snap, action)
    }
}
