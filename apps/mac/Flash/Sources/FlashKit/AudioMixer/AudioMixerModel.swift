import CoreAudio
import Foundation

/// Active routing direction tab in the Audio Device Mixer HUD.
public enum AudioMixerTab: String, CaseIterable, Equatable, Sendable {
    case outputs
    case inputs

    public var title: String {
        switch self {
        case .outputs:
            return "Outputs"
        case .inputs:
            return "Inputs"
        }
    }

    public var toggled: AudioMixerTab {
        self == .outputs ? .inputs : .outputs
    }
}

/// Normalized hardware transport category for an audio device.
public enum AudioTransportKind: String, Equatable, Sendable {
    case builtIn
    case bluetooth
    case usb
    case hdmi
    case airPlay
    case virtual
    case other

    public var badgeTitle: String {
        switch self {
        case .builtIn:
            return "Built-in"
        case .bluetooth:
            return "Bluetooth"
        case .usb:
            return "USB"
        case .hdmi:
            return "HDMI"
        case .airPlay:
            return "AirPlay"
        case .virtual:
            return "Virtual"
        case .other:
            return "Audio"
        }
    }

    public func symbolName(isOutput: Bool) -> String {
        switch self {
        case .bluetooth:
            return "headphones"
        case .usb:
            return "cable.connector"
        case .hdmi:
            return "tv"
        case .airPlay:
            return "airplayaudio"
        case .virtual:
            return "waveform"
        case .builtIn, .other:
            return isOutput ? "speaker.wave.2" : "mic"
        }
    }

    /// Maps a CoreAudio `kAudioDevicePropertyTransportType` value to a display category.
    public nonisolated static func from(coreAudioTransport: UInt32) -> AudioTransportKind {
        switch coreAudioTransport {
        case kAudioDeviceTransportTypeBuiltIn:
            return .builtIn
        case kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE:
            return .bluetooth
        case kAudioDeviceTransportTypeUSB:
            return .usb
        case kAudioDeviceTransportTypeHDMI, kAudioDeviceTransportTypeDisplayPort:
            return .hdmi
        case kAudioDeviceTransportTypeAirPlay:
            return .airPlay
        case kAudioDeviceTransportTypeVirtual,
            kAudioDeviceTransportTypeAggregate,
            kAudioDeviceTransportTypeAutoAggregate:
            return .virtual
        default:
            return .other
        }
    }
}

/// Quick volume presets available for the selected audio device.
public enum AudioMixerVolumePreset: Int, CaseIterable, Equatable, Sendable {
    case mute = 0
    case quarter = 25
    case half = 50
    case threeQuarters = 75
    case full = 100

    public var title: String {
        self == .mute ? "Mute" : "\(rawValue)%"
    }
}

/// Immutable snapshot of one CoreAudio output or input device.
/// Privacy rule: `name` and `uid` are rendered in-memory only and must never be written to logs or probes.
public struct AudioMixerDevice: Equatable, Sendable, Identifiable {
    public var id: UInt32 { deviceID }
    public let deviceID: UInt32
    public let uid: String
    public let name: String
    public let isOutput: Bool
    public let transport: AudioTransportKind
    public let isDefault: Bool
    public let volumePercent: Int
    public let isVolumeSettable: Bool
    public let isMuted: Bool
    public let isMuteSettable: Bool

    public init(
        deviceID: UInt32,
        uid: String,
        name: String,
        isOutput: Bool,
        transport: AudioTransportKind = .builtIn,
        isDefault: Bool = false,
        volumePercent: Int = 50,
        isVolumeSettable: Bool = true,
        isMuted: Bool = false,
        isMuteSettable: Bool = true
    ) {
        self.deviceID = deviceID
        self.uid = uid
        self.name = name
        self.isOutput = isOutput
        self.transport = transport
        self.isDefault = isDefault
        self.volumePercent = AudioMixerModel.clampVolume(volumePercent)
        self.isVolumeSettable = isVolumeSettable
        self.isMuted = isMuted
        self.isMuteSettable = isMuteSettable
    }
}

/// Combined device inventory returned by `AudioMixerDriver.loadDevices()`.
public struct AudioMixerDeviceList: Equatable, Sendable {
    public let outputs: [AudioMixerDevice]
    public let inputs: [AudioMixerDevice]

    public init(outputs: [AudioMixerDevice] = [], inputs: [AudioMixerDevice] = []) {
        self.outputs = outputs
        self.inputs = inputs
    }
}

/// Renderable snapshot handed from `AudioMixerController` to the overlay panel.
public struct AudioMixerSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let activeTab: AudioMixerTab
    public let outputs: [AudioMixerDevice]
    public let inputs: [AudioMixerDevice]
    public let selectedIndex: Int
    public let statusMessage: String?
    public let summaryText: String

    public var activeDevices: [AudioMixerDevice] {
        activeTab == .outputs ? outputs : inputs
    }

    public var selectedDevice: AudioMixerDevice? {
        guard activeDevices.indices.contains(selectedIndex) else { return nil }
        return activeDevices[selectedIndex]
    }

    public init(
        isShown: Bool,
        activeTab: AudioMixerTab,
        outputs: [AudioMixerDevice],
        inputs: [AudioMixerDevice],
        selectedIndex: Int,
        statusMessage: String?,
        summaryText: String
    ) {
        self.isShown = isShown
        self.activeTab = activeTab
        self.outputs = outputs
        self.inputs = inputs
        self.selectedIndex = selectedIndex
        self.statusMessage = statusMessage
        self.summaryText = summaryText
    }
}

