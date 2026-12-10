import AppKit
import Foundation
import IOKit
import IOKit.ps

/// Live driver owning lazy `BatteryHealthOverlayPanel`, strictly read-only IOKit `AppleSmartBattery`
/// / `IOPSCopyPowerSourcesInfo` telemetry, and an active-only 60s `Timer`.
/// Holds `panel == nil`, `refreshTimer == nil`, and zero CPU while hidden with charge target Off.
@MainActor
public final class LiveBatteryHealthDriver: BatteryHealthDriver {
    public private(set) var panel: BatteryHealthOverlayPanel?
    private var refreshTimer: Timer?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let usesSystemIOKit: Bool
    private let startsTimer: Bool

    public var onSelectTarget: (@MainActor (BatteryChargeTarget) -> Void)?
    public var onRefresh: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?
    public var onTimerTick: (@MainActor () -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public var hasRefreshTimer: Bool {
        refreshTimer != nil
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        usesSystemIOKit: Bool = true,
        startsTimer: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.usesSystemIOKit = usesSystemIOKit
        self.startsTimer = startsTimer
    }

    public func showOrUpdate(snapshot: BatteryHealthSnapshot) {
        guard snapshot.isShown else {
            hide()
            return
        }
        ensurePanel().showOrUpdate(snapshot: snapshot)
    }

    public func hide() {
        panel?.tearDown()
        panel = nil
    }

    public func readBattery() -> BatteryReading {
        guard usesSystemIOKit else { return .desktopAC }
        if let smart = Self.readSmartBattery() {
            return smart
        }
        return Self.readIOPowerSourcesFallback()
    }

    public func setRefreshTimerActive(_ active: Bool) {
        guard active, startsTimer else {
            stopTimer()
            return
        }
        guard refreshTimer == nil else { return }
        refreshTimer = Timer.scheduledTimer(
            withTimeInterval: BatteryHealthMetrics.refreshIntervalSeconds,
            repeats: true
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.onTimerTick?()
            }
        }
    }

    public func tearDown() {
        stopTimer()
        hide()
    }

    private func ensurePanel() -> BatteryHealthOverlayPanel {
        if let panel {
            return panel
        }
        let created = BatteryHealthOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onSelectTarget = { [weak self] target in self?.onSelectTarget?(target) }
        created.onRefresh = { [weak self] in self?.onRefresh?() }
        created.onClose = { [weak self] in self?.onClose?() }
        panel = created
        return created
    }

    private func stopTimer() {
        refreshTimer?.invalidate()
        refreshTimer = nil
    }

    /// Strictly read-only IOKit `AppleSmartBattery` lookup (never writes SMC, never reads serial/UUID).
    private static func readSmartBattery() -> BatteryReading? {
        guard let matching = IOServiceMatching("AppleSmartBattery") else { return nil }
        let service = IOServiceGetMatchingService(kIOMainPortDefault, matching)
        guard service != 0 else { return nil }
        defer { IOObjectRelease(service) }

        var rawProps: Unmanaged<CFMutableDictionary>?
        guard IORegistryEntryCreateCFProperties(service, &rawProps, kCFAllocatorDefault, 0) == KERN_SUCCESS,
            let dict = rawProps?.takeRetainedValue() as? [String: Any]
        else {
            return nil
        }

        if let installed = dict["BatteryInstalled"] as? Bool, !installed {
            return .desktopAC
        }

        let currentCap = dict["CurrentCapacity"] as? Int
        let maxCap = dict["MaxCapacity"] as? Int
        let rawMaxMah = (dict["AppleRawMaxCapacity"] as? Int) ?? maxCap
        let designMah = dict["DesignCapacity"] as? Int

        let percent: Int
        if let currentCap, let maxCap, maxCap > 0 {
            if maxCap <= BatteryHealthMetrics.maxPercent {
                percent = currentCap
            } else {
                percent = Int(((Double(currentCap) / Double(maxCap)) * BatteryHealthMetrics.percentScale).rounded())
            }
        } else {
            percent = 0
        }

        let isCharging = (dict["IsCharging"] as? Bool) ?? false
        let isPluggedIn = (dict["ExternalConnected"] as? Bool) ?? isCharging
        let cycleCount = dict["CycleCount"] as? Int
        let healthPct = BatteryHealthModel.computeMaxCapacityPercent(maxMah: rawMaxMah, designMah: designMah)

        let tempC: Double?
        if let rawTemp = dict["Temperature"] as? Int, rawTemp > 0 {
            tempC =
                (Double(rawTemp) / BatteryHealthMetrics.deciKelvinScale) - BatteryHealthMetrics.kelvinToCelsiusOffset
        } else {
            tempC = nil
        }

        let watts: Double?
        if let mv = dict["Voltage"] as? Int, let ma = dict["InstantAmperage"] as? Int, mv > 0 {
            let signedMa = Int64(bitPattern: UInt64(bitPattern: Int64(ma)))
            watts = (Double(mv) * Double(signedMa)) / BatteryHealthMetrics.microWattsPerWatt
        } else {
            watts = nil
        }

        let mins = dict["TimeRemaining"] as? Int
        return BatteryReading(
            hasBattery: true,
            currentPercent: percent,
            isCharging: isCharging,
            isPluggedIn: isPluggedIn,
            cycleCount: cycleCount,
            maxCapacityPercent: healthPct,
            designCapacityMah: designMah,
            maxCapacityMah: rawMaxMah,
            temperatureCelsius: tempC,
            watts: watts,
            minutesRemaining: mins
        )
    }

