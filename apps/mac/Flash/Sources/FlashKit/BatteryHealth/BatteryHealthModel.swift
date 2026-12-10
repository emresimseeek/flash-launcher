import CoreGraphics
import Foundation

/// Health assessment derived from maximum battery capacity percentage (`>= 80%`, `60..79%`, `< 60%`).
public enum BatteryHealthCondition: String, Equatable, Sendable {
    case normal
    case fair
    case serviceRecommended = "service_recommended"
    case desktopNoBattery = "desktop_no_battery"

    public var title: String {
        switch self {
        case .normal: "Normal"
        case .fair: "Fair"
        case .serviceRecommended: "Service Soon"
        case .desktopNoBattery: "AC Power"
        }
    }
}

/// Optional user-selected charge target threshold for gentle unplug reminders (zero SMC writes).
public enum BatteryChargeTarget: Int, Equatable, Sendable, Codable, CaseIterable {
    case off = 0
    case pct75 = 75
    case pct80 = 80
    case pct85 = 85
    case pct90 = 90

    public var title: String {
        switch self {
        case .off: "Off"
        case .pct75: "75%"
        case .pct80: "80%"
        case .pct85: "85%"
        case .pct90: "90%"
        }
    }
}

/// Persisted settings for Battery Health & Charge-Target Alert HUD.
public struct BatteryHealthConfig: Equatable, Sendable, Codable {
    public var chargeTarget: BatteryChargeTarget

    public init(chargeTarget: BatteryChargeTarget = .off) {
        self.chargeTarget = chargeTarget
    }
}

/// Read-only snapshot of internal Mac battery telemetry (never stores serial numbers or hardware UUIDs).
public struct BatteryReading: Equatable, Sendable {
    public let hasBattery: Bool
    public let currentPercent: Int
    public let isCharging: Bool
    public let isPluggedIn: Bool
    public let cycleCount: Int?
    public let maxCapacityPercent: Int?
    public let designCapacityMah: Int?
    public let maxCapacityMah: Int?
    public let temperatureCelsius: Double?
    public let watts: Double?
    public let minutesRemaining: Int?

    public init(
        hasBattery: Bool,
        currentPercent: Int,
        isCharging: Bool,
        isPluggedIn: Bool,
        cycleCount: Int? = nil,
        maxCapacityPercent: Int? = nil,
        designCapacityMah: Int? = nil,
        maxCapacityMah: Int? = nil,
        temperatureCelsius: Double? = nil,
        watts: Double? = nil,
        minutesRemaining: Int? = nil
    ) {
        self.hasBattery = hasBattery
        self.currentPercent = BatteryHealthModel.clampPercent(currentPercent)
        self.isCharging = isCharging
        self.isPluggedIn = isPluggedIn
        self.cycleCount = cycleCount.map { max(0, $0) }
        self.maxCapacityPercent = maxCapacityPercent.map(BatteryHealthModel.clampPercent)
        self.designCapacityMah = designCapacityMah.map { max(0, $0) }
        self.maxCapacityMah = maxCapacityMah.map { max(0, $0) }
        self.temperatureCelsius = temperatureCelsius
        self.watts = watts
        self.minutesRemaining = minutesRemaining.flatMap { value in
            (value > 0 && value <= BatteryHealthMetrics.maxReasonableMinutes) ? value : nil
        }
    }

    public static let desktopAC = BatteryReading(
        hasBattery: false,
        currentPercent: 0,
        isCharging: false,
        isPluggedIn: true
    )
}

/// Immutable snapshot rendered by `BatteryHealthOverlayPanel` and synced to `AppModel`.
public struct BatteryHealthSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let reading: BatteryReading
    public let condition: BatteryHealthCondition
    public let chargeTarget: BatteryChargeTarget
    public let isTargetReached: Bool
    public let justTriggeredTargetAlert: Bool
    public let heroTitle: String
    public let heroSubtitle: String
    public let targetBannerText: String?

    public init(
        isShown: Bool,
        reading: BatteryReading,
        condition: BatteryHealthCondition,
        chargeTarget: BatteryChargeTarget,
        isTargetReached: Bool,
        justTriggeredTargetAlert: Bool,
        heroTitle: String,
        heroSubtitle: String,
        targetBannerText: String?
    ) {
        self.isShown = isShown
        self.reading = reading
        self.condition = condition
        self.chargeTarget = chargeTarget
        self.isTargetReached = isTargetReached
        self.justTriggeredTargetAlert = justTriggeredTargetAlert
        self.heroTitle = heroTitle
        self.heroSubtitle = heroSubtitle
        self.targetBannerText = targetBannerText
    }
}

/// Persistence seam for atomic JSON BatteryHealth settings storage.
@MainActor
public protocol BatteryHealthStore: AnyObject {
    func load() -> BatteryHealthConfig
    func save(_ config: BatteryHealthConfig)
}

