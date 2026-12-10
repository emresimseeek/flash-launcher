import FlashCore
import Foundation

/// Live computed summary emitted alongside each raw sample for the Bento live graph cards.
public struct MonitorBentoSnapshot: Sendable, Equatable {
    public let cpuPercent: Double?
    public let cpuCores: UInt32
    public let memoryUsedBytes: UInt64
    public let memoryTotalBytes: UInt64
    public let netRxBytesPerSec: Double?
    public let netTxBytesPerSec: Double?
    public let hasBattery: Bool
    public let batteryPercent: UInt32
    public let batteryOnPower: Bool
    public let batteryCharging: Bool
    public let hasDisk: Bool
    public let diskAvailableBytes: UInt64
    public let diskTotalBytes: UInt64
    public let diskName: String

    public init(
        cpuPercent: Double?,
        cpuCores: UInt32,
        memoryUsedBytes: UInt64,
        memoryTotalBytes: UInt64,
        netRxBytesPerSec: Double?,
        netTxBytesPerSec: Double?,
        hasBattery: Bool,
        batteryPercent: UInt32,
        batteryOnPower: Bool,
        batteryCharging: Bool,
        hasDisk: Bool,
        diskAvailableBytes: UInt64,
        diskTotalBytes: UInt64,
        diskName: String
    ) {
        self.cpuPercent = cpuPercent
        self.cpuCores = cpuCores
        self.memoryUsedBytes = memoryUsedBytes
        self.memoryTotalBytes = memoryTotalBytes
        self.netRxBytesPerSec = netRxBytesPerSec
        self.netTxBytesPerSec = netTxBytesPerSec
        self.hasBattery = hasBattery
        self.batteryPercent = batteryPercent
        self.batteryOnPower = batteryOnPower
        self.batteryCharging = batteryCharging
        self.hasDisk = hasDisk
        self.diskAvailableBytes = diskAvailableBytes
        self.diskTotalBytes = diskTotalBytes
        self.diskName = diskName
    }
}

/// Drives periodic `SystemSampler` reads while the System Monitor scope is open.
///
/// Re-arms a single `Scheduler` deadline only after each read completes, so slow reads never
/// overlap, and guards every delivery with a visit generation so late reads never land after
/// `clearMonitor()`.
@MainActor
public final class MonitorTicker {
    public static let interval: Duration = .seconds(1)
    public static let slowEvery = 5

    private let sampler: SystemSampler
    private let core: CoreClient
    private let scheduler: Scheduler
    private let log: LogSink
    private let queue = DispatchQueue(label: "flash.monitor", qos: .utility)

    private var visitID: UInt64 = 0
    private var isRunning = false
    private var samplingVisitID: UInt64?
    private var tickCount = 0
    private var nextTick: (any ScheduledWork)?
    private var readDurationsUs: [UInt64] = []
    private var previousSample: MonitorSample?

    /// Called on main after each accepted sample so the Bento cards can update live graphs.
    public var onSnapshot: (@MainActor (MonitorBentoSnapshot) -> Void)?
    /// Optional timing line writer for scope-entry and stop metrics.
    public var onTimingLine: (@MainActor (String) -> Void)?

    public init(sampler: SystemSampler, core: CoreClient, scheduler: Scheduler, log: LogSink) {
        self.sampler = sampler
        self.core = core
        self.scheduler = scheduler
        self.log = log
    }

    /// Starts sampling immediately and then once every `interval` until `stop()`.
    public func start() {
        stopInternal(clearCore: false)
        visitID &+= 1
        isRunning = true
        tickCount = 0
        readDurationsUs.removeAll(keepingCapacity: true)
        previousSample = nil
        runTick(visit: visitID)
    }

    /// Stops any scheduled tick, invalidates in-flight reads, logs metrics, and clears the core.
    public func stop() {
        stopInternal(clearCore: true)
    }

