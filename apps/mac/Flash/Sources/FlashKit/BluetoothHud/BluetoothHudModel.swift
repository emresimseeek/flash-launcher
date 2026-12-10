import CoreGraphics
import Foundation

/// Classified Bluetooth accessory category matching cross-platform Flash parity.
public enum BluetoothDeviceKind: String, Equatable, Sendable, CaseIterable {
    case headphones
    case earbuds
    case speaker
    case keyboard
    case mouse
    case other

    /// True for audio accessories prioritized at the top of the quick-connect HUD.
    public var isAudio: Bool {
        switch self {
        case .headphones, .earbuds, .speaker: true
        case .keyboard, .mouse, .other: false
        }
    }

    public var title: String {
        switch self {
        case .headphones: "Headphones"
        case .earbuds: "Earbuds"
        case .speaker: "Speaker"
        case .keyboard: "Keyboard"
        case .mouse: "Mouse"
        case .other: "Device"
        }
    }

    public var symbolName: String {
        switch self {
        case .headphones: "headphones"
        case .earbuds: "airpodspro"
        case .speaker: "hifispeaker.fill"
        case .keyboard: "keyboard"
        case .mouse: "computermouse"
        case .other: "dot.radiowaves.left.and.right"
        }
    }
}

/// Filter tabs for the Bluetooth Audio Quick-Connect & Battery HUD.
public enum BluetoothHudFilter: String, Equatable, Sendable, CaseIterable {
    case all
    case audio
    case connected

    public var title: String {
        switch self {
        case .all: "All"
        case .audio: "Audio"
        case .connected: "Connected"
        }
    }
}

/// High-level Bluetooth radio availability reported without leaking device details.
public enum BluetoothHudRadioState: String, Equatable, Sendable {
    case ready
    case poweredOff = "powered_off"
    case permissionDenied = "permission_denied"
    case unavailable
}

/// One paired Bluetooth device with clamped optional battery percentage (`0...100`) and low-battery flag (`<= 20%`).
/// Privacy: `id` and `displayName` are NEVER written to logs or probes.
public struct BluetoothDeviceInfo: Equatable, Sendable, Identifiable {
    public let id: String
    public let displayName: String
    public let kind: BluetoothDeviceKind
    public var isConnected: Bool
    public let isPaired: Bool
    public let batteryPercent: Int?

    public init(
        id: String,
        displayName: String,
        kind: BluetoothDeviceKind,
        isConnected: Bool,
        isPaired: Bool = true,
        batteryPercent: Int? = nil
    ) {
        self.id = id
        self.displayName = displayName
        self.kind = kind
        self.isConnected = isConnected
        self.isPaired = isPaired
        self.batteryPercent = BluetoothHudModel.clampBattery(batteryPercent)
    }

    public var isLowBattery: Bool {
        guard let batteryPercent else { return false }
        return batteryPercent <= BluetoothHudMetrics.lowBatteryThreshold
    }

    public var batteryLabel: String? {
        guard let batteryPercent else { return nil }
        return isLowBattery ? "Low \(batteryPercent)%" : "\(batteryPercent)%"
    }
}

/// Immutable snapshot rendered by `BluetoothHudOverlayPanel` and synced to `AppModel`.
public struct BluetoothHudSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let radioState: BluetoothHudRadioState
    public let filter: BluetoothHudFilter
    public let visibleDevices: [BluetoothDeviceInfo]
    public let totalCount: Int
    public let connectedCount: Int
    public let lowBatteryCount: Int
    public let headerTitle: String
    public let emptyMessage: String

    public init(
        isShown: Bool,
        radioState: BluetoothHudRadioState,
        filter: BluetoothHudFilter,
        visibleDevices: [BluetoothDeviceInfo],
        totalCount: Int,
        connectedCount: Int,
        lowBatteryCount: Int,
        headerTitle: String,
        emptyMessage: String
    ) {
        self.isShown = isShown
        self.radioState = radioState
        self.filter = filter
        self.visibleDevices = visibleDevices
        self.totalCount = totalCount
        self.connectedCount = connectedCount
        self.lowBatteryCount = lowBatteryCount
        self.headerTitle = headerTitle
        self.emptyMessage = emptyMessage
    }
}