/// In-memory config store for headless tests and `--settings-store memory`.
@MainActor
public final class InMemoryBatteryHealthStore: BatteryHealthStore {
    public private(set) var storedConfig: BatteryHealthConfig
    public private(set) var saveCount = 0

    public init(initialConfig: BatteryHealthConfig = BatteryHealthConfig()) {
        self.storedConfig = initialConfig
    }

    public func load() -> BatteryHealthConfig {
        storedConfig
    }

    public func save(_ config: BatteryHealthConfig) {
        storedConfig = config
        saveCount += 1
    }
}

/// Atomic JSON store inside Flash's data directory (`battery-health.json`) with `.corrupt` quarantine.
@MainActor
public final class FileBatteryHealthStore: BatteryHealthStore {
    public let fileURL: URL

    public init(fileURL: URL) {
        self.fileURL = fileURL
    }

    public var corruptBackupURL: URL {
        URL(filePath: fileURL.path(percentEncoded: false) + BatteryHealthMetrics.corruptSuffix)
    }

    public func load() -> BatteryHealthConfig {
        let fm = FileManager.default
        guard fm.fileExists(atPath: fileURL.path(percentEncoded: false)) else {
            return BatteryHealthConfig()
        }
        guard let data = try? Data(contentsOf: fileURL),
            let decoded = try? JSONDecoder().decode(BatteryHealthConfig.self, from: data)
        else {
            quarantineCorruptFile()
            return BatteryHealthConfig()
        }
        return decoded
    }

    public func save(_ config: BatteryHealthConfig) {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(config) else { return }
        let dir = fileURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? data.write(to: fileURL, options: [.atomic])
    }

    private func quarantineCorruptFile() {
        let fm = FileManager.default
        let backup = corruptBackupURL
        try? fm.removeItem(at: backup)
        try? fm.moveItem(at: fileURL, to: backup)
    }
}

/// Platform driver seam for the floating Battery Health HUD, read-only IOKit telemetry, and active-only timer.
@MainActor
public protocol BatteryHealthDriver: AnyObject {
    var isShown: Bool { get }
    var hasRefreshTimer: Bool { get }
    var onSelectTarget: (@MainActor (BatteryChargeTarget) -> Void)? { get set }
    var onRefresh: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }
    var onTimerTick: (@MainActor () -> Void)? { get set }

    func showOrUpdate(snapshot: BatteryHealthSnapshot)
    func hide()
    func readBattery() -> BatteryReading
    func setRefreshTimerActive(_ active: Bool)
    func tearDown()
}

/// Pure Swift battery health evaluation and spam-free charge-target hysteresis engine.
@MainActor
public final class BatteryHealthModel {
    public private(set) var config: BatteryHealthConfig
    public private(set) var reading: BatteryReading = .desktopAC
    public private(set) var hasAlertedCurrentCycle = false

    public init(config: BatteryHealthConfig = BatteryHealthConfig()) {
        self.config = config
    }

    public var condition: BatteryHealthCondition {
        Self.condition(for: reading)
    }

    public var isTargetReached: Bool {
        guard config.chargeTarget != .off, reading.hasBattery, reading.isPluggedIn else {
            return false
        }
        return reading.currentPercent >= config.chargeTarget.rawValue
    }

    /// Concise privacy-safe summary for the menu bar (numbers only, never serial numbers).
    public var summaryText: String {
        guard reading.hasBattery else {
            return "Battery \u{00B7} AC Power"
        }
        if config.chargeTarget != .off {
            return "Battery \u{00B7} \(reading.currentPercent)% (Target \(config.chargeTarget.title))"
        }
        return "Battery \u{00B7} \(reading.currentPercent)%"
    }

    /// Clamps any raw percentage into `0...100`.
    public nonisolated static func clampPercent(_ raw: Int) -> Int {
        min(max(raw, BatteryHealthMetrics.minPercent), BatteryHealthMetrics.maxPercent)
    }

    /// Computes battery health percentage from raw max capacity and design capacity in mAh.
    public nonisolated static func computeMaxCapacityPercent(maxMah: Int?, designMah: Int?) -> Int? {
        guard let maxMah, let designMah, maxMah > 0, designMah > 0 else { return nil }
        let ratio = (Double(maxMah) / Double(designMah)) * BatteryHealthMetrics.percentScale
        return clampPercent(Int(ratio.rounded()))
    }

    /// Evaluates health tier (`Normal >= 80%`, `Fair 60..79%`, `Service Soon < 60%`, or `AC Power`).
    public nonisolated static func condition(for reading: BatteryReading) -> BatteryHealthCondition {
        guard reading.hasBattery else { return .desktopNoBattery }
        guard let health = reading.maxCapacityPercent else { return .normal }
        if health >= BatteryHealthMetrics.normalHealthThreshold {
            return .normal
        }
        if health >= BatteryHealthMetrics.fairHealthThreshold {
            return .fair
        }
        return .serviceRecommended
    }

