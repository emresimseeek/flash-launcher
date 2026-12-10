import CoreAudio
import Foundation

/// Low-level CoreAudio queries for the default output device; faked in logic tests.
public protocol AudioOutput: AnyObject, Sendable {
    func defaultOutputDevice() -> AudioObjectID?
    func isVolumeSettable(device: AudioObjectID, element: AudioObjectPropertyElement) -> Bool
    func volume(device: AudioObjectID, element: AudioObjectPropertyElement) -> Float32?
    func setVolume(_ value: Float32, device: AudioObjectID, element: AudioObjectPropertyElement) -> OSStatus
    func preferredStereoChannels(device: AudioObjectID) -> (AudioObjectPropertyElement, AudioObjectPropertyElement)?
    func isMuteSettable(device: AudioObjectID) -> Bool
    func isMuted(device: AudioObjectID) -> Bool?
    func setMuted(_ muted: Bool, device: AudioObjectID) -> OSStatus
}

/// Live `AudioOutput` backed by CoreAudio HAL properties.
public final class CoreAudioOutput: AudioOutput {
    public init() {}

    public func defaultOutputDevice() -> AudioObjectID? {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioHardwarePropertyDefaultOutputDevice,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain)
        var device = AudioObjectID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        let status = AudioObjectGetPropertyData(
            AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &device)
        guard status == noErr, device != AudioObjectID(kAudioObjectUnknown) else { return nil }
        return device
    }

    public func isVolumeSettable(device: AudioObjectID, element: AudioObjectPropertyElement) -> Bool {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyVolumeScalar,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: element)
        var settable: DarwinBoolean = false
        let status = AudioObjectIsPropertySettable(device, &address, &settable)
        return status == noErr && settable.boolValue
    }

    public func volume(device: AudioObjectID, element: AudioObjectPropertyElement) -> Float32? {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyVolumeScalar,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: element)
        var value: Float32 = 0
        var size = UInt32(MemoryLayout<Float32>.size)
        let status = AudioObjectGetPropertyData(device, &address, 0, nil, &size, &value)
        return status == noErr ? value : nil
    }

    public func setVolume(_ value: Float32, device: AudioObjectID, element: AudioObjectPropertyElement) -> OSStatus {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyVolumeScalar,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: element)
        var level = value
        let size = UInt32(MemoryLayout<Float32>.size)
        return AudioObjectSetPropertyData(device, &address, 0, nil, size, &level)
    }

    public func preferredStereoChannels(
        device: AudioObjectID
    ) -> (AudioObjectPropertyElement, AudioObjectPropertyElement)? {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyPreferredChannelsForStereo,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: kAudioObjectPropertyElementMain)
        var channels: [UInt32] = [0, 0]
        var size = UInt32(MemoryLayout<UInt32>.size * 2)
        let status = AudioObjectGetPropertyData(device, &address, 0, nil, &size, &channels)
        guard status == noErr else { return nil }
        return (channels[0], channels[1])
    }

    public func isMuteSettable(device: AudioObjectID) -> Bool {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyMute,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: kAudioObjectPropertyElementMain)
        var settable: DarwinBoolean = false
        let status = AudioObjectIsPropertySettable(device, &address, &settable)
        return status == noErr && settable.boolValue
    }

    public func isMuted(device: AudioObjectID) -> Bool? {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyMute,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: kAudioObjectPropertyElementMain)
        var value: UInt32 = 0
        var size = UInt32(MemoryLayout<UInt32>.size)
        let status = AudioObjectGetPropertyData(device, &address, 0, nil, &size, &value)
        return status == noErr ? (value != 0) : nil
    }

    public func setMuted(_ muted: Bool, device: AudioObjectID) -> OSStatus {
        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyMute,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: kAudioObjectPropertyElementMain)
        var value: UInt32 = muted ? 1 : 0
        let size = UInt32(MemoryLayout<UInt32>.size)
        return AudioObjectSetPropertyData(device, &address, 0, nil, size, &value)
    }
}

/// Steps output volume and flips mute through `AudioOutput`, preserving stereo balance on devices
/// without a settable main volume element.
public struct AudioVolumeController: Sendable {
    /// Sixteen presses span silent to full, so any level is a few presses away.
    public static let volumeStepScalar: Float32 = 1.0 / 16.0

    public static let noVolumeText = "This output's volume can't be changed"
    public static let noMuteText = "This output has no mute control"

    private let output: AudioOutput

    public init(output: AudioOutput) {
        self.output = output
    }

    public func volumeUp() -> (failure: String?, status: OSStatus) {
        stepVolume(delta: Self.volumeStepScalar, clearMute: true)
    }

    public func volumeDown() -> (failure: String?, status: OSStatus) {
        stepVolume(delta: -Self.volumeStepScalar, clearMute: false)
    }

