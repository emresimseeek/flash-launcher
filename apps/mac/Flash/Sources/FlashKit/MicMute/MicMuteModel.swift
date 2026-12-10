import Foundation

/// Failure modes returned by a `MicMuteDriver` when querying or mutating the default input device.
public enum MicMuteError: Error, Equatable, Sendable {
    case noInputDevice
    case muteUnsupported
    case osFailure(OSStatus)

    /// User-facing status line (never contains device identifiers or PII).
    public var message: String {
        switch self {
        case .noInputDevice: "No microphone detected"
        case .muteUnsupported: "Default microphone does not support mute"
        case .osFailure: "Could not change microphone mute"
        }
    }

    /// Numeric OSStatus code for structured logging (0 when not an OS error).
    public var logStatusCode: OSStatus {
        switch self {
        case .noInputDevice, .muteUnsupported: 0
        case .osFailure(let code): code
        }
    }

    /// Safe category tag for logging (never includes device names).
    public var logKind: String {
        switch self {
        case .noInputDevice: "no_device"
        case .muteUnsupported: "unsupported"
        case .osFailure: "os_error"
        }
    }
}

/// Snapshot of one input device's mute state.
public struct MicMuteState: Sendable, Equatable {
    public let isMuted: Bool
    public let deviceName: String
    /// CoreAudio object id of the device that was read, kept so a later restore targets this device and not
    /// whichever one is the default by then.
    public let deviceID: UInt32

    public init(isMuted: Bool, deviceName: String, deviceID: UInt32) {
        self.isMuted = isMuted
        self.deviceName = deviceName
        self.deviceID = deviceID
    }
}

/// Platform driver seam for reading, setting and observing input device mute.
@MainActor
public protocol MicMuteDriver: AnyObject {
    /// Reads the current default input device.
    func readState() -> Result<MicMuteState, MicMuteError>
    /// Reads one device, whether or not it is still the default input.
    func readState(deviceID: UInt32) -> Result<MicMuteState, MicMuteError>
    /// Sets one device's mute and returns its state read back afterwards.
    func setMuted(_ muted: Bool, deviceID: UInt32) -> Result<MicMuteState, MicMuteError>
    /// Calls `onChange` on the main actor when the default input or the mute of a listed device changes.
    /// A later call replaces the listed devices and the callback.
    func startObserving(deviceIDs: Set<UInt32>, onChange: @escaping @MainActor () -> Void)
    /// Removes every listener; a change already queued before the call is dropped.
    func stopObserving()
}

/// Floating LED indicator seam so headless unit tests never touch AppKit windows.
@MainActor
public protocol MicMuteIndicator: AnyObject {
    var isShown: Bool { get }
    func showMuted(label: String)
    func hide()
}

/// Pure value-type state for Global Mic Mute Toggle and Floating LED Indicator.
public struct MicMuteModel: Sendable, Equatable {
    public var hasDevice: Bool
    public var isMuted: Bool
    public var deviceName: String
    /// Default input the last read or set reported, nil before the first one or while there is none.
    public var deviceID: UInt32?
    /// Devices Flash muted and has not restored. Only these are ever unmuted on quit, so a microphone the user
    /// muted, or muted again after Flash, stays muted.
    public var flashMutedDeviceIDs: Set<UInt32>
    public var lastError: MicMuteError?

    public init(
        hasDevice: Bool = false,
        isMuted: Bool = false,
        deviceName: String = "Default Microphone",
        deviceID: UInt32? = nil,
        flashMutedDeviceIDs: Set<UInt32> = [],
        lastError: MicMuteError? = nil
    ) {
        self.hasDevice = hasDevice
        self.isMuted = isMuted
        self.deviceName = deviceName
        self.deviceID = deviceID
        self.flashMutedDeviceIDs = flashMutedDeviceIDs
        self.lastError = lastError
    }

    /// True while Flash holds a mute it has to restore.
    public var didFlashMute: Bool {
        !flashMutedDeviceIDs.isEmpty
    }

    /// Compact LED badge text (`MIC MUTED` or `MIC LIVE`).
    public var statusLabel: String {
        isMuted ? MicMuteMetrics.mutedBadgeText : MicMuteMetrics.liveBadgeText
    }

    /// User-facing status summary for launcher UI (never written to logs).
    public var summaryText: String {
        if !hasDevice, let lastError {
            return lastError.message
        }
        if let lastError, !isMuted {
            return lastError.message
        }
        let prefix = isMuted ? "Mic Muted" : "Mic Live"
        let trimmed = deviceName.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? prefix : "\(prefix) \u{00B7} \(trimmed)"
    }

    /// Compact state word safe for menus without exposing device names.
    public var menuStateLabel: String {
        if !hasDevice, lastError != nil {
            return "Unavailable"
        }
        return isMuted ? "Muted" : "Live"
    }

    /// Updates state from a non-mutating read of the default input. A device that reads live is no longer
    /// Flash's to restore: whoever unmuted it owns any later mute.
    public mutating func applyRead(_ result: Result<MicMuteState, MicMuteError>) {
        switch result {
        case .success(let state):
            applyDefaultState(state)
        case .failure(let error):
            // An input that cannot be read may be recording, so the LED never claims it is muted.
            hasDevice = error != .noInputDevice
            isMuted = false
            deviceID = nil
            lastError = error
        }
    }

    /// Updates state after requesting `requestedMuted` on the default input. Flash claims the device only when
    /// it read live before the call (`wasLiveBefore`) and muted after it, so a mic the user had muted is never
    /// claimed and never unmuted on quit.
    public mutating func applySet(
        _ result: Result<MicMuteState, MicMuteError>,
        requestedMuted: Bool,
        wasLiveBefore: Bool
    ) {
        switch result {
        case .success(let state):
            applyDefaultState(state)
            if requestedMuted, wasLiveBefore, state.isMuted {
                flashMutedDeviceIDs.insert(state.deviceID)
            }
        case .failure(let error):
            if error == .noInputDevice {
                hasDevice = false
                isMuted = false
                deviceID = nil
            }
            lastError = error
        }
    }

    private mutating func applyDefaultState(_ state: MicMuteState) {
        hasDevice = true
        isMuted = state.isMuted
        deviceName = state.deviceName
        deviceID = state.deviceID
        lastError = nil
        if !state.isMuted {
            flashMutedDeviceIDs.remove(state.deviceID)
        }
    }
}
