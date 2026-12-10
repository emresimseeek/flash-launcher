import FlashCore
import Foundation

/// Display mode for the compact Menu Bar Mini System Monitor title.
public enum MenuBarMonitorMode: String, CaseIterable, Sendable, Equatable {
    case compact
    case cpuOnly
    case memoryOnly
    case full

    /// Human-readable mode title shown in the menu bar dropdown and Flash menu.
    public var title: String {
        switch self {
        case .compact: "Compact"
        case .cpuOnly: "CPU Only"
        case .memoryOnly: "Memory Only"
        case .full: "Full"
        }
    }
}

/// Computed CPU, memory, and network throughput snapshot for the Menu Bar Mini System Monitor.
public struct MenuBarMonitorSnapshot: Sendable, Equatable {
    public let cpuPercent: Double?
    public let memoryPercent: Double
    public let memoryUsedBytes: UInt64
    public let memoryTotalBytes: UInt64
    public let netDownBytesPerSec: Double?
    public let netUpBytesPerSec: Double?

    public init(
        cpuPercent: Double?,
        memoryPercent: Double,
        memoryUsedBytes: UInt64,
        memoryTotalBytes: UInt64,
        netDownBytesPerSec: Double?,
        netUpBytesPerSec: Double?
    ) {
        self.cpuPercent = cpuPercent
        self.memoryPercent = memoryPercent
        self.memoryUsedBytes = memoryUsedBytes
        self.memoryTotalBytes = memoryTotalBytes
        self.netDownBytesPerSec = netDownBytesPerSec
        self.netUpBytesPerSec = netUpBytesPerSec
    }

    /// True when either CPU or memory utilization reaches or exceeds the high-load threshold (85%).
    public var isHighLoad: Bool {
        let threshold = MenuBarMonitorMetrics.highLoadThresholdPercent
        let cpuHigh = (cpuPercent ?? 0) >= threshold
        let memHigh = memoryPercent >= threshold
        return cpuHigh || memHigh
    }

    /// Derives a snapshot from two consecutive raw `MonitorSample` readings (or the first sample alone).
    public static func from(previous: MonitorSample?, current: MonitorSample) -> MenuBarMonitorSnapshot {
        let scale = MenuBarMonitorMetrics.percentScale
        let memoryPercent: Double
        if current.memoryTotalBytes > 0 {
            let ratio = Double(current.memoryUsedBytes) / Double(current.memoryTotalBytes)
            memoryPercent = min(scale, max(0, ratio * scale))
        } else {
            memoryPercent = 0
        }

        var cpuPercent: Double?
        var netDown: Double?
        var netUp: Double?
        if let previous {
            if current.cpuBusyTicks >= previous.cpuBusyTicks, current.cpuTotalTicks > previous.cpuTotalTicks {
                let deltaBusy = Double(current.cpuBusyTicks - previous.cpuBusyTicks)
                let deltaTotal = Double(current.cpuTotalTicks - previous.cpuTotalTicks)
                cpuPercent = min(scale, max(0, (deltaBusy / deltaTotal) * scale))
            }
            if current.takenAtNs > previous.takenAtNs,
                current.netReceivedBytes >= previous.netReceivedBytes,
                current.netSentBytes >= previous.netSentBytes
            {
                let dt = Double(current.takenAtNs - previous.takenAtNs) / MenuBarMonitorMetrics.nanosecondsPerSecond
                if dt > 0 {
                    netDown = Double(current.netReceivedBytes - previous.netReceivedBytes) / dt
                    netUp = Double(current.netSentBytes - previous.netSentBytes) / dt
                }
            }
        }

        return MenuBarMonitorSnapshot(
            cpuPercent: cpuPercent,
            memoryPercent: memoryPercent,
            memoryUsedBytes: current.memoryUsedBytes,
            memoryTotalBytes: current.memoryTotalBytes,
            netDownBytesPerSec: netDown,
            netUpBytesPerSec: netUp
        )
    }
}

/// Pure value-type state and compact formatters for the Menu Bar Mini System Monitor.
/// Defaults to disabled (`isEnabled == false`) so idle apps allocate zero timers and zero status items.
public struct MenuBarMonitorModel: Sendable, Equatable {
    private static let posixLocale = Locale(identifier: "en_US_POSIX")

    public var isEnabled: Bool
    public var mode: MenuBarMonitorMode
    public var latestSnapshot: MenuBarMonitorSnapshot?

    public init(
        isEnabled: Bool = false,
        mode: MenuBarMonitorMode = .compact,
        latestSnapshot: MenuBarMonitorSnapshot? = nil
    ) {
        self.isEnabled = isEnabled
        self.mode = mode
        self.latestSnapshot = latestSnapshot
    }

    /// True when the most recent snapshot exceeds the high-load threshold (85%).
    public var isHighLoad: Bool {
        latestSnapshot?.isHighLoad ?? false
    }

    /// SF Symbol name reflecting normal or high-load status.
    public var symbolName: String {
        isHighLoad ? MenuBarMonitorMetrics.highLoadSymbolName : MenuBarMonitorMetrics.normalSymbolName
    }

