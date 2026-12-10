import CoreGraphics
import Foundation

/// How brightness is applied to an individual display.
public enum MonitorBrightnessMode: String, Equatable, Sendable {
    case hardware
    case softwareDimmer

    public var badgeTitle: String {
        switch self {
        case .hardware:
            return "Hardware"
        case .softwareDimmer:
            return "Dimmer"
        }
    }
}

/// Four quick brightness presets (`Day 100%`, `Studio 80%`, `Evening 60%`, `Night 35%`).
public enum MonitorBrightnessPreset: Int, CaseIterable, Equatable, Sendable {
    case day = 100
    case studio = 80
    case evening = 60
    case night = 35

    public var title: String {
        switch self {
        case .day:
            return "Day 100%"
        case .studio:
            return "Studio 80%"
        case .evening:
            return "Evening 60%"
        case .night:
            return "Night 35%"
        }
    }
}

/// Immutable representation of one attached display and its current brightness level.
/// Privacy rule: `displayName` is rendered in UI only and never written to logs or disk;
/// persistence uses only deterministic `slotKey` (`builtin-1`, `external-2`, ...).
public struct MonitorDisplayItem: Equatable, Sendable, Identifiable {
    public var id: UInt32 { displayID }
    public let displayID: UInt32
    public let slotKey: String
    public let displayIndex: Int
    public let displayName: String
    public let resolutionLabel: String
    public let isBuiltIn: Bool
    public let isMain: Bool
    public let controlMode: MonitorBrightnessMode
    public let brightnessPercent: Int
    public let screenFrame: CGRect

    public init(
        displayID: UInt32,
        slotKey: String,
        displayIndex: Int,
        displayName: String,
        resolutionLabel: String,
        isBuiltIn: Bool,
        isMain: Bool,
        controlMode: MonitorBrightnessMode,
        brightnessPercent: Int = MonitorBrightnessMetrics.maxBrightnessPercent,
        screenFrame: CGRect = .zero
    ) {
        self.displayID = displayID
        self.slotKey = slotKey
        self.displayIndex = max(1, displayIndex)
        self.displayName = displayName
        self.resolutionLabel = resolutionLabel
        self.isBuiltIn = isBuiltIn
        self.isMain = isMain
        self.controlMode = controlMode
        self.brightnessPercent = MonitorBrightnessModel.clampBrightness(brightnessPercent)
        self.screenFrame = screenFrame
    }

    /// Click-through dimmer opacity (`0` when hardware-controlled or at `100%`, strictly `<= 0.75`).
    public var dimmerAlpha: CGFloat {
        MonitorBrightnessModel.dimmerAlpha(for: brightnessPercent, mode: controlMode)
    }

    /// Returns a copy with an updated, blackout-clamped brightness percentage.
    public func withBrightness(_ percent: Int) -> MonitorDisplayItem {
        MonitorDisplayItem(
            displayID: displayID,
            slotKey: slotKey,
            displayIndex: displayIndex,
            displayName: displayName,
            resolutionLabel: resolutionLabel,
            isBuiltIn: isBuiltIn,
            isMain: isMain,
            controlMode: controlMode,
            brightnessPercent: MonitorBrightnessModel.clampBrightness(percent),
            screenFrame: screenFrame
        )
    }
}

/// Privacy-safe persisted configuration storing only Sync mode and per-slot numeric levels.
/// Never stores monitor names, serial numbers, or EDID bytes.
public struct MonitorBrightnessConfig: Codable, Equatable, Sendable {
    public var syncAllDisplays: Bool
    public var brightnessBySlot: [String: Int]

    public init(syncAllDisplays: Bool = false, brightnessBySlot: [String: Int] = [:]) {
        self.syncAllDisplays = syncAllDisplays
        var sanitized: [String: Int] = [:]
        for (slot, value) in brightnessBySlot {
            sanitized[slot] = MonitorBrightnessModel.clampBrightness(value)
        }
        self.brightnessBySlot = sanitized
    }
}