    /// Fallback read-only `IOPSCopyPowerSourcesInfo` reader when `AppleSmartBattery` is unavailable.
    private static func readIOPowerSourcesFallback() -> BatteryReading {
        guard let blob = IOPSCopyPowerSourcesInfo()?.takeRetainedValue(),
            let list = IOPSCopyPowerSourcesList(blob)?.takeRetainedValue() as? [CFTypeRef],
            !list.isEmpty
        else {
            return .desktopAC
        }
        for source in list {
            guard let desc = IOPSGetPowerSourceDescription(blob, source)?.takeUnretainedValue() as? [String: Any] else {
                continue
            }
            let current = desc[kIOPSCurrentCapacityKey] as? Int ?? 0
            let maxCap = desc[kIOPSMaxCapacityKey] as? Int ?? BatteryHealthMetrics.maxPercent
            let pct =
                maxCap > 0
                ? Int(((Double(current) / Double(maxCap)) * BatteryHealthMetrics.percentScale).rounded())
                : current
            let isCharging = (desc[kIOPSIsChargingKey] as? Bool) ?? false
            let state = desc[kIOPSPowerSourceStateKey] as? String
            let isPlugged = (state == kIOPSACPowerValue) || isCharging
            let mins =
                isCharging
                ? (desc[kIOPSTimeToFullChargeKey] as? Int)
                : (desc[kIOPSTimeToEmptyKey] as? Int)
            return BatteryReading(
                hasBattery: true,
                currentPercent: pct,
                isCharging: isCharging,
                isPluggedIn: isPlugged,
                minutesRemaining: mins
            )
        }
        return .desktopAC
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites.
/// Never touches IOKit power sources or creates windows/timers.
@MainActor
public final class RecordingBatteryHealthDriver: BatteryHealthDriver {
    public private(set) var isShown = false
    public private(set) var hasRefreshTimer = false
    public private(set) var readCount = 0
    public private(set) var updateCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var lastSnapshot: BatteryHealthSnapshot?

    public var seededReading: BatteryReading

    public var onSelectTarget: (@MainActor (BatteryChargeTarget) -> Void)?
    public var onRefresh: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?
    public var onTimerTick: (@MainActor () -> Void)?

    public init(seededReading: BatteryReading = .desktopAC) {
        self.seededReading = seededReading
    }

    public func showOrUpdate(snapshot: BatteryHealthSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        isShown = snapshot.isShown
    }

    public func hide() {
        isShown = false
    }

    public func readBattery() -> BatteryReading {
        readCount += 1
        return seededReading
    }

    public func setRefreshTimerActive(_ active: Bool) {
        hasRefreshTimer = active
    }

    public func tearDown() {
        isShown = false
        hasRefreshTimer = false
        tearDownCount += 1
    }
}
