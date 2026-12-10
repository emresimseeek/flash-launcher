import Carbon.HIToolbox
import CoreGraphics
import Foundation

// Clipboard and key watcher budgets (budgets only tighten).
let idleOnMinusOffCPUBudgetMs = 4.0
let idleOnMinusOffWakeupsPerSecond = 1.0
let typingCPUPerKeyBudgetUs = 100.0
let tapLatencyBudgetUs = 1000.0
let textReadBudgetMs = 4.0
let pngReadBudgetMs = 5.0
let pngTotalBudgetMs = 19.0
let typeLatencyBudgetMs = 4.0
let pasteLatencyBudgetMs = 6.0
let expansionMemoryBudgetMB = 2.0

/// Minimum clipboard-watcher ticks expected in a 30 s window (proves App Nap did not throttle it).
private let minTicksPer30s = 50
/// Measured typing burst count and inter-key pacing.
private let typedKeyCount = 1000
private let typedKeyIntervalUs: useconds_t = 5_000
/// Minimum PNG payload size for the 5 MiB copy-cost budget.
private let minPNGBytes = 5 << 20
/// Number of typed and pasted expansions in the expansion-latency step.
private let expansionRuns = 10
/// Number of copies and expansions in the memory-stability step.
private let memoryCopyCycles = 100
private let memoryExpansionCycles = 100
/// Settle pause after the warm-up round before taking the baseline footprint.
private let warmFootprintSettleSeconds: UInt32 = 2

func idleOnVsOff(_ state: RunState) throws -> String {
    let flash = state.current
    let seedOff = try launchSecondFlash(
        state, "idle-off", combo: "ctrl+alt+shift+cmd+F13", extra: ["--watchers", "off"])
    let offEditor = try secondFlashSettings(seedOff, key: kVK_F13)
    _ = try offEditor.add(name: "Off", keyword: "hhof", text: "flash-ui-test-off")
    try offEditor.close()
    stopSecondFlash(state, seedOff)
    let seedOn = try launchSecondFlash(state, "idle-on", combo: "ctrl+alt+shift+cmd+F14")
    let onEditor = try secondFlashSettings(seedOn, key: kVK_F14)
    _ = try onEditor.add(name: "On", keyword: "hhon", text: "flash-ui-test-on")
    try onEditor.close()
    stopSecondFlash(state, seedOn)
    let off = try launchSecondFlash(
        state, "idle-off", combo: "ctrl+alt+shift+cmd+F13", extra: ["--watchers", "off"], relaunch: true)
    defer { stopSecondFlash(state, off) }
    let on = try launchSecondFlash(state, "idle-on", combo: "ctrl+alt+shift+cmd+F14", relaunch: true)
    defer { stopSecondFlash(state, on) }
    _ = AXReader.wait(5) { !flashTaps(on.pid).isEmpty }
    guard !flashTaps(on.pid).isEmpty else { throw UIFailure("the on instance has no tap") }
    guard flashTaps(off.pid).isEmpty else { throw UIFailure("the off instance has a tap") }
    let ticksBefore = on.timing.lines(prefix: "watch ticks=").count
    let readings = try measureIdle(pids: [on.pid, off.pid, flash.pid])
    let (onIdle, offIdle, mainIdle) = (readings[0], readings[1], readings[2])
    let energy = onIdle.billedEnergyDelta - offIdle.billedEnergyDelta
    let ticks =
        on.timing.waitForLine("watch ticks=", after: ticksBefore, seconds: 5)
        .flatMap { TimingLog.fields($0)["ticks"] }.flatMap { Int($0) } ?? 0
    let summary =
        "on_cpu_ms_10s=\(fmt(onIdle.cpuMsPer10s)) off_cpu_ms_10s=\(fmt(offIdle.cpuMsPer10s)) main_cpu_ms_10s=\(fmt(mainIdle.cpuMsPer10s)) on_wakeups_s=\(fmt(onIdle.wakeupsPerSecond)) off_wakeups_s=\(fmt(offIdle.wakeupsPerSecond)) on_footprint_mb=\(fmt(onIdle.footprintMB)) off_footprint_mb=\(fmt(offIdle.footprintMB)) energy_delta=\(energy) ticks=\(ticks)"
    guard onIdle.cpuMsPer10s - offIdle.cpuMsPer10s <= idleOnMinusOffCPUBudgetMs else {
        throw UIFailure("idle on-off CPU: \(summary)")
    }
    guard onIdle.wakeupsPerSecond - offIdle.wakeupsPerSecond <= idleOnMinusOffWakeupsPerSecond else {
        throw UIFailure("idle on-off wakeups: \(summary)")
    }
    guard onIdle.cpuMsPer10s <= idleCPUBudgetMs, mainIdle.cpuMsPer10s <= idleCPUBudgetMs else {
        throw UIFailure("idle CPU gate: \(summary)")
    }
    guard onIdle.footprintMB <= footprintBudgetMB else { throw UIFailure("footprint gate: \(summary)") }
    guard ticks >= minTicksPer30s else {
        throw UIFailure("the poll ticked \(ticks) times in 30 s (App Nap?): \(summary)")
    }
    return summary
}