    private func stopInternal(clearCore: Bool) {
        let wasRunning = isRunning
        isRunning = false
        visitID &+= 1
        samplingVisitID = nil
        nextTick?.cancel()
        nextTick = nil
        previousSample = nil
        if wasRunning {
            let median = medianUs(readDurationsUs)
            let maxVal = readDurationsUs.max() ?? 0
            let line = "monitor ticks=\(tickCount) read_us_median=\(median) read_us_max=\(maxVal)"
            log.write(.info, line)
            onTimingLine?(line)
        }
        if clearCore {
            try? core.clearMonitor()
        }
    }

    private func runTick(visit: UInt64) {
        guard isRunning, visit == visitID, samplingVisitID != visit else { return }
        samplingVisitID = visit
        let includeSlow = (tickCount % Self.slowEvery) == 0
        let sampler = self.sampler
        queue.async { [weak self] in
            let t0 = uptimeNanoseconds()
            let sample = sampler.sample(includeSlow: includeSlow)
            let elapsedUs = (uptimeNanoseconds() &- t0) / 1_000
            DispatchQueue.main.async {
                self?.finishTick(visit: visit, sample: sample, elapsedUs: elapsedUs)
            }
        }
    }

    private func finishTick(visit: UInt64, sample: MonitorSample, elapsedUs: UInt64) {
        if samplingVisitID == visit {
            samplingVisitID = nil
        }
        guard isRunning, visit == visitID else { return }
        tickCount += 1
        readDurationsUs.append(elapsedUs)
        if tickCount == 1 {
            onTimingLine?("scope_entry monitor read_us=\(elapsedUs)")
        }
        do {
            try core.setMonitorSample(sample)
        } catch {
            log.write(.warn, "monitor sample rejected: \(error.kind)")
        }
        let snapshot = buildSnapshot(prev: previousSample, curr: sample)
        previousSample = sample
        onSnapshot?(snapshot)
        nextTick = scheduler.schedule(after: Self.interval) { [weak self] in
            self?.runTick(visit: visit)
        }
    }

    private func buildSnapshot(prev: MonitorSample?, curr: MonitorSample) -> MonitorBentoSnapshot {
        var cpuPct: Double?
        var rxBps: Double?
        var txBps: Double?
        if let prev {
            if curr.cpuBusyTicks >= prev.cpuBusyTicks, curr.cpuTotalTicks > prev.cpuTotalTicks {
                let deltaBusy = Double(curr.cpuBusyTicks - prev.cpuBusyTicks)
                let deltaTicks = Double(curr.cpuTotalTicks - prev.cpuTotalTicks)
                let hundred = 100
                let pctScale = Double(hundred)
                cpuPct = min(pctScale, max(0, (deltaBusy / deltaTicks) * pctScale))
            }
            if curr.takenAtNs > prev.takenAtNs,
                curr.netReceivedBytes >= prev.netReceivedBytes,
                curr.netSentBytes >= prev.netSentBytes
            {
                let dt = Double(curr.takenAtNs - prev.takenAtNs) / 1_000_000_000.0
                if dt > 0 {
                    rxBps = Double(curr.netReceivedBytes - prev.netReceivedBytes) / dt
                    txBps = Double(curr.netSentBytes - prev.netSentBytes) / dt
                }
            }
        }
        return MonitorBentoSnapshot(
            cpuPercent: cpuPct,
            cpuCores: curr.cpuCount,
            memoryUsedBytes: curr.memoryUsedBytes,
            memoryTotalBytes: curr.memoryTotalBytes,
            netRxBytesPerSec: rxBps,
            netTxBytesPerSec: txBps,
            hasBattery: curr.flags.contains(.hasBattery),
            batteryPercent: curr.batteryPercent,
            batteryOnPower: curr.flags.contains(.onPower),
            batteryCharging: curr.flags.contains(.charging),
            hasDisk: curr.flags.contains(.hasDisk),
            diskAvailableBytes: curr.diskAvailableBytes,
            diskTotalBytes: curr.diskTotalBytes,
            diskName: curr.diskName
        )
    }

    private func medianUs(_ values: [UInt64]) -> UInt64 {
        guard !values.isEmpty else { return 0 }
        let sorted = values.sorted()
        return sorted[sorted.count / 2]
    }
}
