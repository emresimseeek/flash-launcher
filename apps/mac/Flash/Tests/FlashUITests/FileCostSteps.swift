import Carbon.HIToolbox
import Foundation

// File search budgets (budgets only tighten).
let filesScanWallBudgetS = 1.0
let filesScanCPUBudgetS = 1.0
let filesLiveChangeBudgetS = 3.0
/// How long a live change may take before the step gives up.
let filesLiveWaitS = 5.0
let filesScopeMedianBudgetMs = 50.0
let filesScopeMaxBudgetMs = 65.0
let filesRootMedianBudgetMs = 100.0
let filesRootMaxBudgetMs = 150.0
let filesFastBlockOnMinusOffBudgetMs = 5.0
let filesIdleOnMinusOffCPUBudgetMs = 10.0
let filesIdleOnMinusOffWakeupsPerSecond = 1.0
let filesScanMemoryBudgetMB = 8.0
let filesSearchMemoryBudgetMB = 2.0

/// Folders-only tree shape for the progress check (spans multiple 250 ms progress ticks).
let progressTreeShape = (top: 50, mid: 50, leaf: 50)

func firstScan(_ state: RunState, _ flash: LaunchedFlash, tree: ScratchTree, madeIn: TimeInterval) throws -> String {
    let want = "entries=\(tree.indexed)"
    guard waitForReadyIndex(flash, entries: tree.indexed) else {
        throw UIFailure("no ready index of \(tree.indexed) entries: \(flash.timing.lines(prefix: "index ").suffix(3))")
    }
    let after = flash.ready["fda"] == "denied" ? "status files_access" : "status files_none"
    var nextStatus: String?
    var indexingFirst = false
    _ = AXReader.wait(2) {
        let all = flash.timing.lines
        let readyAt = all.firstIndex { $0.hasPrefix("index state=3") && $0.contains(want + " ") } ?? all.count
        indexingFirst = all.firstIndex(of: "status files_indexing").map { $0 < readyAt } ?? false
        nextStatus = all[min(readyAt, all.count)...].first { $0.hasPrefix("status files_") }
        return nextStatus != nil
    }
    guard indexingFirst else { throw UIFailure("the scan showed no status files_indexing before READY") }
    guard nextStatus == after else {
        throw UIFailure("after READY the status reads \(nextStatus ?? "nothing"), not \(after)")
    }
    let scanning = flash.timing.lines(prefix: "index state=2")
    let (wall, cpu) = scanTimes(flash)
    let rate = wall > 0 ? Double(tree.indexed) / wall : 0
    let low = try lowPriorityScan(state, tree: tree)
    let grows = try scanProgressGrows(state)
    let summary =
        "wall_s=\(fmt(wall)) cpu_s=\(fmt(cpu)) entries=\(tree.indexed) entries_per_s=\(Int(rate)) tree_s=\(fmt(madeIn)) progress=\(scanning.count) \(low) \(grows)"
    guard wall >= 0, wall <= filesScanWallBudgetS else {
        throw UIFailure("the first scan took \(fmt(wall)) s (budget \(fmt(filesScanWallBudgetS)) s): \(summary)")
    }
    guard cpu >= 0, cpu <= filesScanCPUBudgetS else {
        throw UIFailure("the first scan used \(fmt(cpu)) s of CPU (budget \(fmt(filesScanCPUBudgetS)) s): \(summary)")
    }
    return summary
}

private func lowPriorityScan(_ state: RunState, tree: ScratchTree) throws -> String {
    let secondary = try launchFilesFlash(
        state, tree: tree, name: "files-low",
        options: FilesFlashOptions(combo: "ctrl+alt+shift+cmd+F10", extra: ["--power-override", "low"]))
    defer { stopSecondFlash(state, secondary) }
    guard secondary.timing.waitForLine("files priority=low", seconds: 5) != nil else {
        throw UIFailure(
            "the LOW instance does not run at low priority: \(secondary.timing.lines(prefix: "files priority"))")
    }
    guard waitForReadyIndex(secondary, entries: tree.indexed) else {
        throw UIFailure("the LOW scan gave no ready index: \(secondary.timing.lines(prefix: "index ").suffix(3))")
    }
    let counts = scannedCounts(secondary)
    let grew = zip(counts, counts.dropFirst()).contains { $1 > $0 }
    let (wall, cpu) = scanTimes(secondary)
    let scanned = counts.map(String.init).joined(separator: "/")
    return
        "low_wall_s=\(fmt(wall)) low_cpu_s=\(fmt(cpu)) low_progress=\(counts.count) low_scanned=\(scanned) low_grew=\(grew ? 1 : 0)"
}