func typingCost(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "typing.txt")
    defer { doc.close() }
    // Resets the tap's min/max latency counters so the reading covers only the burst below.
    _ = flashTaps(flash.pid)
    guard let before = Rusage.read(pid: flash.pid) else { throw UIFailure("proc_pid_rusage failed") }
    let letters: [Int] = [kVK_ANSI_A, kVK_ANSI_B, kVK_ANSI_C, kVK_ANSI_D, kVK_ANSI_E]
    try doc.post("letters") {
        for index in 0..<typedKeyCount {
            KeyPoster.tap(letters[index % letters.count])
            usleep(typedKeyIntervalUs)
        }
    }
    guard let after = Rusage.read(pid: flash.pid) else { throw UIFailure("proc_pid_rusage failed") }
    let tap = flashTaps(flash.pid).first
    let perKey = nsToMs(after.cpuNanoseconds - before.cpuNanoseconds) * 1000 / Double(typedKeyCount)
    let summary =
        "cpu_us_per_key=\(fmt(perKey)) tap_avg_us=\(fmt(Double(tap?.avgUsecLatency ?? -1))) tap_min_us=\(fmt(Double(tap?.minUsecLatency ?? -1))) tap_max_us=\(fmt(Double(tap?.maxUsecLatency ?? -1)))"
    guard perKey <= typingCPUPerKeyBudgetUs else { throw UIFailure("typing cost \(summary)") }
    guard let tap else { throw UIFailure("Flash has no tap: \(summary)") }
    guard tap.avgUsecLatency != 0 || tap.minUsecLatency != 0 || tap.maxUsecLatency != 0 else {
        return summary + " tap_latency=unmeasured"
    }
    guard Double(tap.avgUsecLatency) <= tapLatencyBudgetUs else { throw UIFailure("tap latency \(summary)") }
    return summary + " tap_latency=measured"
}

func copyCost(_ state: RunState) throws -> String {
    let flash = state.current
    var reads: [String: [Double]] = [:]
    var totals: [String: [Double]] = [:]
    func copy(_ label: String, _ write: () -> Void) throws {
        let seen = flash.timing.lines(prefix: "clip ").count
        write()
        guard let line = flash.timing.waitForLine("clip ", after: seen, seconds: 5) else {
            throw UIFailure("no clip line for \(label)")
        }
        let kv = TimingLog.fields(line)
        guard let t0 = kv["t_seen"].flatMap(Int64.init), let t1 = kv["t_read"].flatMap(Int64.init),
            let t2 = kv["t_done"].flatMap(Int64.init), kv["skipped"] == "-"
        else { throw UIFailure("\(label): \(line)") }
        reads[label, default: []].append(ms(t1 - t0))
        totals[label, default: []].append(ms(t2 - t0))
    }
    let kib = String(repeating: "flash-ui-test-k", count: 70)
    let mib = String(repeating: "flash-ui-test-m", count: 70_000)
    guard let png = PasteboardGuard.image(sidePixels: 1320, png: true),
        let tiff = PasteboardGuard.image(sidePixels: 2300, png: false)
    else { throw UIFailure("the test images could not be made") }
    guard png.count >= minPNGBytes else {
        let size = fmt(bytesToMB(UInt64(png.count)))
        throw UIFailure("the test PNG is \(size) MiB, under the 5 MiB the budgets are for")
    }
    for index in 0..<5 {
        try copy("text1k") { PasteboardGuard.write(kib + "\(index)") }
        try copy("text1m") { PasteboardGuard.write(mib + "\(index)") }
        var unique = png
        unique.append(UInt8(index))
        try copy("png5m") { PasteboardGuard.writePNG(unique) }
    }
    try copy("tiff20m") { PasteboardGuard.writeTIFF(tiff) }
    let summary =
        ["text1k", "text1m", "png5m", "tiff20m"].map { label in
            "\(label)_read_ms=\(fmt(median(reads[label] ?? []))) \(label)_total_ms=\(fmt(median(totals[label] ?? [])))"
        }.joined(separator: " ")
        + " png_mb=\(fmt(bytesToMB(UInt64(png.count)))) tiff_mb=\(fmt(bytesToMB(UInt64(tiff.count))))"
    guard median(reads["text1m"] ?? []) <= textReadBudgetMs else { throw UIFailure("1 MiB text read: \(summary)") }
    guard median(reads["png5m"] ?? []) <= pngReadBudgetMs else { throw UIFailure("PNG read: \(summary)") }
    guard median(totals["png5m"] ?? []) <= pngTotalBudgetMs else { throw UIFailure("PNG total: \(summary)") }
    return summary
}

