import CoreAudio
import Foundation

/// Live CoreAudio driver reading and toggling `kAudioDevicePropertyMute` on input devices.
/// Requires zero Microphone recording permission and never logs device names. It holds CoreAudio listeners only
/// between `startObserving` and `stopObserving`, so an idle Flash keeps none.
@MainActor
public final class CoreAudioMicMuteDriver: MicMuteDriver {
    private struct InstalledListener {
        let objectID: AudioObjectID
        let address: AudioObjectPropertyAddress
        let block: AudioObjectPropertyListenerBlock
    }

    private var defaultInputListener: InstalledListener?
    private var muteListeners: [AudioObjectID: InstalledListener] = [:]
    private var onChange: (@MainActor () -> Void)?

    public init() {}

    public func readState() -> Result<MicMuteState, MicMuteError> {
        guard let device = defaultInputDevice() else {
            return .failure(.noInputDevice)
        }
        return readState(deviceID: device)
    }

    public func readState(deviceID: UInt32) -> Result<MicMuteState, MicMuteError> {
        let device = AudioObjectID(deviceID)
        guard let address = mutePropertyAddress(for: device) else {
            return .failure(.muteUnsupported)
        }
        var mutableAddress = address
        var mutedValue: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        let status = AudioObjectGetPropertyData(device, &mutableAddress, 0, nil, &size, &mutedValue)
        guard status == noErr else {
            return .failure(.osFailure(status))
        }
        let name = readDeviceName(device) ?? "Default Microphone"
        return .success(MicMuteState(isMuted: mutedValue != 0, deviceName: name, deviceID: deviceID))
    }

    public func setMuted(_ muted: Bool, deviceID: UInt32) -> Result<MicMuteState, MicMuteError> {
        let device = AudioObjectID(deviceID)
        guard let address = mutePropertyAddress(for: device) else {
            return .failure(.muteUnsupported)
        }
        var mutableAddress = address
        var isSettable: DarwinBoolean = false
        let settableStatus = AudioObjectIsPropertySettable(device, &mutableAddress, &isSettable)
        guard settableStatus == noErr, isSettable.boolValue else {
            return .failure(.muteUnsupported)
        }

        var value: UInt32 = muted ? 1 : 0
        let size = UInt32(MemoryLayout<UInt32>.size)
        let status = AudioObjectSetPropertyData(device, &mutableAddress, 0, nil, size, &value)
        guard status == noErr else {
            return .failure(.osFailure(status))
        }
        return readState(deviceID: deviceID)
    }

    public func startObserving(deviceIDs: Set<UInt32>, onChange: @escaping @MainActor () -> Void) {
        self.onChange = onChange
        if defaultInputListener == nil {
            defaultInputListener = installListener(
                objectID: AudioObjectID(kAudioObjectSystemObject),
                address: AudioObjectPropertyAddress(
                    mSelector: kAudioHardwarePropertyDefaultInputDevice,
                    mScope: kAudioObjectPropertyScopeGlobal,
                    mElement: kAudioObjectPropertyElementMain
                )
            )
        }
        let staleDevices = muteListeners.keys.filter { !deviceIDs.contains($0) }
        for device in staleDevices {
            if let listener = muteListeners.removeValue(forKey: device) {
                removeListener(listener)
            }
        }
        for device in deviceIDs where muteListeners[device] == nil {
            // Same element as the reads and writes, so a device with only a channel 1 mute is still heard.
            guard let address = mutePropertyAddress(for: device) else { continue }
            muteListeners[device] = installListener(objectID: device, address: address)
        }
    }

    public func stopObserving() {
        onChange = nil
        if let listener = defaultInputListener {
            removeListener(listener)
            defaultInputListener = nil
        }
        for listener in muteListeners.values {
            removeListener(listener)
        }
        muteListeners.removeAll()
    }

