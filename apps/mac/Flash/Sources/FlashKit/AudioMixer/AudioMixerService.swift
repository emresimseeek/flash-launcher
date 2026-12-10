import AppKit
import AudioToolbox
import CoreAudio
import Foundation

/// Platform boundary for enumerating CoreAudio devices, switching default routing, adjusting
/// volume/mute, managing live change listeners, and driving the HUD panel.
@MainActor
public protocol AudioMixerDriver: AnyObject {
    var isShown: Bool { get }
    var isListening: Bool { get }
    var onDevicesChangedExternally: (@MainActor () -> Void)? { get set }
    var onSwitchTab: (@MainActor (AudioMixerTab) -> Void)? { get set }
    var onSelectIndex: (@MainActor (Int) -> Void)? { get set }
    var onSetDefault: (@MainActor (UInt32) -> Void)? { get set }
    var onSetVolume: (@MainActor (UInt32, Int) -> Void)? { get set }
    var onToggleMute: (@MainActor (UInt32) -> Void)? { get set }
    var onApplyPreset: (@MainActor (AudioMixerVolumePreset) -> Void)? { get set }
    var onStepVolume: (@MainActor (Int) -> Void)? { get set }
    var onMoveSelection: (@MainActor (Bool) -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func loadDevices() -> AudioMixerDeviceList
    func setDefaultDevice(deviceID: UInt32, isOutput: Bool) -> Bool
    func setVolume(deviceID: UInt32, isOutput: Bool, percent: Int) -> Bool
    func setMuted(deviceID: UInt32, isOutput: Bool, muted: Bool) -> Bool
    func startListening(deviceIDs: [UInt32])
    func stopListening()
    func showOrUpdate(snapshot: AudioMixerSnapshot)
    func hide()
    func tearDown()
}

/// Live CoreAudio + AudioToolbox hardware mixer driver.
/// Installs `AudioObjectAddPropertyListenerBlock` ONLY while the HUD is open and removes every
/// listener immediately via `AudioObjectRemovePropertyListenerBlock` on hide/Esc/shutdown.
@MainActor
public final class LiveAudioMixerDriver: AudioMixerDriver {
    private struct InstalledListener {
        let objectID: AudioObjectID
        let address: AudioObjectPropertyAddress
        let block: AudioObjectPropertyListenerBlock
    }

    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let usesSystemCoreAudio: Bool
    private var overlay: AudioMixerOverlayPanel?
    private var installedListeners: [InstalledListener] = []
    private var virtualListening = false

    /// Exposes the underlying `NSPanel` for zero-resource lifecycle checks (`nil` while hidden).
    public var panel: AudioMixerOverlayPanel? {
        overlay
    }

    public var isShown: Bool {
        overlay?.isShown == true
    }

    public var isListening: Bool {
        usesSystemCoreAudio ? !installedListeners.isEmpty : virtualListening
    }

    public var onDevicesChangedExternally: (@MainActor () -> Void)?
    public var onSwitchTab: (@MainActor (AudioMixerTab) -> Void)?
    public var onSelectIndex: (@MainActor (Int) -> Void)?
    public var onSetDefault: (@MainActor (UInt32) -> Void)?
    public var onSetVolume: (@MainActor (UInt32, Int) -> Void)?
    public var onToggleMute: (@MainActor (UInt32) -> Void)?
    public var onApplyPreset: (@MainActor (AudioMixerVolumePreset) -> Void)?
    public var onStepVolume: (@MainActor (Int) -> Void)?
    public var onMoveSelection: (@MainActor (Bool) -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        usesSystemCoreAudio: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.usesSystemCoreAudio = usesSystemCoreAudio
    }