/// Renderable snapshot handed from `MonitorBrightnessController` to the overlay panel.
public struct MonitorBrightnessSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let displays: [MonitorDisplayItem]
    public let selectedIndex: Int
    public let isSynced: Bool
    public let activeDimmerCount: Int
    public let statusMessage: String?
    public let summaryText: String

    public var selectedDisplay: MonitorDisplayItem? {
        guard displays.indices.contains(selectedIndex) else { return nil }
        return displays[selectedIndex]
    }

    public init(
        isShown: Bool,
        displays: [MonitorDisplayItem],
        selectedIndex: Int,
        isSynced: Bool,
        activeDimmerCount: Int,
        statusMessage: String?,
        summaryText: String
    ) {
        self.isShown = isShown
        self.displays = displays
        self.selectedIndex = selectedIndex
        self.isSynced = isSynced
        self.activeDimmerCount = activeDimmerCount
        self.statusMessage = statusMessage
        self.summaryText = summaryText
    }
}

/// Pure `@MainActor` state machine for per-display and synced brightness with strict `25%..100%`
/// blackout protection.
@MainActor
public final class MonitorBrightnessModel {
    public private(set) var isShown: Bool = false
    public private(set) var displays: [MonitorDisplayItem] = []
    public private(set) var selectedIndex: Int = 0
    public private(set) var isSynced: Bool = false
    public private(set) var statusMessage: String?

    public init() {}

    public var selectedDisplay: MonitorDisplayItem? {
        guard displays.indices.contains(selectedIndex) else { return nil }
        return displays[selectedIndex]
    }

    /// Number of displays currently needing a click-through software dimmer (`brightness < 100%`).
    public var neededDimmerCount: Int {
        displays.filter { $0.dimmerAlpha > 0 }.count
    }

    /// Privacy-safe menu summary (never includes monitor names, serial numbers, or EDID).
    public var summaryText: String {
        guard !displays.isEmpty else { return "Monitor Brightness" }
        let count = displays.count
        let noun = count == 1 ? "display" : "displays"
        if isSynced, let level = displays.first?.brightnessPercent {
            return "Brightness \u{00B7} Sync \(level)%"
        }
        return "Brightness \u{00B7} \(count) \(noun)"
    }

    /// Strict blackout floor (`25%`) and ceiling (`100%`) clamp.
    public nonisolated static func clampBrightness(_ percent: Int) -> Int {
        min(
            max(percent, MonitorBrightnessMetrics.minBrightnessPercent),
            MonitorBrightnessMetrics.maxBrightnessPercent
        )
    }

    /// Computes software dimmer opacity (`0` when hardware-controlled or `100%`, strictly `<= 0.75`).
    public nonisolated static func dimmerAlpha(
        for brightnessPercent: Int,
        mode: MonitorBrightnessMode
    ) -> CGFloat {
        guard mode == .softwareDimmer else { return 0 }
        let clamped = clampBrightness(brightnessPercent)
        guard clamped < MonitorBrightnessMetrics.maxBrightnessPercent else { return 0 }
        let raw =
            CGFloat(MonitorBrightnessMetrics.maxBrightnessPercent - clamped)
            / MonitorBrightnessMetrics.percentDivisor
        return min(max(raw, 0), MonitorBrightnessMetrics.maxDimmerAlpha)
    }

    /// Deterministic privacy-safe slot identifier (`builtin-1`, `external-2`, ...).
    public nonisolated static func slotKey(isBuiltIn: Bool, displayIndex: Int) -> String {
        let prefix = isBuiltIn ? "builtin" : "external"
        return "\(prefix)-\(max(1, displayIndex))"
    }

    /// Loads attached displays, merges any persisted per-slot levels, and sorts main/built-in first.
    public func load(displays rawDisplays: [MonitorDisplayItem], config: MonitorBrightnessConfig, shown: Bool) {
        let previousSelectedID = selectedDisplay?.displayID
        self.isSynced = config.syncAllDisplays
        let sorted = rawDisplays.sorted { lhs, rhs in
            if lhs.isMain != rhs.isMain { return lhs.isMain }
            if lhs.isBuiltIn != rhs.isBuiltIn { return lhs.isBuiltIn }
            if lhs.displayIndex != rhs.displayIndex { return lhs.displayIndex < rhs.displayIndex }
            return lhs.displayID < rhs.displayID
        }
        self.displays = sorted.map { item in
            if let saved = config.brightnessBySlot[item.slotKey] {
                return item.withBrightness(saved)
            }
            return item
        }
        self.isShown = shown
        if let previousSelectedID,
            let preservedIdx = displays.firstIndex(where: { $0.displayID == previousSelectedID })
        {
            self.selectedIndex = preservedIdx
        } else {
            self.selectedIndex = 0
        }
    }