    private func installListener(
        objectID: AudioObjectID,
        address: AudioObjectPropertyAddress
    ) -> InstalledListener? {
        var mutableAddress = address
        let block: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
            Task { @MainActor [weak self] in
                self?.onChange?()
            }
        }
        let status = AudioObjectAddPropertyListenerBlock(
            objectID,
            &mutableAddress,
            DispatchQueue.main,
            block
        )
        guard status == noErr else { return nil }
        return InstalledListener(objectID: objectID, address: address, block: block)
    }

    private func removeListener(_ listener: InstalledListener) {
        var address = listener.address
        _ = AudioObjectRemovePropertyListenerBlock(
            listener.objectID,
            &address,
            DispatchQueue.main,
            listener.block
        )
    }

    private func defaultInputDevice() -> AudioObjectID? {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDefaultInputDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var device = AudioObjectID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        let status = AudioObjectGetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &device
        )
        guard status == noErr, device != AudioObjectID(kAudioObjectUnknown) else {
            return nil
        }
        return device
    }

    /// Probes `kAudioDevicePropertyMute` on the input scope (main element first, then channel 1).
    private func mutePropertyAddress(for device: AudioObjectID) -> AudioObjectPropertyAddress? {
        let elements: [AudioObjectPropertyElement] = [kAudioObjectPropertyElementMain, 1]
        for element in elements {
            var address = AudioObjectPropertyAddress(
                mSelector: kAudioDevicePropertyMute,
                mScope: kAudioObjectPropertyScopeInput,
                mElement: element
            )
            if AudioObjectHasProperty(device, &address) {
                return address
            }
        }
        return nil
    }

    private func readDeviceName(_ device: AudioObjectID) -> String? {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioObjectPropertyName,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var value: Unmanaged<CFString>?
        var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        let status = AudioObjectGetPropertyData(device, &address, 0, nil, &size, &value)
        guard status == noErr, let cf = value?.takeRetainedValue() else { return nil }
        return cf as String
    }
}

/// Headless in-memory driver used in logic tests and `--system-runner record` runs. It keeps a table of devices
/// and a current default, and calls the observer synchronously where CoreAudio would notify a listener.
@MainActor
public final class RecordingMicMuteDriver: MicMuteDriver {
    public var deviceName: String
    public var forcedReadError: MicMuteError?
    public var forcedSetError: MicMuteError?
    public private(set) var defaultDeviceID: UInt32
    public private(set) var mutedByDevice: [UInt32: Bool]
    public private(set) var readCount = 0
    public private(set) var setCalls: [Bool] = []
    public private(set) var setDeviceIDs: [UInt32] = []
    public private(set) var observedDeviceIDs: Set<UInt32> = []
    private var onChange: (@MainActor () -> Void)?

    public var isMuted: Bool {
        get { mutedByDevice[defaultDeviceID] ?? false }
        set { mutedByDevice[defaultDeviceID] = newValue }
    }

    public var isObserving: Bool {
        onChange != nil
    }

    public init(isMuted: Bool = false, deviceName: String = "Studio Mic", deviceID: UInt32 = 1) {
        self.deviceName = deviceName
        self.defaultDeviceID = deviceID
        self.mutedByDevice = [deviceID: isMuted]
    }

    public func readState() -> Result<MicMuteState, MicMuteError> {
        readState(deviceID: defaultDeviceID)
    }

    public func readState(deviceID: UInt32) -> Result<MicMuteState, MicMuteError> {
        readCount += 1
        if let forcedReadError {
            return .failure(forcedReadError)
        }
        guard let muted = mutedByDevice[deviceID] else {
            return .failure(.noInputDevice)
        }
        return .success(MicMuteState(isMuted: muted, deviceName: deviceName, deviceID: deviceID))
    }

    /// Does not notify the observer: CoreAudio reports Flash's own write later, on the main queue, and the
    /// controller only re-reads the same state then.
    public func setMuted(_ muted: Bool, deviceID: UInt32) -> Result<MicMuteState, MicMuteError> {
        setCalls.append(muted)
        setDeviceIDs.append(deviceID)
        if let forcedSetError {
            return .failure(forcedSetError)
        }
        guard mutedByDevice[deviceID] != nil else {
            return .failure(.noInputDevice)
        }
        mutedByDevice[deviceID] = muted
        return readState(deviceID: deviceID)
    }

    public func startObserving(deviceIDs: Set<UInt32>, onChange: @escaping @MainActor () -> Void) {
        observedDeviceIDs = deviceIDs
        self.onChange = onChange
    }

    public func stopObserving() {
        observedDeviceIDs = []
        onChange = nil
    }

    /// Plugs in a device without notifying: a new device alone does not change the default input.
    public func addDevice(_ deviceID: UInt32, isMuted: Bool) {
        mutedByDevice[deviceID] = isMuted
    }

    /// Makes `deviceID` the default input and notifies the way the system default-input listener does.
    public func switchDefault(to deviceID: UInt32) {
        defaultDeviceID = deviceID
        onChange?()
    }

    /// Changes a device's mute from outside Flash; notifies only when that device's mute is observed.
    public func setMutedOutside(_ muted: Bool, deviceID: UInt32) {
        mutedByDevice[deviceID] = muted
        if observedDeviceIDs.contains(deviceID) {
            onChange?()
        }
    }
}