    public func loadDevices() -> AudioMixerDeviceList {
        guard usesSystemCoreAudio else { return AudioMixerDeviceList() }
        let allIDs = readAllDeviceIDs()
        let defaultOutput = readDefaultDevice(isOutput: true)
        let defaultInput = readDefaultDevice(isOutput: false)

        var outputs: [AudioMixerDevice] = []
        var inputs: [AudioMixerDevice] = []

        for deviceID in allIDs {
            let name = readStringProperty(device: deviceID, selector: kAudioObjectPropertyName) ?? "Audio Device"
            let uid = readStringProperty(device: deviceID, selector: kAudioDevicePropertyDeviceUID) ?? "\(deviceID)"
            let transport = AudioTransportKind.from(coreAudioTransport: readTransportType(deviceID))

            if hasStreams(device: deviceID, isOutput: true), canBeDefault(device: deviceID, isOutput: true) {
                let vol = readVolume(device: deviceID, isOutput: true)
                let mute = readMute(device: deviceID, isOutput: true)
                outputs.append(
                    AudioMixerDevice(
                        deviceID: deviceID,
                        uid: uid,
                        name: name,
                        isOutput: true,
                        transport: transport,
                        isDefault: deviceID == defaultOutput,
                        volumePercent: vol.percent,
                        isVolumeSettable: vol.settable,
                        isMuted: mute.muted,
                        isMuteSettable: mute.settable
                    )
                )
            }

            if hasStreams(device: deviceID, isOutput: false), canBeDefault(device: deviceID, isOutput: false) {
                let vol = readVolume(device: deviceID, isOutput: false)
                let mute = readMute(device: deviceID, isOutput: false)
                inputs.append(
                    AudioMixerDevice(
                        deviceID: deviceID,
                        uid: uid,
                        name: name,
                        isOutput: false,
                        transport: transport,
                        isDefault: deviceID == defaultInput,
                        volumePercent: vol.percent,
                        isVolumeSettable: vol.settable,
                        isMuted: mute.muted,
                        isMuteSettable: mute.settable
                    )
                )
            }
        }

        return AudioMixerDeviceList(outputs: outputs, inputs: inputs)
    }

    public func setDefaultDevice(deviceID: UInt32, isOutput: Bool) -> Bool {
        guard usesSystemCoreAudio else { return false }
        var address = AudioObjectPropertyAddress(
            mSelector: isOutput ? kAudioHardwarePropertyDefaultOutputDevice : kAudioHardwarePropertyDefaultInputDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var target = AudioObjectID(deviceID)
        let byteCount = UInt32(MemoryLayout<AudioObjectID>.size)
        let status = AudioObjectSetPropertyData(
            AudioObjectID(kAudioObjectSystemObject),
            &address,
            0,
            nil,
            byteCount,
            &target
        )
        return status == noErr
    }

    public func setVolume(deviceID: UInt32, isOutput: Bool, percent: Int) -> Bool {
        guard usesSystemCoreAudio else { return false }
        let clamped = AudioMixerModel.clampVolume(percent)
        let scalar = min(
            max(Float32(clamped) / AudioMixerMetrics.volumePercentDivisor, AudioMixerMetrics.volumeScalarMin),
            AudioMixerMetrics.volumeScalarMax
        )
        let scope = isOutput ? kAudioObjectPropertyScopeOutput : kAudioObjectPropertyScopeInput
        let objectID = AudioObjectID(deviceID)

        // 1. Prefer VirtualMainVolume (`AudioToolbox`) when available and settable.
        var virtualAddr = AudioObjectPropertyAddress(
            mSelector: kAudioHardwareServiceDeviceProperty_VirtualMainVolume,
            mScope: scope,
            mElement: kAudioObjectPropertyElementMain
        )
        if isPropertySettable(object: objectID, address: virtualAddr) {
            var value = scalar
            let byteCount = UInt32(MemoryLayout<Float32>.size)
            return AudioObjectSetPropertyData(objectID, &virtualAddr, 0, nil, byteCount, &value) == noErr
        }

        // 2. Fallback to main-element `kAudioDevicePropertyVolumeScalar`.
        var mainAddr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyVolumeScalar,
            mScope: scope,
            mElement: kAudioObjectPropertyElementMain
        )
        if isPropertySettable(object: objectID, address: mainAddr) {
            var value = scalar
            let byteCount = UInt32(MemoryLayout<Float32>.size)
            return AudioObjectSetPropertyData(objectID, &mainAddr, 0, nil, byteCount, &value) == noErr
        }

        // 3. Fallback to stereo channels 1 and 2 so USB/DAC interfaces stay balanced.
        var wroteAny = false
        for channel: UInt32 in [1, 2] {
            var chanAddr = AudioObjectPropertyAddress(
                mSelector: kAudioDevicePropertyVolumeScalar,
                mScope: scope,
                mElement: channel
            )
            if isPropertySettable(object: objectID, address: chanAddr) {
                var value = scalar
                let byteCount = UInt32(MemoryLayout<Float32>.size)
                if AudioObjectSetPropertyData(objectID, &chanAddr, 0, nil, byteCount, &value) == noErr {
                    wroteAny = true
                }
            }
        }
        return wroteAny
    }