/// Pure `@MainActor` state machine for the Audio Device Mixer & Routing HUD.
/// Keeps default devices pinned first, supports Outputs/Inputs tabs, clamps volumes to `0...100`,
/// and enforces read-only hardware volume protection.
@MainActor
public final class AudioMixerModel {
    public private(set) var isShown: Bool = false
    public private(set) var activeTab: AudioMixerTab = .outputs
    public private(set) var outputs: [AudioMixerDevice] = []
    public private(set) var inputs: [AudioMixerDevice] = []
    public private(set) var selectedIndex: Int = 0
    public private(set) var statusMessage: String?

    public init() {}

    /// Devices currently visible under `activeTab`.
    public var activeDevices: [AudioMixerDevice] {
        activeTab == .outputs ? outputs : inputs
    }

    /// Currently highlighted device under `activeTab`.
    public var selectedDevice: AudioMixerDevice? {
        guard activeDevices.indices.contains(selectedIndex) else { return nil }
        return activeDevices[selectedIndex]
    }

    /// Privacy-safe menu summary (never includes device names, manufacturers, or UIDs).
    public var summaryText: String {
        guard isShown else { return "Audio Mixer" }
        return "Audio Mixer \u{00B7} \(outputs.count) out / \(inputs.count) in"
    }

    /// Clamps any volume percentage cleanly into `0...100`.
    public nonisolated static func clampVolume(_ percent: Int) -> Int {
        min(max(percent, AudioMixerMetrics.volumeMinPercent), AudioMixerMetrics.volumeMaxPercent)
    }

    /// Sorts devices with the current default pinned first, then alphabetically by name, then by ID.
    public nonisolated static func sortedDevices(_ devices: [AudioMixerDevice]) -> [AudioMixerDevice] {
        devices.sorted { lhs, rhs in
            if lhs.isDefault != rhs.isDefault {
                return lhs.isDefault
            }
            let cmp = lhs.name.localizedCaseInsensitiveCompare(rhs.name)
            if cmp != .orderedSame {
                return cmp == .orderedAscending
            }
            return lhs.deviceID < rhs.deviceID
        }
    }

    /// Loads freshly queried outputs and inputs while preserving the selected device when possible.
    public func applyDevices(_ list: AudioMixerDeviceList, shown: Bool = true) {
        let previousSelectedID = selectedDevice?.deviceID
        self.outputs = Self.sortedDevices(list.outputs)
        self.inputs = Self.sortedDevices(list.inputs)
        self.isShown = shown
        if let previousSelectedID,
            let preservedIdx = activeDevices.firstIndex(where: { $0.deviceID == previousSelectedID })
        {
            self.selectedIndex = preservedIdx
        } else {
            self.selectedIndex = 0
        }
    }

    /// Switches between `Outputs` and `Inputs` tabs and selects the top (default) device.
    public func switchTab(_ tab: AudioMixerTab) {
        guard activeTab != tab else { return }
        activeTab = tab
        selectedIndex = 0
        statusMessage = nil
    }

    /// Toggles between `Outputs` and `Inputs`.
    @discardableResult
    public func toggleTab() -> AudioMixerTab {
        switchTab(activeTab.toggled)
        return activeTab
    }

    /// Moves selection down one row with wraparound.
    @discardableResult
    public func selectNext() -> Int {
        guard !activeDevices.isEmpty else {
            selectedIndex = 0
            return 0
        }
        selectedIndex = (selectedIndex + 1) % activeDevices.count
        return selectedIndex
    }

    /// Moves selection up one row with wraparound.
    @discardableResult
    public func selectPrevious() -> Int {
        guard !activeDevices.isEmpty else {
            selectedIndex = 0
            return 0
        }
        selectedIndex = (selectedIndex - 1 + activeDevices.count) % activeDevices.count
        return selectedIndex
    }

    /// Selects a device by index within `activeDevices`.
    @discardableResult
    public func selectIndex(_ index: Int) -> Bool {
        guard activeDevices.indices.contains(index) else { return false }
        selectedIndex = index
        return true
    }

    /// Looks up a device by `deviceID` in the currently active tab.
    public func device(withID deviceID: UInt32) -> AudioMixerDevice? {
        activeDevices.first(where: { $0.deviceID == deviceID })
    }

    /// Computes a clamped target volume for `device`, or `nil` if volume is hardware-locked.
    public nonisolated static func steppedVolume(for device: AudioMixerDevice, delta: Int) -> Int? {
        guard device.isVolumeSettable else { return nil }
        return clampVolume(device.volumePercent + delta)
    }

    /// Sets a privacy-safe status message (never contains device names or UIDs).
    public func setStatus(_ message: String?) {
        statusMessage = message
    }

    /// Clears transient device lists when the HUD hides or shuts down.
    public func clearAndHide() {
        isShown = false
        outputs = []
        inputs = []
        selectedIndex = 0
        statusMessage = nil
    }

    public func snapshot() -> AudioMixerSnapshot {
        AudioMixerSnapshot(
            isShown: isShown,
            activeTab: activeTab,
            outputs: outputs,
            inputs: inputs,
            selectedIndex: selectedIndex,
            statusMessage: statusMessage,
            summaryText: summaryText
        )
    }
}
