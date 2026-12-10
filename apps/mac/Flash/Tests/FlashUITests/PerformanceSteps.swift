import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// Number of show/type/hide cycles for the memory stability step.
private let memoryCycles = 50

/// Step 1: posted hotkey to the first frame that holds the panel.
func shortcutToWindow(_ flash: LaunchedFlash, medianBudgetMs: Double = warmMedianBudgetMs) throws -> String {
    let shows = try measureShows(flash, count: warmShowCount)
    let latencies = shows.map(\.totalMs)
    let delivery = shows.map(\.deliveryMs)
    let render = shows.map(\.renderMs)
    let first = latencies[0]
    let warm = Array(latencies.dropFirst())
    let warmMedian = median(warm)
    let warmMax = warm.max() ?? 0
    let summary =
        "first_ms=\(fmt(first)) median_ms=\(fmt(warmMedian)) max_ms=\(fmt(warmMax)) delivery_median_ms=\(fmt(median(Array(delivery.dropFirst())))) render_median_ms=\(fmt(median(Array(render.dropFirst()))))"
    guard warmMedian <= medianBudgetMs else {
        throw UIFailure("warm median \(fmt(warmMedian)) ms is over \(medianBudgetMs) ms (\(summary))")
    }
    guard warmMax <= warmMaxBudgetMs else {
        throw UIFailure("warm max \(fmt(warmMax)) ms is over \(warmMaxBudgetMs) ms (\(summary))")
    }
    guard first <= firstShowBudgetMs else {
        throw UIFailure("first show \(fmt(first)) ms is over \(firstShowBudgetMs) ms (\(summary))")
    }
    return summary
}

/// Step 2: the hotkey shows the panel with the field focused; in mode A the previous app stays
/// frontmost, in mode B Flash is.
func hotkeyOpensPanel(_ flash: LaunchedFlash) throws -> String {
    let before = LaunchServicesFront.pid()
    _ = try showPanel(flash)
    let after = LaunchServicesFront.pid()
    // AX's focused application follows the keyboard, so it is Flash in both modes.
    guard AXReader.frontmostPID() == flash.pid else { throw UIFailure("the keyboard focus is not in Flash") }
    let strategy = flash.ready["strategy"] ?? "A"
    defer { try? hidePanel(flash) }
    guard let before, let after else { throw UIFailure("lsappinfo gave no front app") }
    if strategy == "A" {
        guard before != flash.pid else { throw UIFailure("mode A: Flash was frontmost before the hotkey") }
        guard after == before else {
            throw UIFailure(
                "mode A: the frontmost app changed from \(String(describing: before)) to \(String(describing: after))")
        }
    } else {
        guard after == flash.pid else { throw UIFailure("mode B: Flash is not frontmost") }
    }
    return "strategy=\(strategy)"
}

/// Step 3: Esc hides, and the app that was in front keeps its frontmost place and its focus.
func escapeReturnsFocus(_ flash: LaunchedFlash) throws -> String {
    // AX focus follows the keyboard into the panel and may still be on Flash right after the
    // previous step's Esc; read the app in front only once it has left.
    guard AXReader.wait({ AXReader.frontmostPID().map { $0 != flash.pid } == true }),
        let front = AXReader.frontmostPID()
    else {
        let front = AXReader.frontmostPID()
        throw UIFailure(
            "AX's focused application did not leave Flash (front \(front.map(String.init) ?? "none") \(front.flatMap { RunningProcess.bundleID(of: $0) } ?? "?"), Flash windows \(AXReader.windows(pid: flash.pid).map { AXReader.identifier($0) ?? "?" }))"
        )
    }
    let focused = AXReader.focusedElement(ofPID: front)
    let window = AXReader.focusedWindow(ofPID: front)
    guard focused != nil || window != nil else {
        throw UIFailure("the app in front reports neither a focused element nor a focused window")
    }
    _ = try showPanel(flash)
    try typeText(flash, "x")
    guard AXReader.wait({ AXReader.queryValue(pid: flash.pid) == "x" }) else {
        throw UIFailure("the typed x did not reach the field")
    }
    try hidePanel(flash)
    guard AXReader.wait({ AXReader.frontmostPID() == front }) else {
        throw UIFailure("the frontmost app did not come back")
    }
    if let focused {
        guard AXReader.wait({ AXReader.focusedElement(ofPID: front).map { CFEqual($0, focused) } == true }) else {
            throw UIFailure("the focused element did not come back")
        }
    } else if let window {
        guard AXReader.wait({ AXReader.focusedWindow(ofPID: front).map { CFEqual($0, window) } == true }) else {
            throw UIFailure("the focused window did not come back")
        }
    }
    return ""
}