    public func setMuted(deviceID: UInt32, isOutput: Bool, muted: Bool) -> Bool {
        guard usesSystemCoreAudio else { return false }
        let scope = isOutput ? kAudioObjectPropertyScopeOutput : kAudioObjectPropertyScopeInput
        let objectID = AudioObjectID(deviceID)
        let elements: [AudioObjectPropertyElement] = [kAudioObjectPropertyElementMain, 1]
        for element in elements {
            var addr = AudioObjectPropertyAddress(
                mSelector: kAudioDevicePropertyMute,
                mScope: scope,
                mElement: element
            )
            if isPropertySettable(object: objectID, address: addr) {
                var value: UInt32 = muted ? 1 : 0
                let byteCount = UInt32(MemoryLayout<UInt32>.size)
                if AudioObjectSetPropertyData(objectID, &addr, 0, nil, byteCount, &value) == noErr {
                    return true
                }
            }
        }
        return false
    }

    public func startListening(deviceIDs: [UInt32]) {
        stopListening()
        guard usesSystemCoreAudio else {
            virtualListening = true
            return
        }

        let systemID = AudioObjectID(kAudioObjectSystemObject)
        let systemSelectors: [AudioObjectPropertySelector] = [
            kAudioHardwarePropertyDevices,
            kAudioHardwarePropertyDefaultOutputDevice,
            kAudioHardwarePropertyDefaultInputDevice,
        ]
        for selector in systemSelectors {
            installListener(
                objectID: systemID,
                address: AudioObjectPropertyAddress(
                    mSelector: selector,
                    mScope: kAudioObjectPropertyScopeGlobal,
                    mElement: kAudioObjectPropertyElementMain
                )
            )
        }

        let uniqueIDs = Set(deviceIDs)
        let deviceSelectors: [AudioObjectPropertySelector] = [
            kAudioHardwareServiceDeviceProperty_VirtualMainVolume,
            kAudioDevicePropertyVolumeScalar,
            kAudioDevicePropertyMute,
        ]
        for devID in uniqueIDs {
            for scope in [kAudioObjectPropertyScopeOutput, kAudioObjectPropertyScopeInput] {
                for selector in deviceSelectors {
                    var addr = AudioObjectPropertyAddress(
                        mSelector: selector,
                        mScope: scope,
                        mElement: kAudioObjectPropertyElementMain
                    )
                    if AudioObjectHasProperty(AudioObjectID(devID), &addr) {
                        installListener(objectID: AudioObjectID(devID), address: addr)
                    }
                }
            }
        }
    }

    public func stopListening() {
        virtualListening = false
        guard !installedListeners.isEmpty else { return }
        for item in installedListeners {
            var addr = item.address
            _ = AudioObjectRemovePropertyListenerBlock(
                item.objectID,
                &addr,
                DispatchQueue.main,
                item.block
            )
        }
        installedListeners.removeAll()
    }

    public func showOrUpdate(snapshot: AudioMixerSnapshot) {
        let hud: AudioMixerOverlayPanel
        if let existing = overlay {
            hud = existing
        } else {
            let created = AudioMixerOverlayPanel(
                screenFrameProvider: screenFrameProvider,
                ordersOnScreen: ordersOnScreen
            )
            created.onSwitchTab = { [weak self] tab in self?.onSwitchTab?(tab) }
            created.onSelectIndex = { [weak self] index in self?.onSelectIndex?(index) }
            created.onSetDefault = { [weak self] id in self?.onSetDefault?(id) }
            created.onSetVolume = { [weak self] id, pct in self?.onSetVolume?(id, pct) }
            created.onToggleMute = { [weak self] id in self?.onToggleMute?(id) }
            created.onApplyPreset = { [weak self] preset in self?.onApplyPreset?(preset) }
            created.onStepVolume = { [weak self] delta in self?.onStepVolume?(delta) }
            created.onMoveSelection = { [weak self] down in self?.onMoveSelection?(down) }
            created.onClose = { [weak self] in self?.onClose?() }
            overlay = created
            hud = created
        }
        hud.showOrUpdate(snapshot: snapshot)
    }