    /// Formats remaining minutes as `"2h 15m"` or `"45m"` (or `"--"` when unavailable).
    public nonisolated static func formatMinutesRemaining(_ minutes: Int?) -> String {
        guard let minutes, minutes > 0 else { return "--" }
        let hours = minutes / BatteryHealthMetrics.minutesPerHour
        let rem = minutes % BatteryHealthMetrics.minutesPerHour
        if hours > 0, rem > 0 {
            return "\(hours)h \(rem)m"
        }
        if hours > 0 {
            return "\(hours)h"
        }
        return "\(rem)m"
    }

    /// Formats power draw/charge in watts (`"+28.4 W"`, `"-11.2 W"`, or `"--"`).
    public nonisolated static func formatWatts(_ watts: Double?) -> String {
        guard let watts, watts.isFinite else { return "--" }
        let rounded =
            (watts * BatteryHealthMetrics.decimalRoundScale).rounded() / BatteryHealthMetrics.decimalRoundScale
        if rounded > 0 {
            return "+\(rounded) W"
        }
        return "\(rounded) W"
    }

    /// Formats battery temperature in Celsius (`"31.4 C"` or `"--"`).
    public nonisolated static func formatCelsius(_ celsius: Double?) -> String {
        guard let celsius, celsius.isFinite else { return "--" }
        let rounded =
            (celsius * BatteryHealthMetrics.decimalRoundScale).rounded() / BatteryHealthMetrics.decimalRoundScale
        return "\(rounded) C"
    }

    /// Computes a top-right docked AppKit frame inside `visibleFrame`.
    public static func topRightFrame(in visibleFrame: NSRect) -> NSRect {
        let width = BatteryHealthMetrics.panelWidth
        let height = BatteryHealthMetrics.panelHeight
        let x = (visibleFrame.maxX - width - BatteryHealthMetrics.screenMargin).rounded()
        let y = (visibleFrame.maxY - height - BatteryHealthMetrics.screenMargin).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    /// Updates charge target and resets alert hysteresis so the new threshold evaluates cleanly.
    public func setChargeTarget(_ target: BatteryChargeTarget) {
        config.chargeTarget = target
        hasAlertedCurrentCycle = false
    }

    /// Applies a fresh `BatteryReading` and returns `true` ONLY on the one-shot edge where
    /// the charge-target alert triggers (suppressed until unplugged or percent drops `<= target - 3`).
    @discardableResult
    public func applyReading(_ newReading: BatteryReading) -> Bool {
        reading = newReading
        let target = config.chargeTarget
        guard target != .off, newReading.hasBattery else {
            hasAlertedCurrentCycle = false
            return false
        }
        if !newReading.isPluggedIn
            || newReading.currentPercent <= target.rawValue - BatteryHealthMetrics.targetHysteresisDrop
        {
            hasAlertedCurrentCycle = false
            return false
        }
        if newReading.isPluggedIn, newReading.currentPercent >= target.rawValue, !hasAlertedCurrentCycle {
            hasAlertedCurrentCycle = true
            return true
        }
        return false
    }

    /// Builds an immutable `BatteryHealthSnapshot` for the floating HUD and `AppModel`.
    public func snapshot(isShown: Bool, justTriggeredTargetAlert: Bool = false) -> BatteryHealthSnapshot {
        let cond = condition
        let reached = isTargetReached
        let heroTitle: String
        let heroSubtitle: String
        if !reading.hasBattery {
            heroTitle = "AC Power"
            heroSubtitle = "No Internal Battery"
        } else {
            heroTitle = "\(reading.currentPercent)%"
            let stateWord: String
            if reading.isCharging {
                stateWord = "Charging"
            } else if reading.isPluggedIn {
                stateWord = "Plugged In"
            } else {
                stateWord = "On Battery"
            }
            if let mins = reading.minutesRemaining {
                let tail = reading.isCharging ? "to full" : "remaining"
                heroSubtitle = "\(stateWord) \u{00B7} \(Self.formatMinutesRemaining(mins)) \(tail)"
            } else {
                heroSubtitle = "\(stateWord) \u{00B7} \(cond.title)"
            }
        }
        let banner =
            reached
            ? "Target Reached (\(config.chargeTarget.title)): Unplug to preserve battery"
            : nil
        return BatteryHealthSnapshot(
            isShown: isShown,
            reading: reading,
            condition: cond,
            chargeTarget: config.chargeTarget,
            isTargetReached: reached,
            justTriggeredTargetAlert: justTriggeredTargetAlert,
            heroTitle: heroTitle,
            heroSubtitle: heroSubtitle,
            targetBannerText: banner
        )
    }
}
