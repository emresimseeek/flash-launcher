import Darwin
import Foundation

// Committed shortcut-to-window budgets (budgets only tighten).
let warmMedianBudgetMs = 50.0
let warmMaxBudgetMs = 100.0
let firstShowBudgetMs = 150.0
// Idle and memory: CPU in 10 s idle, the footprint ceiling, and the 50-cycle growth.
let idleCPUBudgetMs = 50.0
let footprintBudgetMB = 53.0
let cycleGrowthBudgetMB = 2.0
// The unchanged rescan of this Mac's app folders.
let rescanCPUBudgetMs = 50.0
// The empty window with eight pins, gated like shortcut-to-window.
let emptyStateWarmMedianBudgetMs = 50.0
// Settings open and close five times without growing by more than this.
let settingsGrowthBudgetMB = 2.0

/// Number of shows in a warm-latency measurement (1 cold/first + 10 warm).
let warmShowCount = 11
/// Rest between consecutive measured shows so hide animations finish.
private let interShowRestUs: useconds_t = 300_000
/// Shared idle measurement window and settle constants for on-vs-off comparisons.
let idleComparisonSettleSeconds: UInt32 = 3
let idleComparisonWindowSeconds: UInt32 = 30
/// Single-process idle check settle and window constants.
let idleSettleSeconds: UInt32 = 5
let idleWindowSeconds: UInt32 = 10
/// Settle pauses before reading physical footprint so SwiftUI/autorelease pools drain.
let footprintSettleSeconds: UInt32 = 1
let cycleFootprintSettleSeconds: UInt32 = 5

func ms(_ nanoseconds: Int64) -> Double {
    Double(nanoseconds) / 1e6
}

func fmt(_ value: Double) -> String {
    String(format: "%.1f", value)
}

func median(_ values: [Double]) -> Double {
    let sorted = values.sorted()
    guard !sorted.isEmpty else { return 0 }
    return sorted.count % 2 == 1
        ? sorted[sorted.count / 2] : (sorted[sorted.count / 2 - 1] + sorted[sorted.count / 2]) / 2
}

func footprintMB(_ pid: pid_t) throws -> Double {
    guard let usage = Rusage.read(pid: pid) else { throw UIFailure("proc_pid_rusage failed") }
    return bytesToMB(usage.footprintBytes)
}

/// One measured show: the posted hotkey, the handler, the panel becoming key and the first frame
/// that holds it, all on CLOCK_UPTIME_RAW.
struct ShowSample {
    var postedNs: Int64
    var handlerNs: Int64
    var keyNs: Int64
    var targetNs: Int64
    var timestampNs: Int64
    var durationNs: Int64

    var totalMs: Double { ms(targetNs - postedNs) }
    var deliveryMs: Double { ms(handlerNs - postedNs) }
    var renderMs: Double { ms(targetNs - keyNs) }
}

/// Posts the launcher hotkey `count` times, each time waiting for the show line and the focused
/// field, then hiding with Esc and resting briefly.
func measureShows(_ flash: LaunchedFlash, count: Int) throws -> [ShowSample] {
    var shows: [ShowSample] = []
    for _ in 0..<count {
        let before = flash.timing.lines(prefix: "show ").count
        // The timing line first, AX after: AX calls run on Flash's main thread and must not overlap the
        // interval being measured.
        let posted = KeyPoster.optionSpace()
        guard let line = flash.timing.waitForLine("show ", after: before, seconds: 2) else {
            throw UIFailure("no show line in the timing log")
        }
        guard AXReader.wait({ AXReader.panel(pid: flash.pid) != nil && AXReader.queryIsFocused(pid: flash.pid) })
        else { throw UIFailure("the panel is not on screen with the search field focused") }
        let fields = line.split(separator: " ").compactMap { Int64($0) }
        guard fields.count >= 5 else { throw UIFailure("a malformed show line") }
        let (handler, key, target) = (fields[0], fields[1], fields[2])
        guard handler >= Int64(posted), key >= handler, target > key else {
            throw UIFailure("show times out of order: posted \(posted) handler \(handler) key \(key) frame \(target)")
        }
        shows.append(
            ShowSample(
                postedNs: Int64(posted), handlerNs: handler, keyNs: key, targetNs: target,
                timestampNs: fields[3], durationNs: fields[4]))
        try hidePanel(flash)
        usleep(interShowRestUs)
    }
    return shows
}

/// Per-process idle metrics over a shared measurement window.
struct IdleReading {
    let cpuMsPer10s: Double
    let wakeupsPerSecond: Double
    let footprintMB: Double
    let billedEnergyDelta: Int64
}

/// Settles for `settleSeconds`, then measures CPU per 10 s, wakeups/s, and ending footprint for every pid in `pids`.
func measureIdle(
    pids: [pid_t], settleSeconds: UInt32 = idleComparisonSettleSeconds,
    windowSeconds: UInt32 = idleComparisonWindowSeconds
) throws -> [IdleReading] {
    if settleSeconds > 0 { sleep(settleSeconds) }
    let before = try pids.map { pid -> Rusage in
        guard let usage = Rusage.read(pid: pid) else { throw UIFailure("proc_pid_rusage failed for \(pid)") }
        return usage
    }
    sleep(windowSeconds)
    let after = try pids.map { pid -> Rusage in
        guard let usage = Rusage.read(pid: pid) else { throw UIFailure("proc_pid_rusage failed for \(pid)") }
        return usage
    }
    let window = Double(windowSeconds)
    let perTenScale = 10.0 / window
    return zip(before, after).map { start, end in
        let cpuMs = nsToMs(end.cpuNanoseconds - start.cpuNanoseconds) * perTenScale
        let wakeups = Double(end.idleWakeups - start.idleWakeups) / window
        let energy = Int64(end.billedEnergy) - Int64(start.billedEnergy)
        return IdleReading(
            cpuMsPer10s: cpuMs, wakeupsPerSecond: wakeups, footprintMB: bytesToMB(end.footprintBytes),
            billedEnergyDelta: energy)
    }
}

/// `vmmap --summary` and `footprint` of `pid` into the run's screenshot folder, for a footprint
/// miss: the regions say what grew. Both only read the process.
func memoryReport(_ pid: pid_t, name: String) -> String {
    guard let folder = shotsFolder else { return "no shots folder for the memory report" }
    var written: [String] = []
    for (tool, args) in [("/usr/bin/vmmap", ["--summary", "\(pid)"]), ("/usr/bin/footprint", ["\(pid)"])] {
        let out = folder.appending(path: "memory-\(name)-\(URL(filePath: tool).lastPathComponent).txt")
        if runTool(tool, arguments: args, writingTo: out) != nil {
            written.append(out.path(percentEncoded: false))
        }
    }
    return "memory report: \(written.joined(separator: ", "))"
}