private func scanProgressGrows(_ state: RunState) throws -> String {
    let made = Date()
    let tree = try ScratchTree.makeFolders(
        in: state.scratch.path("files-progress-tree"), top: progressTreeShape.top, mid: progressTreeShape.mid,
        leaf: progressTreeShape.leaf)
    let madeIn = Date().timeIntervalSince(made)
    defer { try? FileManager.default.removeItem(at: tree.root) }
    let secondary = try launchFilesFlash(
        state, tree: tree, name: "files-progress", options: FilesFlashOptions(combo: "ctrl+alt+shift+cmd+F10"))
    defer { stopSecondFlash(state, secondary) }
    guard waitForReadyIndex(secondary, entries: tree.indexed) else {
        throw UIFailure("the progress tree gave no ready index: \(secondary.timing.lines(prefix: "index ").suffix(3))")
    }
    let counts = scannedCounts(secondary)
    let (wall, _) = scanTimes(secondary)
    let summary =
        "grow_entries=\(tree.indexed) grow_tree_s=\(fmt(madeIn)) grow_wall_s=\(fmt(wall)) grow_progress=\(counts.count) grow_scanned=\(counts.map(String.init).joined(separator: "/"))"
    guard zip(counts, counts.dropFirst()).contains(where: { $1 > $0 }) else {
        throw UIFailure("scanned did not grow between two SCANNING lines: \(summary)")
    }
    return summary
}

func filesLatency(_ flash: LaunchedFlash) throws -> String {
    try enterFilesScope(flash)
    var latencies: [Double] = []
    var delivery: [Double] = []
    var toFrame: [Double] = []
    var toMain: [Double] = []
    var toBuilt: [Double] = []
    var perKey: [String] = []
    for letter in ["n", "o", "t", "e", "-", "1", "2", "-", "4", "-"] {
        let before = flash.timing.lines(prefix: "rows ").count
        var postedNs: UInt64 = 0
        try postToQuery(flash, letter) {
            postedNs = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
            try? KeyPoster.text(letter)
        }
        guard let line = flash.timing.waitForLine("rows ", after: before, seconds: 2),
            let parsed = rowsFields(line)
        else { throw UIFailure("no rows frame for a typed letter in the files scope") }
        latencies.append(ms(Int64(bitPattern: parsed.targetNs &- postedNs)))
        delivery.append(ms(Int64(bitPattern: parsed.typedNs &- postedNs)))
        toFrame.append(ms(Int64(bitPattern: parsed.targetNs &- parsed.typedNs)))
        toMain.append(ms(Int64(bitPattern: parsed.deliveredNs &- parsed.typedNs)))
        toBuilt.append(ms(Int64(bitPattern: parsed.builtNs &- parsed.deliveredNs)))
        perKey.append(
            "\(letter):\(fmt(latencies.last ?? 0))/\(fmt(delivery.last ?? 0))/\(fmt(toMain.last ?? 0))/\(fmt(toBuilt.last ?? 0))/\(fmt(toFrame.last ?? 0))"
        )
    }
    let med = median(latencies)
    let worst = latencies.max() ?? 0
    let parts =
        "key_to_text_ms=\(fmt(median(delivery))) text_to_frame_ms=\(fmt(median(toFrame))) text_to_main_ms=\(fmt(median(toMain))) build_ms=\(fmt(median(toBuilt))) per_key(total/key/main/build/frame)=\(perKey.joined(separator: ","))"
    try leaveFiles(flash)
    guard med <= filesScopeMedianBudgetMs, worst <= filesScopeMaxBudgetMs else {
        throw UIFailure(
            "files scope typing: median \(fmt(med)) ms (budget \(fmt(filesScopeMedianBudgetMs))), max \(fmt(worst)) ms, \(parts)"
        )
    }
    let root = try rootQueryTimes(flash, key: kVK_F11)
    let rootMedian = median(root.files)
    let rootWorst = root.missed > 0 ? Double.infinity : root.files.max() ?? 0
    let rootParts =
        "root_same_frame=\(root.sameFrame) root_files_median_ms=\(fmt(rootMedian)) root_files_max_ms=\(fmt(rootWorst)) root_missed=\(root.missed) root_fast_median_ms=\(fmt(median(root.fast))) \(root.parts.text("root_fast"))"
    guard rootMedian <= filesRootMedianBudgetMs, rootWorst <= filesRootMaxBudgetMs else {
        throw UIFailure(
            "root files block: median \(fmt(rootMedian)) ms (budget \(fmt(filesRootMedianBudgetMs))), max budget \(fmt(filesRootMaxBudgetMs)) ms, \(rootParts)"
        )
    }
    return "median_ms=\(fmt(med)) max_ms=\(fmt(worst)) \(parts) \(rootParts)"
}