/// Step 4: typing changes the rows, arrows move the selection, Cmd+A + Backspace clears the field.
func typingUpdatesRows(_ flash: LaunchedFlash) throws -> String {
    _ = try showPanel(flash)
    let rowsBefore = flash.timing.lines(prefix: "rows ").count
    guard AXReader.queryIsFocused(pid: flash.pid) else { throw UIFailure("flash.query is not focused; not typing") }
    let firstKey = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
    try KeyPoster.text("s")
    guard flash.timing.waitForLine("rows ", after: rowsBefore, seconds: 3) != nil,
        AXReader.wait({ !AXReader.rowTitles(pid: flash.pid).isEmpty })
    else { throw UIFailure("no rows for \"s\"") }
    let first = AXReader.rowTitles(pid: flash.pid)
    guard first.count > 1 else { throw UIFailure("\"s\" has one row; Down cannot move") }
    let top = AXReader.topRowIndex(pid: flash.pid) ?? 0
    guard AXReader.wait({ AXReader.selectedRows(pid: flash.pid) == [top] }) else {
        throw UIFailure("the top row \(top) is not selected: \(AXReader.selectedRows(pid: flash.pid))")
    }
    try postToQuery(flash, "Down") { KeyPoster.down() }
    guard AXReader.wait({ AXReader.selectedRows(pid: flash.pid) == [top + 1] }) else {
        throw UIFailure("Down did not select row \(top + 1): \(AXReader.selectedRows(pid: flash.pid))")
    }
    try typeText(flash, "af")
    guard AXReader.wait({ AXReader.rowTitles(pid: flash.pid) != first }) else {
        throw UIFailure("the rows did not change")
    }
    try waitForTopRow(flash, "Safari")
    guard AXReader.wait({ AXReader.selectedRows(pid: flash.pid) == AXReader.topRowIndex(pid: flash.pid).map { [$0] } })
    else {
        throw UIFailure("the top row is not selected: \(AXReader.selectedRows(pid: flash.pid))")
    }
    try clearQuery(flash)
    guard
        AXReader.wait({
            AXReader.panel(pid: flash.pid) != nil && AXReader.queryIsFocused(pid: flash.pid)
                && (AXReader.queryValue(pid: flash.pid) ?? "") == ""
                && AXReader.topRowTitle(pid: flash.pid) == "Flash Settings"
        })
    else {
        throw UIFailure("Cmd+A, Backspace did not show the empty window: \(AXReader.rowTitles(pid: flash.pid))")
    }
    try hidePanel(flash)
    let rows = flash.timing.lines(prefix: "rows ").dropFirst(rowsBefore).compactMap { line -> Int64? in
        let fields = line.split(separator: " ")
        return fields.count >= 4 ? Int64(fields[3]) : nil
    }
    let typing = rows.first.map { fmt(ms($0 - Int64(firstKey))) } ?? "none"
    return "first_rows_frame_ms=\(typing)"
}

/// Step 5: idle with the panel hidden.
func idleCost(_ flash: LaunchedFlash) throws -> String {
    guard AXReader.panel(pid: flash.pid) == nil else { throw UIFailure("the panel is still up") }
    let units = Rusage.cpuUnitsAreMachTicks()
    guard units.isMachTicks else {
        throw UIFailure("the rusage CPU unit check measured \(fmt(units.measuredMs)) ms for a 200 ms spin")
    }
    sleep(idleSettleSeconds)
    guard let before = Rusage.read(pid: flash.pid) else { throw UIFailure("proc_pid_rusage failed") }
    sleep(idleWindowSeconds)
    guard let after = Rusage.read(pid: flash.pid) else { throw UIFailure("proc_pid_rusage failed") }
    let cpu = nsToMs(after.cpuNanoseconds - before.cpuNanoseconds)
    let footprint = bytesToMB(after.footprintBytes)
    let summary =
        "cpu_ms_\(idleWindowSeconds)s=\(fmt(cpu)) wakeups_\(idleWindowSeconds)s=\(after.idleWakeups - before.idleWakeups) footprint_mb=\(fmt(footprint))"
    guard cpu <= idleCPUBudgetMs else { throw UIFailure("idle CPU \(summary)") }
    guard footprint <= footprintBudgetMB else {
        throw UIFailure("footprint \(summary); \(memoryReport(flash.pid, name: "idle"))")
    }
    return summary
}