    public func toggleMute() -> (failure: String?, status: OSStatus) {
        guard let device = output.defaultOutputDevice(), output.isMuteSettable(device: device),
            let muted = output.isMuted(device: device)
        else {
            return (Self.noMuteText, kAudioHardwareUnsupportedOperationError)
        }
        let status = output.setMuted(!muted, device: device)
        return (status == noErr ? nil : Self.noMuteText, status)
    }

    /// Reads the current default output device's scalar volume (`0.0...1.0`), or `nil` if unavailable.
    public func currentVolumeScalar() -> Float32? {
        guard let device = output.defaultOutputDevice() else { return nil }
        let main = AudioObjectPropertyElement(kAudioObjectPropertyElementMain)
        if let value = output.volume(device: device, element: main) {
            return min(max(value, 0), 1)
        }
        guard let (left, right) = output.preferredStereoChannels(device: device) else { return nil }
        let lVal = output.volume(device: device, element: left)
        let rVal = output.volume(device: device, element: right)
        switch (lVal, rVal) {
        case (let l?, let r?): return min(max((l + r) * 0.5, 0), 1)
        case (let l?, nil): return min(max(l, 0), 1)
        case (nil, let r?): return min(max(r, 0), 1)
        case (nil, nil): return nil
        }
    }

    /// Reads whether the current default output device is muted.
    public func isMuted() -> Bool {
        guard let device = output.defaultOutputDevice() else { return false }
        return output.isMuted(device: device) ?? false
    }

    /// Sets the default output device volume to an absolute scalar (`0.0...1.0`).
    @discardableResult
    public func setAbsoluteVolume(_ rawValue: Float32) -> (failure: String?, status: OSStatus) {
        let target = min(max(rawValue, 0), 1)
        guard let device = output.defaultOutputDevice() else {
            return (Self.noVolumeText, kAudioHardwareUnknownPropertyError)
        }
        let main = AudioObjectPropertyElement(kAudioObjectPropertyElementMain)
        if output.isVolumeSettable(device: device, element: main) {
            let status = output.setVolume(target, device: device, element: main)
            if status != noErr { return (Self.noVolumeText, status) }
            if target > 0, output.isMuteSettable(device: device) {
                _ = output.setMuted(false, device: device)
            }
            return (nil, noErr)
        }
        guard let (left, right) = output.preferredStereoChannels(device: device) else {
            return (Self.noVolumeText, kAudioHardwareUnsupportedOperationError)
        }
        var changed = false
        var lastStatus: OSStatus = noErr
        let channels = left == right ? [left] : [left, right]
        for channel in channels where output.isVolumeSettable(device: device, element: channel) {
            let status = output.setVolume(target, device: device, element: channel)
            if status == noErr {
                changed = true
            } else {
                lastStatus = status
            }
        }
        guard changed else {
            return (Self.noVolumeText, lastStatus == noErr ? kAudioHardwareUnsupportedOperationError : lastStatus)
        }
        if target > 0, output.isMuteSettable(device: device) {
            _ = output.setMuted(false, device: device)
        }
        return (nil, noErr)
    }

    private func stepVolume(delta: Float32, clearMute: Bool) -> (failure: String?, status: OSStatus) {
        guard let device = output.defaultOutputDevice() else {
            return (Self.noVolumeText, kAudioHardwareUnknownPropertyError)
        }
        let main = AudioObjectPropertyElement(kAudioObjectPropertyElementMain)
        if output.isVolumeSettable(device: device, element: main),
            let current = output.volume(device: device, element: main)
        {
            let target = min(max(current + delta, 0), 1)
            let status = output.setVolume(target, device: device, element: main)
            if status != noErr { return (Self.noVolumeText, status) }
            if clearMute, output.isMuteSettable(device: device) {
                _ = output.setMuted(false, device: device)
            }
            return (nil, noErr)
        }
        guard let (left, right) = output.preferredStereoChannels(device: device) else {
            return (Self.noVolumeText, kAudioHardwareUnsupportedOperationError)
        }
        var changed = false
        var lastStatus: OSStatus = noErr
        let channels = left == right ? [left] : [left, right]
        // Each channel steps from its own level so a left/right balance stays intact.
        for channel in channels {
            guard output.isVolumeSettable(device: device, element: channel),
                let current = output.volume(device: device, element: channel)
            else { continue }
            let target = min(max(current + delta, 0), 1)
            let status = output.setVolume(target, device: device, element: channel)
            if status == noErr {
                changed = true
            } else {
                lastStatus = status
            }
        }
        guard changed else {
            return (Self.noVolumeText, lastStatus == noErr ? kAudioHardwareUnsupportedOperationError : lastStatus)
        }
        if clearMute, output.isMuteSettable(device: device) {
            _ = output.setMuted(false, device: device)
        }
        return (nil, noErr)
    }
}