func filesIdleOnVsOff(_ state: RunState) throws -> String {
    let main = state.current
    let offTree = try ScratchTree.make(in: state.scratch.path("files-off-tree"), areas: 20)
    let onTree = try ScratchTree.make(in: state.scratch.path("files-on-tree"), areas: 20)
    let off = try launchFilesFlash(
        state, tree: offTree, name: "files-off",
        options: FilesFlashOptions(combo: "ctrl+alt+shift+cmd+F9", files: "off"))
    defer { stopSecondFlash(state, off) }
    let on = try launchFilesFlash(
        state, tree: onTree, name: "files-on", options: FilesFlashOptions(combo: "ctrl+alt+shift+cmd+F10"))
    defer { stopSecondFlash(state, on) }
    guard waitForReadyIndex(on, entries: onTree.indexed, seconds: AppUnderTest.settleTimeoutSeconds) else {
        throw UIFailure("the on instance's index is not ready: \(on.timing.lines(prefix: "index ").suffix(3))")
    }
    for (instance, key) in [(off, kVK_F9), (on, kVK_F10)] {
        _ = try rootQueryTimes(instance, key: key, filesWait: untimedFilesWaitS)
    }
    let offEarly = try rootQueryTimes(off, key: kVK_F9, filesWait: untimedFilesWaitS)
    let onEarly = try rootQueryTimes(on, key: kVK_F10, filesWait: untimedFilesWaitS)
    let onLate = try rootQueryTimes(on, key: kVK_F10, filesWait: untimedFilesWaitS)
    let offLate = try rootQueryTimes(off, key: kVK_F9, filesWait: untimedFilesWaitS)
    let onRun = RootRounds(onEarly, onLate)
    let offRun = RootRounds(offEarly, offLate)
    let fastDelta = median(onRun.fast) - median(offRun.fast)
    let readings = try measureIdle(pids: [on.pid, off.pid, main.pid])
    let (onIdle, offIdle, mainIdle) = (readings[0], readings[1], readings[2])
    let offFilesLines = off.timing.lines(prefix: "rows ").filter { $0.hasSuffix(" block=files") }.count
    let summary =
        "fast_on_median_ms=\(fmt(median(onRun.fast))) fast_off_median_ms=\(fmt(median(offRun.fast))) fast_delta_ms=\(fmt(fastDelta)) on_cpu_ms_10s=\(fmt(onIdle.cpuMsPer10s)) off_cpu_ms_10s=\(fmt(offIdle.cpuMsPer10s)) main_cpu_ms_10s=\(fmt(mainIdle.cpuMsPer10s)) on_wakeups_s=\(fmt(onIdle.wakeupsPerSecond)) off_wakeups_s=\(fmt(offIdle.wakeupsPerSecond)) on_footprint_mb=\(fmt(onIdle.footprintMB)) off_footprint_mb=\(fmt(offIdle.footprintMB)) main_footprint_mb=\(fmt(mainIdle.footprintMB)) on_same_frame=\(onRun.sameFrame) off_files_lines=\(offFilesLines) \(onRun.parts.text("on")) \(offRun.parts.text("off"))"
    guard offFilesLines == 0 else { throw UIFailure("the instance without an index drew a files block: \(summary)") }
    guard fastDelta <= filesFastBlockOnMinusOffBudgetMs else { throw UIFailure("fast block with files: \(summary)") }
    guard onIdle.cpuMsPer10s - offIdle.cpuMsPer10s <= filesIdleOnMinusOffCPUBudgetMs else {
        throw UIFailure("idle on-off CPU: \(summary)")
    }
    guard onIdle.wakeupsPerSecond - offIdle.wakeupsPerSecond <= filesIdleOnMinusOffWakeupsPerSecond else {
        throw UIFailure("idle on-off wakeups: \(summary)")
    }
    guard onIdle.cpuMsPer10s <= idleCPUBudgetMs, mainIdle.cpuMsPer10s <= idleCPUBudgetMs else {
        throw UIFailure("idle CPU gate: \(summary)")
    }
    guard onIdle.footprintMB <= footprintBudgetMB else {
        throw UIFailure("footprint gate for the on instance: \(summary)")
    }
    return summary
}