    public func hide() {
        stopListening()
        overlay?.hidePanel()
        overlay?.close()
        overlay = nil
    }

    public func tearDown() {
        hide()
    }

    private func installListener(objectID: AudioObjectID, address: AudioObjectPropertyAddress) {
        var mutableAddress = address
        let block: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
            Task { @MainActor [weak self] in
                self?.onDevicesChangedExternally?()
            }
        }
        let status = AudioObjectAddPropertyListenerBlock(
            objectID,
            &mutableAddress,
            DispatchQueue.main,
            block
        )
        if status == noErr {
            installedListeners.append(
                InstalledListener(objectID: objectID, address: address, block: block)
            )
        }
    }

    private func readAllDeviceIDs() -> [AudioObjectID] {
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDevices,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var byteCount: UInt32 = 0
        guard
            AudioObjectGetPropertyDataSize(
                AudioObjectID(kAudioObjectSystemObject), &addr, 0, nil, &byteCount
            ) == noErr,
            byteCount > 0
        else { return [] }
        let count = Int(byteCount) / MemoryLayout<AudioObjectID>.size
        var ids = [AudioObjectID](repeating: AudioObjectID(kAudioObjectUnknown), count: count)
        let status = AudioObjectGetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &addr, 0, nil, &byteCount, &ids
        )
        return status == noErr ? ids : []
    }

    private func readDefaultDevice(isOutput: Bool) -> AudioObjectID? {
        var addr = AudioObjectPropertyAddress(
            mSelector: isOutput ? kAudioHardwarePropertyDefaultOutputDevice : kAudioHardwarePropertyDefaultInputDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var device = AudioObjectID(kAudioObjectUnknown)
        var byteCount = UInt32(MemoryLayout<AudioObjectID>.size)
        let status = AudioObjectGetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &addr, 0, nil, &byteCount, &device
        )
        guard status == noErr, device != AudioObjectID(kAudioObjectUnknown) else { return nil }
        return device
    }

    private func hasStreams(device: AudioObjectID, isOutput: Bool) -> Bool {
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyStreams,
            mScope: isOutput ? kAudioObjectPropertyScopeOutput : kAudioObjectPropertyScopeInput,
            mElement: kAudioObjectPropertyElementMain
        )
        var byteCount: UInt32 = 0
        return AudioObjectGetPropertyDataSize(device, &addr, 0, nil, &byteCount) == noErr && byteCount > 0
    }

    private func canBeDefault(device: AudioObjectID, isOutput: Bool) -> Bool {
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyDeviceCanBeDefaultDevice,
            mScope: isOutput ? kAudioObjectPropertyScopeOutput : kAudioObjectPropertyScopeInput,
            mElement: kAudioObjectPropertyElementMain
        )
        var flag: UInt32 = 0
        var byteCount = UInt32(MemoryLayout<UInt32>.size)
        return AudioObjectGetPropertyData(device, &addr, 0, nil, &byteCount, &flag) == noErr && flag != 0
    }

    private func readTransportType(_ device: AudioObjectID) -> UInt32 {
        var addr = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyTransportType,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var value: UInt32 = 0
        var byteCount = UInt32(MemoryLayout<UInt32>.size)
        let status = AudioObjectGetPropertyData(device, &addr, 0, nil, &byteCount, &value)
        return status == noErr ? value : 0
    }

    private func readStringProperty(device: AudioObjectID, selector: AudioObjectPropertySelector) -> String? {
        var addr = AudioObjectPropertyAddress(
            mSelector: selector,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var value: Unmanaged<CFString>?
        var byteCount = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        let status = AudioObjectGetPropertyData(device, &addr, 0, nil, &byteCount, &value)
        guard status == noErr, let cf = value?.takeRetainedValue() else { return nil }
        return cf as String
    }

    private func readVolume(device: AudioObjectID, isOutput: Bool) -> (percent: Int, settable: Bool) {
        let scope = isOutput ? kAudioObjectPropertyScopeOutput : kAudioObjectPropertyScopeInput
        let candidates: [AudioObjectPropertyAddress] = [
            AudioObjectPropertyAddress(
                mSelector: kAudioHardwareServiceDeviceProperty_VirtualMainVolume,
                mScope: scope,
                mElement: kAudioObjectPropertyElementMain
            ),
            AudioObjectPropertyAddress(
                mSelector: kAudioDevicePropertyVolumeScalar,
                mScope: scope,
                mElement: kAudioObjectPropertyElementMain
            ),
            AudioObjectPropertyAddress(
                mSelector: kAudioDevicePropertyVolumeScalar,
                mScope: scope,
                mElement: 1
            ),
        ]
        for candidate in candidates {
            var addr = candidate
            guard AudioObjectHasProperty(device, &addr) else { continue }
            var scalar: Float32 = 0
            var byteCount = UInt32(MemoryLayout<Float32>.size)
            guard AudioObjectGetPropertyData(device, &addr, 0, nil, &byteCount, &scalar) == noErr else {
                continue
            }
            let settable = isPropertySettable(object: device, address: candidate)
            let pct = AudioMixerModel.clampVolume(Int((scalar * AudioMixerMetrics.volumePercentDivisor).rounded()))
            return (pct, settable)
        }
        return (AudioMixerMetrics.volumeMaxPercent, false)
    }

    private func readMute(device: AudioObjectID, isOutput: Bool) -> (muted: Bool, settable: Bool) {
        let scope = isOutput ? kAudioObjectPropertyScopeOutput : kAudioObjectPropertyScopeInput
        for element: AudioObjectPropertyElement in [kAudioObjectPropertyElementMain, 1] {
            var addr = AudioObjectPropertyAddress(
                mSelector: kAudioDevicePropertyMute,
                mScope: scope,
                mElement: element
            )
            guard AudioObjectHasProperty(device, &addr) else { continue }
            var raw: UInt32 = 0
            var byteCount = UInt32(MemoryLayout<UInt32>.size)
            guard AudioObjectGetPropertyData(device, &addr, 0, nil, &byteCount, &raw) == noErr else {
                continue
            }
            return (raw != 0, isPropertySettable(object: device, address: addr))
        }
        return (false, false)
    }

    private func isPropertySettable(object: AudioObjectID, address: AudioObjectPropertyAddress) -> Bool {
        var addr = address
        guard AudioObjectHasProperty(object, &addr) else { return false }
        var settable: DarwinBoolean = false
        let status = AudioObjectIsPropertySettable(object, &addr, &settable)
        return status == noErr && settable.boolValue
    }
}