/// Platform driver seam for the floating Bluetooth HUD panel and on-demand Bluetooth/IOKit access.
@MainActor
public protocol BluetoothHudDriver: AnyObject {
    var isShown: Bool { get }
    var onSelectFilter: (@MainActor (BluetoothHudFilter) -> Void)? { get set }
    var onToggleConnection: (@MainActor (String, Bool) -> Void)? { get set }
    var onRefresh: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func showOrUpdate(snapshot: BluetoothHudSnapshot)
    func hide()
    func refreshDevices() -> (radioState: BluetoothHudRadioState, devices: [BluetoothDeviceInfo])
    func connect(deviceID: String) -> Bool
    func disconnect(deviceID: String) -> Bool
    func tearDown()
}

/// Pure Swift Bluetooth device classification, sorting, filtering, and battery state engine.
@MainActor
public final class BluetoothHudModel {
    public private(set) var radioState: BluetoothHudRadioState = .ready
    public private(set) var allDevices: [BluetoothDeviceInfo] = []
    public private(set) var filter: BluetoothHudFilter = .all

    public init() {}

    public var totalCount: Int {
        allDevices.count
    }

    public var connectedCount: Int {
        allDevices.reduce(0) { $0 + ($1.isConnected ? 1 : 0) }
    }

    public var lowBatteryCount: Int {
        allDevices.reduce(0) { $0 + ($1.isLowBattery ? 1 : 0) }
    }

    /// Privacy-safe summary for the menu bar (counts only, never device names or MAC addresses).
    public var summaryText: String {
        switch radioState {
        case .poweredOff:
            return "Bluetooth \u{00B7} Off"
        case .permissionDenied:
            return "Bluetooth \u{00B7} Needs Permission"
        case .unavailable:
            return "Bluetooth \u{00B7} Unavailable"
        case .ready:
            if allDevices.isEmpty {
                return "Bluetooth HUD"
            }
            return "Bluetooth \u{00B7} \(connectedCount)/\(totalCount) Connected"
        }
    }

    /// Clamps optional battery readings strictly into `0...100%`.
    public nonisolated static func clampBattery(_ raw: Int?) -> Int? {
        guard let raw else { return nil }
        return min(max(raw, BluetoothHudMetrics.minBatteryPercent), BluetoothHudMetrics.maxBatteryPercent)
    }

    /// Normalizes a Bluetooth MAC address for case/separator-insensitive IOKit battery correlation.
    public nonisolated static func normalizeAddress(_ raw: String) -> String {
        raw.uppercased().filter { $0.isHexDigit }
    }

    /// Classifies a Bluetooth accessory deterministically from device name hints and Bluetooth CoD classes.
    public nonisolated static func classifyKind(
        classMajor: UInt32,
        classMinor: UInt32,
        name: String
    ) -> BluetoothDeviceKind {
        let lower = name.lowercased()
        if lower.contains("airpods max")
            || lower.contains("headphone")
            || lower.contains("headset")
            || lower.contains("wh-1000")
            || lower.contains("quietcomfort")
            || lower.contains("studio")
        {
            return .headphones
        }
        if lower.contains("airpods")
            || lower.contains("earbud")
            || lower.contains("buds")
            || lower.contains("wf-1000")
            || lower.contains("beats fit")
            || lower.contains("powerbeats")
        {
            return .earbuds
        }
        if lower.contains("speaker")
            || lower.contains("homepod")
            || lower.contains("soundbar")
            || lower.contains("sonos")
            || lower.contains("jbl")
            || lower.contains("marshall")
        {
            return .speaker
        }
        if lower.contains("keyboard") || lower.contains("keychron") || lower.contains("hhkb") {
            return .keyboard
        }
        if lower.contains("mouse") || lower.contains("trackpad") || lower.contains("mx master") {
            return .mouse
        }

        if classMajor == BluetoothHudMetrics.codMajorAudio {
            if classMinor == BluetoothHudMetrics.codMinorAudioLoudspeaker
                || classMinor == BluetoothHudMetrics.codMinorAudioPortable
                || classMinor == BluetoothHudMetrics.codMinorAudioHiFi
            {
                return .speaker
            }
            return .headphones
        }
        if classMajor == BluetoothHudMetrics.codMajorPeripheral {
            if (classMinor & BluetoothHudMetrics.codMinorPeripheralKeyboardMask) != 0 {
                return .keyboard
            }
            if (classMinor & BluetoothHudMetrics.codMinorPeripheralPointingMask) != 0 {
                return .mouse
            }
        }
        return .other
    }