func scanMemory(_ state: RunState, _ files: FilesFlash, tree: ScratchTree) throws -> String {
    stopSecondFlash(state, files.current)
    let fresh = try launchFilesFlash(state, tree: tree, name: "files-memory")
    files.launched.withLock { $0 = fresh }
    guard let before = Rusage.read(pid: fresh.pid) else { throw UIFailure("proc_pid_rusage failed") }
    guard fresh.timing.lines(prefix: "scan start").isEmpty else {
        throw UIFailure("the scan had started before the first reading")
    }
    guard fresh.timing.waitForLine("scan end", seconds: indexReadyTimeoutS) != nil else {
        throw UIFailure("the fresh instance's scan did not end: \(fresh.timing.lines(prefix: "index ").suffix(3))")
    }
    sleep(cycleFootprintSettleSeconds)
    guard let scanned = Rusage.read(pid: fresh.pid) else { throw UIFailure("proc_pid_rusage failed") }
    func searches(_ queries: [String]) throws {
        try enterFilesScope(fresh)
        for (index, query) in queries.enumerated() {
            let seen = fresh.timing.lines(prefix: "rows ").count
            try searchFiles(fresh, query)
            guard fresh.timing.waitForLine("rows ", after: seen, seconds: 2) != nil else {
                throw UIFailure("search \(index) of \(queries.count) drew no rows")
            }
        }
        try leaveFiles(fresh)
        sleep(cycleFootprintSettleSeconds)
    }
    try searches(["plan-1", "part-2"])
    guard let shown = Rusage.read(pid: fresh.pid) else { throw UIFailure("proc_pid_rusage failed") }
    try searches((100..<200).map { "note-\($0 / 2)-\($0 % 9)" })
    guard let warmed = Rusage.read(pid: fresh.pid) else { throw UIFailure("proc_pid_rusage failed") }
    try searches((0..<100).map { "note-\($0 / 2)-\($0 % 9)" })
    guard let searched = Rusage.read(pid: fresh.pid) else { throw UIFailure("proc_pid_rusage failed") }
    let scanDelta = bytesToMB(scanned.footprintBytes) - bytesToMB(before.footprintBytes)
    let searchDelta = bytesToMB(searched.footprintBytes) - bytesToMB(warmed.footprintBytes)
    let sinceScan = bytesToMB(searched.footprintBytes) - bytesToMB(scanned.footprintBytes)
    let summary =
        "before_mb=\(fmt(bytesToMB(before.footprintBytes))) after_scan_mb=\(fmt(bytesToMB(scanned.footprintBytes))) after_first_show_mb=\(fmt(bytesToMB(shown.footprintBytes))) after_warm_round_mb=\(fmt(bytesToMB(warmed.footprintBytes))) after_searches_mb=\(fmt(bytesToMB(searched.footprintBytes))) scan_delta_mb=\(fmt(scanDelta)) search_delta_mb=\(fmt(searchDelta)) search_delta_since_scan_mb=\(fmt(sinceScan))"
    guard scanDelta <= filesScanMemoryBudgetMB else { throw UIFailure("the scan grew the footprint: \(summary)") }
    guard searchDelta <= filesSearchMemoryBudgetMB else {
        throw UIFailure("the searches grew the footprint: \(summary)")
    }
    guard bytesToMB(scanned.footprintBytes) <= footprintBudgetMB else {
        throw UIFailure("footprint gate: \(summary)")
    }
    return summary
}
