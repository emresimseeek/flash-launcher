import CoreAudio
import FlashCore
import Foundation

/// Low-level CoreAudio device enumeration and default-device switching; faked in logic tests.
public protocol AudioDeviceHAL: AnyObject, Sendable {
    func allDeviceIDs() -> [AudioObjectID]
    func defaultDevice(output: Bool) -> AudioObjectID?
    func hasStreams(device: AudioObjectID, output: Bool) -> Bool
    func canBeDefault(device: AudioObjectID, output: Bool) -> Bool
    func deviceName(_ device: AudioObjectID) -> String?
    func deviceUID(_ device: AudioObjectID) -> String?
    func transportType(_ device: AudioObjectID) -> UInt32
    func translateUID(_ uid: String) -> AudioObjectID?
    func setDefaultDevice(_ device: AudioObjectID, output: Bool) -> OSStatus
}

/// Live CoreAudio HAL queries; never installs property listeners or polls at idle.
public final class CoreAudioHAL: AudioDeviceHAL {
    private let outputHelper: CoreAudioOutput

    public init(outputHelper: CoreAudioOutput = CoreAudioOutput()) {
        self.outputHelper = outputHelper
    }

    public func allDeviceIDs() -> [AudioObjectID] {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDevices,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var size: UInt32 = 0
        guard
            AudioObjectGetPropertyDataSize(
                AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size
            ) == noErr,
            size > 0
        else { return [] }
        let count = Int(size) / MemoryLayout<AudioObjectID>.size
        var ids = [AudioObjectID](repeating: AudioObjectID(kAudioObjectUnknown), count: count)
        let status = AudioObjectGetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &ids
        )
        return status == noErr ? ids : []
    }

    public func defaultDevice(output: Bool) -> AudioObjectID? {
        if output {
            return outputHelper.defaultOutputDevice()
        }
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
        guard status == noErr, device != AudioObjectID(kAudioObjectUnknown) else { return nil }
        return device
    }

    public func hasStreams(device: AudioObjectID, output: Bool) -> Bool {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyStreams,
            mScope: output ? kAudioObjectPropertyScopeOutput : kAudioObjectPropertyScopeInput,
            mElement: kAudioObjectPropertyElementMain
        )
        var size: UInt32 = 0
        let status = AudioObjectGetPropertyDataSize(device, &address, 0, nil, &size)
        return status == noErr && size > 0
    }

    public func canBeDefault(device: AudioObjectID, output: Bool) -> Bool {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyDeviceCanBeDefaultDevice,
            mScope: output ? kAudioObjectPropertyScopeOutput : kAudioObjectPropertyScopeInput,
            mElement: kAudioObjectPropertyElementMain
        )
        var value: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        let status = AudioObjectGetPropertyData(device, &address, 0, nil, &size, &value)
        return status == noErr && value != 0
    }

    public func deviceName(_ device: AudioObjectID) -> String? {
        copyCFString(device: device, selector: kAudioObjectPropertyName)
    }

    public func deviceUID(_ device: AudioObjectID) -> String? {
        copyCFString(device: device, selector: kAudioDevicePropertyDeviceUID)
    }

    public func transportType(_ device: AudioObjectID) -> UInt32 {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyTransportType,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var value: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        let status = AudioObjectGetPropertyData(device, &address, 0, nil, &size, &value)
        return status == noErr ? value : 0
    }

    public func translateUID(_ uid: String) -> AudioObjectID? {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyTranslateUIDToDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var cfUID: CFString = uid as CFString
        var device = AudioObjectID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        let status = withUnsafePointer(to: &cfUID) { uidPtr in
            AudioObjectGetPropertyData(
                AudioObjectID(kAudioObjectSystemObject),
                &address,
                UInt32(MemoryLayout<CFString>.size),
                uidPtr,
                &size,
                &device
            )
        }
        guard status == noErr, device != AudioObjectID(kAudioObjectUnknown) else { return nil }
        return device
    }

    public func setDefaultDevice(_ device: AudioObjectID, output: Bool) -> OSStatus {
        var address = AudioObjectPropertyAddress(
            mSelector: output
                ? kAudioHardwarePropertyDefaultOutputDevice
                : kAudioHardwarePropertyDefaultInputDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var dev = device
        let size = UInt32(MemoryLayout<AudioObjectID>.size)
        return AudioObjectSetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, size, &dev
        )
    }

    private func copyCFString(device: AudioObjectID, selector: AudioObjectPropertySelector) -> String? {
        var address = AudioObjectPropertyAddress(
            mSelector: selector,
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

/// Lists and switches audio devices; replaced by `RecordingAudioDevices` under `--system-runner record`.
public protocol AudioDeviceController: AnyObject, Sendable {
    func listDevices() -> [AudioDeviceRecord]
    func setDefault(direction: String, uid: String, name: String) -> String?
}

/// Live audio device controller backed by `AudioDeviceHAL`.
public final class AudioDevices: AudioDeviceController {
    private let hal: AudioDeviceHAL
    private let log: LogSink

    public init(hal: AudioDeviceHAL = CoreAudioHAL(), log: LogSink) {
        self.hal = hal
        self.log = log
    }

    public static func mapTransport(_ raw: UInt32) -> AudioTransport {
        switch raw {
        case kAudioDeviceTransportTypeBuiltIn: return .builtIn
        case kAudioDeviceTransportTypeUSB: return .usb
        case kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE: return .bluetooth
        case kAudioDeviceTransportTypeAirPlay: return .airPlay
        case kAudioDeviceTransportTypeHDMI, kAudioDeviceTransportTypeDisplayPort: return .display
        case kAudioDeviceTransportTypeVirtual: return .virtual
        case kAudioDeviceTransportTypeAggregate: return .aggregate
        case kAudioDeviceTransportTypeUnknown: return .unknown
        default: return .other
        }
    }

    public func listDevices() -> [AudioDeviceRecord] {
        let defaultOut = hal.defaultDevice(output: true)
        let defaultIn = hal.defaultDevice(output: false)
        var records: [AudioDeviceRecord] = []
        var seen = Set<String>()
        for id in hal.allDeviceIDs() {
            let canOut = hal.hasStreams(device: id, output: true) && hal.canBeDefault(device: id, output: true)
            let canIn = hal.hasStreams(device: id, output: false) && hal.canBeDefault(device: id, output: false)
            var dirs: AudioDirections = []
            if canOut { dirs.insert(.output) }
            if canIn { dirs.insert(.input) }
            guard !dirs.isEmpty else { continue }
            guard let uid = hal.deviceUID(id), !uid.isEmpty, seen.insert(uid).inserted else { continue }
            guard let name = hal.deviceName(id), !name.isEmpty else { continue }

            var flags: AudioDeviceFlags = []
            if canOut && id == defaultOut { flags.insert(.defaultOutput) }
            if canIn && id == defaultIn { flags.insert(.defaultInput) }

            records.append(
                AudioDeviceRecord(
                    uid: uid,
                    name: name,
                    directions: dirs,
                    transport: Self.mapTransport(hal.transportType(id)),
                    flags: flags
                )
            )
        }
        return records
    }

    public func setDefault(direction: String, uid: String, name: String) -> String? {
        let isOutput = (direction == "output")
        guard let device = hal.translateUID(uid) else {
            log.write(.info, "audio set direction=\(direction) status=missing")
            return "\(name) is no longer connected"
        }
        let status = hal.setDefaultDevice(device, output: isOutput)
        log.write(.info, "audio set direction=\(direction) status=\(status)")
        return status == noErr ? nil : "Could not switch to \(name)"
    }
}

/// Recording twin for `--system-runner record`: lists real devices (read-only) and records switches
/// without mutating system audio defaults.
public final class RecordingAudioDevices: AudioDeviceController {
    private let hal: AudioDeviceHAL
    private let probe: TimingProbe

    public init(hal: AudioDeviceHAL = CoreAudioHAL(), probe: TimingProbe) {
        self.hal = hal
        self.probe = probe
    }

    public func listDevices() -> [AudioDeviceRecord] {
        AudioDevices(hal: hal, log: NullLogSink()).listDevices()
    }

    public func setDefault(direction: String, uid: String, name: String) -> String? {
        let isOutput = (direction == "output")
        let defaultID = hal.defaultDevice(output: isOutput)
        let targetID = hal.translateUID(uid)
        let isCurrent = (defaultID != nil && targetID == defaultID) ? 1 : 0
        if Thread.isMainThread {
            MainActor.assumeIsolated {
                probe.write("audio_set \(direction) current=\(isCurrent)")
            }
        } else {
            Task { @MainActor [probe] in
                probe.write("audio_set \(direction) current=\(isCurrent)")
            }
        }
        return nil
    }
}

private final class NullLogSink: LogSink {
    func write(_ level: LogLevel, _ message: String) {}
}