/// Deterministic headless driver for tests and `--system-runner record` runs.
/// Never touches real CoreAudio hardware or system listeners.
@MainActor
public final class RecordingAudioMixerDriver: AudioMixerDriver {
    public struct DefaultCall: Equatable, Sendable {
        public let deviceID: UInt32
        public let isOutput: Bool
    }

    public struct VolumeCall: Equatable, Sendable {
        public let deviceID: UInt32
        public let isOutput: Bool
        public let percent: Int
    }

    public struct MuteCall: Equatable, Sendable {
        public let deviceID: UInt32
        public let isOutput: Bool
        public let muted: Bool
    }

    public var stubOutputs: [AudioMixerDevice]
    public var stubInputs: [AudioMixerDevice]
    public var allowMutations: Bool = true

    public private(set) var isShown: Bool = false
    public private(set) var isListening: Bool = false
    public private(set) var loadCount: Int = 0
    public private(set) var startListeningCount: Int = 0
    public private(set) var stopListeningCount: Int = 0
    public private(set) var showCount: Int = 0
    public private(set) var hideCount: Int = 0
    public private(set) var tearDownCount: Int = 0
    public private(set) var setDefaultCalls: [DefaultCall] = []
    public private(set) var setVolumeCalls: [VolumeCall] = []
    public private(set) var setMuteCalls: [MuteCall] = []
    public private(set) var lastSnapshot: AudioMixerSnapshot?