    /// Deterministic ordering: connected first, audio accessories first, then name and id ascending.
    public nonisolated static func sortDevices(_ devices: [BluetoothDeviceInfo]) -> [BluetoothDeviceInfo] {
        devices.sorted { lhs, rhs in
            if lhs.isConnected != rhs.isConnected {
                return lhs.isConnected && !rhs.isConnected
            }
            if lhs.kind.isAudio != rhs.kind.isAudio {
                return lhs.kind.isAudio && !rhs.kind.isAudio
            }
            let cmp = lhs.displayName.localizedCaseInsensitiveCompare(rhs.displayName)
            if cmp != .orderedSame {
                return cmp == .orderedAscending
            }
            return lhs.id < rhs.id
        }
    }

    /// Filters sorted devices according to the active tab (`all`, `audio`, `connected`).
    public nonisolated static func filterDevices(
        _ devices: [BluetoothDeviceInfo],
        by filter: BluetoothHudFilter
    ) -> [BluetoothDeviceInfo] {
        switch filter {
        case .all:
            return devices
        case .audio:
            return devices.filter { $0.kind.isAudio }
        case .connected:
            return devices.filter(\.isConnected)
        }
    }

    /// Computes a top-right docked AppKit frame inside `visibleFrame`.
    public static func topRightFrame(in visibleFrame: NSRect) -> NSRect {
        let width = BluetoothHudMetrics.panelWidth
        let height = BluetoothHudMetrics.panelHeight
        let x = (visibleFrame.maxX - width - BluetoothHudMetrics.screenMargin).rounded()
        let y = (visibleFrame.maxY - height - BluetoothHudMetrics.screenMargin).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    /// Replaces the device list with sorted, capped entries and updates radio status.
    public func update(radioState: BluetoothHudRadioState, devices: [BluetoothDeviceInfo]) {
        self.radioState = radioState
        self.allDevices = Array(Self.sortDevices(devices).prefix(BluetoothHudMetrics.maxDevices))
    }

    /// Switches the active filter tab (`All`, `Audio`, `Connected`).
    public func setFilter(_ newFilter: BluetoothHudFilter) {
        filter = newFilter
    }

    /// Updates a single device's connection state and re-sorts deterministically.
    public func setConnectionState(deviceID: String, connected: Bool) {
        guard let idx = allDevices.firstIndex(where: { $0.id == deviceID }) else { return }
        allDevices[idx].isConnected = connected
        allDevices = Self.sortDevices(allDevices)
    }

    /// Builds an immutable `BluetoothHudSnapshot` for the floating HUD panel and `AppModel`.
    public func snapshot(isShown: Bool) -> BluetoothHudSnapshot {
        let visible = Self.filterDevices(allDevices, by: filter)
        let headerTitle =
            allDevices.isEmpty
            ? "Bluetooth HUD"
            : "Bluetooth \u{00B7} \(connectedCount)/\(totalCount)"
        let emptyMessage: String
        switch radioState {
        case .poweredOff:
            emptyMessage = "Bluetooth is turned off"
        case .permissionDenied:
            emptyMessage = "Bluetooth permission is denied"
        case .unavailable:
            emptyMessage = "Bluetooth radio unavailable"
        case .ready:
            switch filter {
            case .all:
                emptyMessage = "No paired Bluetooth devices"
            case .audio:
                emptyMessage = "No paired Bluetooth audio devices"
            case .connected:
                emptyMessage = "No connected Bluetooth devices"
            }
        }
        return BluetoothHudSnapshot(
            isShown: isShown,
            radioState: radioState,
            filter: filter,
            visibleDevices: visible,
            totalCount: totalCount,
            connectedCount: connectedCount,
            lowBatteryCount: lowBatteryCount,
            headerTitle: headerTitle,
            emptyMessage: emptyMessage
        )
    }
}