    /// Updates brightness for `displayID` (or all displays when `isSynced == true`) and returns
    /// the modified displays that should be applied to the driver.
    @discardableResult
    public func setBrightness(displayID: UInt32, percent: Int) -> [MonitorDisplayItem] {
        let clamped = Self.clampBrightness(percent)
        if isSynced {
            displays = displays.map { $0.withBrightness(clamped) }
            statusMessage = "All displays set to \(clamped)%"
            return displays
        }
        guard let idx = displays.firstIndex(where: { $0.displayID == displayID }) else {
            return []
        }
        let updated = displays[idx].withBrightness(clamped)
        displays[idx] = updated
        selectedIndex = idx
        statusMessage = "Display \(updated.displayIndex) set to \(clamped)%"
        return [updated]
    }

    /// Steps the selected display (or all displays if synced) by `delta`.
    @discardableResult
    public func stepSelected(delta: Int) -> [MonitorDisplayItem] {
        guard let current = selectedDisplay else { return [] }
        return setBrightness(displayID: current.displayID, percent: current.brightnessPercent + delta)
    }

    /// Applies one of the 4 quick presets to the selected display (or all displays when synced).
    @discardableResult
    public func applyPreset(_ preset: MonitorBrightnessPreset) -> [MonitorDisplayItem] {
        if isSynced {
            displays = displays.map { $0.withBrightness(preset.rawValue) }
            statusMessage = "Preset \(preset.title) applied to all displays"
            return displays
        }
        guard let current = selectedDisplay else { return [] }
        let updated = setBrightness(displayID: current.displayID, percent: preset.rawValue)
        statusMessage = "Preset \(preset.title) applied"
        return updated
    }

    /// Resets every attached display to `100%` (clearing all software dimmers).
    @discardableResult
    public func resetAll() -> [MonitorDisplayItem] {
        displays = displays.map { $0.withBrightness(MonitorBrightnessMetrics.maxBrightnessPercent) }
        statusMessage = "All displays reset to 100%"
        return displays
    }

    /// Toggles `Sync All Displays`; when turning sync on, aligns all displays to the selected display's level.
    @discardableResult
    public func toggleSync() -> [MonitorDisplayItem] {
        isSynced.toggle()
        if isSynced, let anchor = selectedDisplay ?? displays.first {
            displays = displays.map { $0.withBrightness(anchor.brightnessPercent) }
            statusMessage = "Sync All enabled (\(anchor.brightnessPercent)%)"
            return displays
        }
        statusMessage = "Per-display control enabled"
        return []
    }

    @discardableResult
    public func selectNext() -> Int {
        guard !displays.isEmpty else {
            selectedIndex = 0
            return 0
        }
        selectedIndex = (selectedIndex + 1) % displays.count
        return selectedIndex
    }

    @discardableResult
    public func selectPrevious() -> Int {
        guard !displays.isEmpty else {
            selectedIndex = 0
            return 0
        }
        selectedIndex = (selectedIndex - 1 + displays.count) % displays.count
        return selectedIndex
    }

    @discardableResult
    public func selectIndex(_ index: Int) -> Bool {
        guard displays.indices.contains(index) else { return false }
        selectedIndex = index
        return true
    }

    public func setShown(_ shown: Bool) {
        isShown = shown
    }

    /// Builds the privacy-safe config snapshot for atomic JSON persistence.
    public func currentConfig() -> MonitorBrightnessConfig {
        var map: [String: Int] = [:]
        for display in displays {
            map[display.slotKey] = display.brightnessPercent
        }
        return MonitorBrightnessConfig(syncAllDisplays: isSynced, brightnessBySlot: map)
    }

    public func clearForShutdown() {
        isShown = false
        displays = []
        selectedIndex = 0
        statusMessage = nil
    }

    public func snapshot(activeDimmerCount: Int? = nil) -> MonitorBrightnessSnapshot {
        MonitorBrightnessSnapshot(
            isShown: isShown,
            displays: displays,
            selectedIndex: selectedIndex,
            isSynced: isSynced,
            activeDimmerCount: activeDimmerCount ?? neededDimmerCount,
            statusMessage: statusMessage,
            summaryText: summaryText
        )
    }
}