    public var onDevicesChangedExternally: (@MainActor () -> Void)?
    public var onSwitchTab: (@MainActor (AudioMixerTab) -> Void)?
    public var onSelectIndex: (@MainActor (Int) -> Void)?
    public var onSetDefault: (@MainActor (UInt32) -> Void)?
    public var onSetVolume: (@MainActor (UInt32, Int) -> Void)?
    public var onToggleMute: (@MainActor (UInt32) -> Void)?
    public var onApplyPreset: (@MainActor (AudioMixerVolumePreset) -> Void)?
    public var onStepVolume: (@MainActor (Int) -> Void)?
    public var onMoveSelection: (@MainActor (Bool) -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(stubOutputs: [AudioMixerDevice] = [], stubInputs: [AudioMixerDevice] = []) {
        self.stubOutputs = stubOutputs
        self.stubInputs = stubInputs
    }

    public func loadDevices() -> AudioMixerDeviceList {
        loadCount += 1
        return AudioMixerDeviceList(outputs: stubOutputs, inputs: stubInputs)
    }

    public func setDefaultDevice(deviceID: UInt32, isOutput: Bool) -> Bool {
        setDefaultCalls.append(DefaultCall(deviceID: deviceID, isOutput: isOutput))
        guard allowMutations else { return false }
        if isOutput {
            stubOutputs = stubOutputs.map { dev in
                AudioMixerDevice(
                    deviceID: dev.deviceID,
                    uid: dev.uid,
                    name: dev.name,
                    isOutput: dev.isOutput,
                    transport: dev.transport,
                    isDefault: dev.deviceID == deviceID,
                    volumePercent: dev.volumePercent,
                    isVolumeSettable: dev.isVolumeSettable,
                    isMuted: dev.isMuted,
                    isMuteSettable: dev.isMuteSettable
                )
            }
        } else {
            stubInputs = stubInputs.map { dev in
                AudioMixerDevice(
                    deviceID: dev.deviceID,
                    uid: dev.uid,
                    name: dev.name,
                    isOutput: dev.isOutput,
                    transport: dev.transport,
                    isDefault: dev.deviceID == deviceID,
                    volumePercent: dev.volumePercent,
                    isVolumeSettable: dev.isVolumeSettable,
                    isMuted: dev.isMuted,
                    isMuteSettable: dev.isMuteSettable
                )
            }
        }
        return true
    }

    public func setVolume(deviceID: UInt32, isOutput: Bool, percent: Int) -> Bool {
        let clamped = AudioMixerModel.clampVolume(percent)
        setVolumeCalls.append(VolumeCall(deviceID: deviceID, isOutput: isOutput, percent: clamped))
        guard allowMutations else { return false }
        let update: ([AudioMixerDevice]) -> [AudioMixerDevice] = { list in
            list.map { dev in
                guard dev.deviceID == deviceID else { return dev }
                return AudioMixerDevice(
                    deviceID: dev.deviceID,
                    uid: dev.uid,
                    name: dev.name,
                    isOutput: dev.isOutput,
                    transport: dev.transport,
                    isDefault: dev.isDefault,
                    volumePercent: clamped,
                    isVolumeSettable: dev.isVolumeSettable,
                    isMuted: dev.isMuted,
                    isMuteSettable: dev.isMuteSettable
                )
            }
        }
        if isOutput {
            stubOutputs = update(stubOutputs)
        } else {
            stubInputs = update(stubInputs)
        }
        return true
    }

    public func setMuted(deviceID: UInt32, isOutput: Bool, muted: Bool) -> Bool {
        setMuteCalls.append(MuteCall(deviceID: deviceID, isOutput: isOutput, muted: muted))
        guard allowMutations else { return false }
        let update: ([AudioMixerDevice]) -> [AudioMixerDevice] = { list in
            list.map { dev in
                guard dev.deviceID == deviceID else { return dev }
                return AudioMixerDevice(
                    deviceID: dev.deviceID,
                    uid: dev.uid,
                    name: dev.name,
                    isOutput: dev.isOutput,
                    transport: dev.transport,
                    isDefault: dev.isDefault,
                    volumePercent: dev.volumePercent,
                    isVolumeSettable: dev.isVolumeSettable,
                    isMuted: muted,
                    isMuteSettable: dev.isMuteSettable
                )
            }
        }
        if isOutput {
            stubOutputs = update(stubOutputs)
        } else {
            stubInputs = update(stubInputs)
        }
        return true
    }

    public func startListening(deviceIDs: [UInt32]) {
        isListening = true
        startListeningCount += 1
    }

    public func stopListening() {
        if isListening {
            stopListeningCount += 1
        }
        isListening = false
    }

    public func showOrUpdate(snapshot: AudioMixerSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func hide() {
        stopListening()
        isShown = false
        hideCount += 1
    }

    public func tearDown() {
        stopListening()
        isShown = false
        tearDownCount += 1
    }
}