/// Step 6: 50 more show, type, hide cycles must not grow the footprint by more than 2 MB.
func memoryStable(_ flash: LaunchedFlash) throws -> String {
    guard let before = Rusage.read(pid: flash.pid) else { throw UIFailure("proc_pid_rusage failed") }
    for _ in 0..<memoryCycles {
        _ = try showPanel(flash)
        try typeText(flash, "saf")
        try waitForTopRow(flash, "Safari")
        try hidePanel(flash)
    }
    sleep(cycleFootprintSettleSeconds)
    guard let after = Rusage.read(pid: flash.pid) else { throw UIFailure("proc_pid_rusage failed") }
    let delta = bytesToMB(Int64(after.footprintBytes) - Int64(before.footprintBytes))
    let summary =
        "delta_mb=\(fmt(delta)) per_cycle_kb=\(fmt(delta * 1024 / Double(memoryCycles))) footprint_mb=\(fmt(bytesToMB(after.footprintBytes)))"
    guard delta <= cycleGrowthBudgetMB else { throw UIFailure("footprint grew: \(summary)") }
    return summary
}

/// Step 7: the timing-mode rescan of this Mac's app folders.
func rescanBudget(_ flash: LaunchedFlash) throws -> String {
    guard let line = flash.timing.lines(prefix: "rescan ").first else { throw UIFailure("no rescan line") }
    let fields = TimingLog.fields(line)
    let cpu = ms(fields["cpu_ns"].flatMap(Int64.init) ?? -1)
    let wall = ms(fields["wall_ns"].flatMap(Int64.init) ?? -1)
    let bundles = fields["bundles"].flatMap(Int64.init) ?? -1
    let summary = "cpu_ms=\(fmt(cpu)) wall_ms=\(fmt(wall)) bundles=\(bundles)"
    guard cpu >= 0, cpu <= rescanCPUBudgetMs else { throw UIFailure("rescan \(summary)") }
    return summary
}

/// Step 11: the empty window with eight pins, measured like step 1.
func emptyStateWindow(_ flash: LaunchedFlash) throws -> String {
    let homes = flash.timing.lines(prefix: "home ").count
    try flash.writeConfig(eightPinsConfig())
    guard waitForHome(flash, after: homes, { $0.contains("pinned=8") }) != nil else {
        throw UIFailure("no empty-window build with pinned=8 after the config edit")
    }
    let summary = try shortcutToWindow(flash, medianBudgetMs: emptyStateWarmMedianBudgetMs)
    _ = try showPanel(flash)
    defer { try? hidePanel(flash) }
    guard AXReader.wait({ rows(under: "Pinned", flash).count == 8 }) else {
        throw UIFailure("the Pinned section is not 8 rows: \(AXReader.rowTexts(pid: flash.pid))")
    }
    return summary
}

/// Step 22: Flash started again with eight pins: the first show after the launch, within the first-show budget.
func coldFirstShowWithPins(_ state: RunState) throws -> String {
    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }
    let (flash, cold) = try measureColdShow(
        data: old.dataDirectory, cache: state.scratch.path("cache"), timing: state.scratch.path("timing3.log"),
        files: state.mainTree)
    state.relaunched.withLock { $0 = flash }
    let summary =
        "first_ms=\(fmt(cold.show.totalMs)) delivery_ms=\(fmt(cold.show.deliveryMs)) render_ms=\(fmt(cold.show.renderMs)) warm_ms=\(cold.warmMs.map(fmt).joined(separator: ","))"
    guard cold.show.totalMs <= firstShowBudgetMs else {
        throw UIFailure("the first show with eight pins took over \(firstShowBudgetMs) ms (\(summary))")
    }
    return summary
}