func expansionLatency(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "latency.txt")
    defer { doc.close() }
    var typed: [Double] = []
    var handoff: [Double] = []
    for _ in 0..<expansionRuns {
        let seen = flash.timing.lines(prefix: "expand ").count
        try doc.post("tktk") { try KeyPoster.text("tkt") }
        let last = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
        KeyPoster.tap(kVK_ANSI_K)
        let line = try expandLine(flash, after: seen)
        guard let tLast = line["t_last"].flatMap(UInt64.init), let tFirst = line["t_first"].flatMap(UInt64.init),
            let tKey = line["t_key"].flatMap(UInt64.init)
        else { throw UIFailure("expand line without clocks") }
        typed.append(ms(Int64(tLast) - Int64(last)))
        handoff.append(ms(Int64(tFirst) - Int64(tKey)))
        try doc.post("space") { try KeyPoster.text(" ") }
    }
    let sentinel = "flash-ui-latency-sentinel"
    PasteboardGuard.write(sentinel)
    var pasted: [Double] = []
    for _ in 0..<expansionRuns {
        let pastes = flash.timing.lines(prefix: "paste ").count
        try doc.post("tkpp") { try KeyPoster.text("tkp") }
        let last = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
        KeyPoster.tap(kVK_ANSI_P)
        guard let line = flash.timing.waitForLine("paste ", after: pastes, seconds: 3),
            let posted = line.split(separator: " ").dropFirst(2).first.flatMap({ UInt64($0) })
        else { throw UIFailure("no paste line") }
        pasted.append(ms(Int64(posted) - Int64(last)))
        _ = AXReader.wait(2) { PasteboardGuard.string == sentinel }
        try doc.post("space") { try KeyPoster.text(" ") }
    }
    let summary =
        "type_median_ms=\(fmt(median(typed))) paste_median_ms=\(fmt(median(pasted))) handoff_median_ms=\(fmt(median(handoff))) type_max_ms=\(fmt(typed.max() ?? 0)) paste_max_ms=\(fmt(pasted.max() ?? 0))"
    guard median(typed) <= typeLatencyBudgetMs else { throw UIFailure("TYPE latency \(summary)") }
    guard median(pasted) <= pasteLatencyBudgetMs else { throw UIFailure("PASTE latency \(summary)") }
    return summary
}

func memoryAfterCycles(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "memory.txt")
    defer { doc.close() }
    func cycles(copies: Int, expansions: Int, label: String) throws {
        for index in 0..<copies {
            let seen = flash.timing.lines(prefix: "clip ").count
            PasteboardGuard.write("flash-ui-test-memory-\(label)-\(index)")
            guard let line = flash.timing.waitForLine("clip ", after: seen, seconds: 3), line.hasSuffix("skipped=-")
            else { throw UIFailure("\(label) copy \(index) of \(copies) was not recorded") }
        }
        for index in 0..<expansions {
            let seen = flash.timing.lines(prefix: "expand ").count
            try doc.post("tktk") { try KeyPoster.text("tktk") }
            let line = try expandLine(flash, after: seen)
            guard line["refused"] == "-" else {
                throw UIFailure("\(label) expansion \(index) of \(expansions) was refused: \(line["refused"] ?? "?")")
            }
            try doc.post("space") { try KeyPoster.text(" ") }
        }
    }
    try cycles(copies: memoryCopyCycles, expansions: expansionRuns, label: "warm")
    sleep(warmFootprintSettleSeconds)
    guard let before = Rusage.read(pid: flash.pid) else { throw UIFailure("proc_pid_rusage failed") }
    try cycles(copies: memoryCopyCycles, expansions: memoryExpansionCycles, label: "run")
    sleep(cycleFootprintSettleSeconds)
    guard let after = Rusage.read(pid: flash.pid) else { throw UIFailure("proc_pid_rusage failed") }
    let delta = bytesToMB(Int64(after.footprintBytes) - Int64(before.footprintBytes))
    let totalCycles = Double(memoryCopyCycles + memoryExpansionCycles)
    let summary =
        "delta_mb=\(fmt(delta)) per_cycle_kb=\(fmt(delta * 1024 / totalCycles)) before_mb=\(fmt(bytesToMB(before.footprintBytes))) after_mb=\(fmt(bytesToMB(after.footprintBytes)))"
    guard delta <= expansionMemoryBudgetMB else { throw UIFailure("footprint grew: \(summary)") }
    guard delta >= -expansionMemoryBudgetMB else { return summary + " memory=unmeasured" }
    return summary + " memory=measured"
}