    /// Compact status text rendered directly inside the menu bar item.
    public var barTitle: String {
        let cpuText = Self.formatPercent(latestSnapshot?.cpuPercent)
        let memText = Self.formatPercent(latestSnapshot?.memoryPercent)
        let sep = MenuBarMonitorMetrics.separator
        switch mode {
        case .compact:
            return "CPU \(cpuText)\(sep)RAM \(memText)"
        case .cpuOnly:
            return "CPU \(cpuText)"
        case .memoryOnly:
            return "RAM \(memText)"
        case .full:
            let down = Self.formatCompactRate(latestSnapshot?.netDownBytesPerSec)
            return "CPU \(cpuText)\(sep)RAM \(memText)\(sep)\(MenuBarMonitorMetrics.downArrow)\(down)"
        }
    }

    /// Short status label for menus (`Off` when disabled, otherwise the active mode title).
    public var statusSummary: String {
        isEnabled ? mode.title : "Off"
    }

    /// Detailed CPU summary line shown inside the status item dropdown menu.
    public var cpuMenuLine: String {
        let pct = Self.formatPercent(latestSnapshot?.cpuPercent)
        if let cpu = latestSnapshot?.cpuPercent, cpu >= MenuBarMonitorMetrics.highLoadThresholdPercent {
            return "CPU: \(pct) (High Load)"
        }
        return "CPU: \(pct)"
    }

    /// Detailed memory summary line shown inside the status item dropdown menu.
    public var memoryMenuLine: String {
        guard let snap = latestSnapshot else {
            return "Memory: \(MenuBarMonitorMetrics.placeholder)"
        }
        let pct = Self.formatPercent(snap.memoryPercent)
        let used = Self.formatGigabytes(snap.memoryUsedBytes)
        let total = Self.formatGigabytes(snap.memoryTotalBytes)
        let suffix = snap.memoryPercent >= MenuBarMonitorMetrics.highLoadThresholdPercent ? " (High Load)" : ""
        return "Memory: \(pct) (\(used) / \(total))\(suffix)"
    }

    /// Detailed network throughput summary line shown inside the status item dropdown menu.
    public var networkMenuLine: String {
        let down = Self.formatRatePerSecond(latestSnapshot?.netDownBytesPerSec)
        let up = Self.formatRatePerSecond(latestSnapshot?.netUpBytesPerSec)
        return
            "Network: \(MenuBarMonitorMetrics.downArrow) \(down)\(MenuBarMonitorMetrics.separator)\(MenuBarMonitorMetrics.upArrow) \(up)"
    }

    /// Tooltip string combining CPU, memory, and network lines.
    public var toolTip: String {
        "\(cpuMenuLine)\n\(memoryMenuLine)\n\(networkMenuLine)"
    }

    public mutating func enable() {
        isEnabled = true
    }

    public mutating func disable() {
        isEnabled = false
        latestSnapshot = nil
    }

    public mutating func toggle() {
        if isEnabled {
            disable()
        } else {
            enable()
        }
    }

    public mutating func setMode(_ newMode: MenuBarMonitorMode) {
        mode = newMode
    }

    public mutating func update(snapshot: MenuBarMonitorSnapshot) {
        latestSnapshot = snapshot
    }

    // MARK: Formatting

    /// Formats a percentage in `[0, 100]` as an integer string (`14%`) or `--` when unavailable.
    public static func formatPercent(_ value: Double?) -> String {
        guard let value, value.isFinite else {
            return MenuBarMonitorMetrics.placeholder
        }
        let bounded = min(MenuBarMonitorMetrics.percentScale, max(0, value))
        return "\(Int(bounded.rounded()))%"
    }

    /// Formats a byte rate into a compact width-friendly string (`0K`, `240K`, `1.2M`, `1.5G`).
    public static func formatCompactRate(_ bytesPerSec: Double?) -> String {
        guard let raw = bytesPerSec, raw.isFinite, raw > 0 else {
            return "0K"
        }
        if raw < MenuBarMonitorMetrics.mebibyte {
            let kb = Int((raw / MenuBarMonitorMetrics.kibibyte).rounded())
            return "\(kb)K"
        }
        if raw < MenuBarMonitorMetrics.gibibyte {
            let mb = raw / MenuBarMonitorMetrics.mebibyte
            return String(format: "%.1fM", locale: posixLocale, mb)
        }
        let gb = raw / MenuBarMonitorMetrics.gibibyte
        return String(format: "%.1fG", locale: posixLocale, gb)
    }

    /// Formats a byte rate with a `/s` suffix (`240K/s`, `1.2M/s`).
    public static func formatRatePerSecond(_ bytesPerSec: Double?) -> String {
        "\(formatCompactRate(bytesPerSec))/s"
    }

    /// Formats a byte count in binary gigabytes (`9.9 GB`, `16.0 GB`).
    public static func formatGigabytes(_ bytes: UInt64) -> String {
        let gb = Double(bytes) / MenuBarMonitorMetrics.gibibyte
        return String(format: "%.1f GB", locale: posixLocale, gb)
    }
}
