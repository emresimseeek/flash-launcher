import AppKit
import Carbon.HIToolbox
import CoreAudio
import Darwin
import Foundation

/// Test runner is an unbundled executable (`swift-test`), so its activation policy is `.prohibited`
/// and `ProcessEnder` takes the POSIX signal route rather than `AppActions`.
private let testRunnerEndRoute = "signal"

/// Opens a listening TCP socket on 127.0.0.1:0, opens Kill Process, finds our own pid by port,
/// records the quit action, and leaves the scope.
func killProcessScopeFindsOwnPort(_ state: RunState) throws -> String {
    let flash = state.current
    let fd = Darwin.socket(AF_INET, SOCK_STREAM, 0)
    guard fd >= 0 else { throw UIFailure("socket failed") }
    defer { Darwin.close(fd) }
    var addr = sockaddr_in()
    addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
    addr.sin_family = sa_family_t(AF_INET)
    addr.sin_addr.s_addr = inet_addr("127.0.0.1")
    addr.sin_port = 0
    let bound = withUnsafePointer(to: &addr) { ptr in
        ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
            Darwin.bind(fd, sa, socklen_t(MemoryLayout<sockaddr_in>.size))
        }
    }
    guard bound == 0, Darwin.listen(fd, 1) == 0 else { throw UIFailure("bind/listen failed") }
    var boundAddr = sockaddr_in()
    var addrLen = socklen_t(MemoryLayout<sockaddr_in>.size)
    let gotName = withUnsafeMutablePointer(to: &boundAddr) { ptr in
        ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
            Darwin.getsockname(fd, sa, &addrLen)
        }
    }
    guard gotName == 0 else { throw UIFailure("getsockname failed") }
    let port = UInt16(bigEndian: boundAddr.sin_port)

    let ownPID = getpid()
    let mark = flash.timing.lines(prefix: "scope_entry processes ").count
    _ = try showPanel(flash)
    try typeText(flash, "kill")
    try waitForTopRow(flash, "Kill Process")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    guard flash.timing.waitForLine("scope_entry processes ", after: mark, seconds: 5) != nil else {
        throw UIFailure("processes scope did not report scope_entry")
    }
    try typeText(flash, String(port))
    guard AXReader.wait(5, { AXReader.topRowTitle(pid: flash.pid) != nil }) else {
        let q = AXReader.queryValue(pid: flash.pid) ?? "nil"
        let msg =
            AXReader.find("flash.message", pid: flash.pid)
            .flatMap { AXReader.string($0, kAXValueAttribute) } ?? "nil"
        let entry = flash.timing.lines(prefix: "scope_entry processes ").last ?? "none"
        throw UIFailure("no process row matched port \(port) (query=\(q) msg=\(msg) entry=\(entry))")
    }
    let expected = "process_end via=\(testRunnerEndRoute) kind=quit pid=\(ownPID)"
    let endMark = flash.timing.lines(prefix: expected).count
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    guard flash.timing.waitForLine(expected, after: endMark, seconds: 5) != nil else {
        throw UIFailure("expected \(expected) in timing log")
    }
    try postToQuery(flash, "Escape") { KeyPoster.escape() }
    guard AXReader.wait({ AXReader.queryValue(pid: flash.pid) == "" }) else {
        throw UIFailure("Esc did not clear the port query")
    }
    try postToQuery(flash, "Escape") { KeyPoster.escape() }
    try hidePanel(flash)
    return "port=\(port) pid=\(ownPID)"
}

/// Starts a `/bin/cat` child with an open stdin pipe and runs `--probe-end-process` against it.
func endProcessProbeOnOwnChild(_ state: RunState) throws -> String {
    guard let appPath = AppUnderTest.appPath else { throw UIFailure("FLASH_UI_APP is not set") }
    let child = Process()
    child.executableURL = URL(filePath: "/bin/cat")
    let stdinPipe = Pipe()
    child.standardInput = stdinPipe
    child.standardOutput = Pipe()
    try child.run()
    let pid = child.processIdentifier
    state.started.withLock { $0.append(pid) }
    defer {
        stdinPipe.fileHandleForWriting.closeFile()
        if child.isRunning { child.terminate() }
    }

    var bsd = proc_bsdinfo()
    let bsdSize = Int32(MemoryLayout<proc_bsdinfo>.size)
    guard proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &bsd, bsdSize) == bsdSize else {
        throw UIFailure("could not read start time for child pid \(pid)")
    }
    let startUs = bsd.pbi_start_tvsec &* 1_000_000 &+ bsd.pbi_start_tvusec

    let binary = URL(filePath: appPath).appending(path: "Contents/MacOS/Flash")
    let data = state.scratch.path("end-proc-data")
    let cache = state.scratch.path("end-proc-cache")
    let timing = state.scratch.path("end-proc-timing.log")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
    let probeProc = Process()
    probeProc.executableURL = binary
    probeProc.arguments = [
        "--data-dir", data.path(percentEncoded: false),
        "--cache-dir", cache.path(percentEncoded: false),
        "--timing-file", timing.path(percentEncoded: false),
        "--hotkey", "none",
        "--probe-end-process", "\(pid).\(startUs)",
    ]
    try probeProc.run()
    state.extraFlashPIDs.withLock { $0.append(probeProc.processIdentifier) }
    guard AXReader.wait(10, { !probeProc.isRunning }) else {
        probeProc.terminate()
        throw UIFailure("--probe-end-process did not finish within 10 s")
    }
    let log = TimingLog(url: timing)
    guard let line = log.lines(prefix: "probe end_process ").first else {
        throw UIFailure("--probe-end-process wrote no result line")
    }
    let fields = TimingLog.fields(line)
    guard fields["term"] == "1", fields["ended"] == "1" else {
        throw UIFailure("unexpected probe result: \(line)")
    }
    return line
}

/// Opens Switch Audio Output, verifies the current default output device is marked "Current",
/// and records `audio_set output current=1`.
func audioScopeMarksCurrentOutput(_ state: RunState) throws -> String {
    let flash = state.current
    var address = AudioObjectPropertyAddress(
        mSelector: kAudioHardwarePropertyDefaultOutputDevice,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain
    )
    var devID = AudioObjectID(kAudioObjectUnknown)
    var size = UInt32(MemoryLayout<AudioObjectID>.size)
    let status = AudioObjectGetPropertyData(
        AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &devID
    )
    var expectedName = ""
    if status == noErr, devID != AudioObjectID(kAudioObjectUnknown) {
        var nameAddr = AudioObjectPropertyAddress(
            mSelector: kAudioObjectPropertyName,
            mScope: kAudioObjectPropertyScopeGlobal,
            mElement: kAudioObjectPropertyElementMain
        )
        var cfName: Unmanaged<CFString>?
        var nameSize = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        if AudioObjectGetPropertyData(devID, &nameAddr, 0, nil, &nameSize, &cfName) == noErr,
            let str = cfName?.takeRetainedValue() as String?
        {
            expectedName = str
        }
    }

    let mark = flash.timing.lines(prefix: "scope_entry audio ").count
    _ = try showPanel(flash)
    try typeText(flash, "output")
    try waitForTopRow(flash, "Switch Audio Output")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    guard flash.timing.waitForLine("scope_entry audio ", after: mark, seconds: 5) != nil else {
        throw UIFailure("audio scope did not report scope_entry")
    }
    guard AXReader.wait(5, { AXReader.rowLabels(pid: flash.pid).contains { $0.contains("Current") } }) else {
        throw UIFailure("no audio row marked Current: \(AXReader.rowLabels(pid: flash.pid))")
    }
    if !expectedName.isEmpty {
        let labels = AXReader.rowLabels(pid: flash.pid)
        guard labels.contains(where: { $0.contains(expectedName) && $0.contains("Current") }) else {
            throw UIFailure("expected current device \(expectedName) in \(labels)")
        }
    }
    let setMark = flash.timing.lines(prefix: "audio_set output current=1").count
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    guard flash.timing.waitForLine("audio_set output current=1", after: setMark, seconds: 5) != nil else {
        throw UIFailure("expected audio_set output current=1")
    }
    _ = AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil })
    return "audio_set output current=1"
}

/// Starts a 25m timer, verifies notification schedule and status item shown, lists in Timers scope,
/// and cancels with Cmd+Enter.
func timerRowStartsListsAndCancels(_ state: RunState) throws -> String {
    let flash = state.current
    let notifyMark = flash.timing.lines(prefix: "notify schedule ").count
    let statusMark = flash.timing.lines(prefix: "status_item shown key=timers").count
    _ = try showPanel(flash)
    try typeText(flash, "timer 25m")
    try waitForTopRow(flash, "Start Timer for 25 min")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    guard flash.timing.waitForLine("notify schedule ", after: notifyMark, seconds: 5) != nil else {
        throw UIFailure("expected notify schedule line")
    }
    guard flash.timing.waitForLine("status_item shown key=timers", after: statusMark, seconds: 5) != nil else {
        throw UIFailure("expected status_item shown key=timers")
    }
    _ = AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil })

    _ = try showPanel(flash)
    try typeText(flash, "timers")
    try waitForTopRow(flash, "Timers")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    guard AXReader.wait(3, { AXReader.queryValue(pid: flash.pid) == "" }) else {
        throw UIFailure("Timers scope did not clear the query")
    }
    guard AXReader.wait(5, { AXReader.topRowTitle(pid: flash.pid) != nil }) else {
        throw UIFailure("Timers scope listed no running timer")
    }
    let removeMark = flash.timing.lines(prefix: "notify remove ").count
    let hiddenMark = flash.timing.lines(prefix: "status_item hidden key=timers").count
    try postToQuery(flash, "Cmd+Return") { KeyPoster.command(kVK_Return) }
    guard flash.timing.waitForLine("notify remove ", after: removeMark, seconds: 5) != nil else {
        throw UIFailure("expected notify remove line")
    }
    guard flash.timing.waitForLine("status_item hidden key=timers", after: hiddenMark, seconds: 5) != nil else {
        throw UIFailure("expected status_item hidden key=timers")
    }
    try postToQuery(flash, "Escape") { KeyPoster.tap(kVK_Escape) }
    try hidePanel(flash)
    return "timer started, listed and cancelled"
}

/// Starts pomodoro and keep awake 1h, verifies state-driven root titles, then stops both.
func pomodoroAndKeepAwakeRowsFollowState(_ state: RunState) throws -> String {
    let flash = state.current
    _ = try showPanel(flash)
    try typeText(flash, "pomodoro")
    try waitForTopRow(flash, "Start Pomodoro")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    guard AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil }) else {
        throw UIFailure("panel did not hide after Start Pomodoro")
    }

    _ = try showPanel(flash)
    try typeText(flash, "pomodoro")
    try waitForTopRow(flash, "Pause Pomodoro")
    try hidePanel(flash)

    let kaMark = flash.timing.lines(prefix: "keep_awake on timeout_s=3600").count
    _ = try showPanel(flash)
    try typeText(flash, "keep awake 1h")
    try waitForTopRow(flash, "Keep Awake for 1 h")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    guard flash.timing.waitForLine("keep_awake on timeout_s=3600", after: kaMark, seconds: 5) != nil else {
        throw UIFailure("expected keep_awake on timeout_s=3600")
    }
    _ = AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil })

    _ = try showPanel(flash)
    try typeText(flash, "keep awake")
    try waitForTopRow(flash, "Stop Keeping Awake")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    _ = AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil })

    _ = try showPanel(flash)
    try typeText(flash, "stop pomodoro")
    try waitForTopRow(flash, "Stop Pomodoro")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    _ = AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil })
    return "pomodoro and keep awake followed state"
}

/// Verifies the status item is hidden after all timers/pomodoro/keep awake stop.
func statusItemShowsOnlyWhileRunning(_ state: RunState) throws -> String {
    let flash = state.current
    guard let last = flash.timing.lines(prefix: "status_item ").last,
        last.contains("status_item hidden key=timers")
    else {
        throw UIFailure("expected last status_item line to be hidden")
    }
    return last
}

/// Measures warm show latency while a pomodoro and a 1m10s timer are active, then stops both.
func idleAndShowWithARunningPomodoro(_ state: RunState) throws -> String {
    let flash = state.current
    _ = try showPanel(flash)
    try typeText(flash, "pomodoro")
    try waitForTopRow(flash, "Start Pomodoro")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    _ = AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil })

    _ = try showPanel(flash)
    try typeText(flash, "timer 1m10s")
    try waitForTopRow(flash, "Start Timer for 1 min 10 s")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    _ = AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil })

    let show = try showPanel(flash)
    try hidePanel(flash)

    // Clean up both running items.
    _ = try showPanel(flash)
    try typeText(flash, "stop pomodoro")
    try waitForTopRow(flash, "Stop Pomodoro")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    _ = AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil })

    _ = try showPanel(flash)
    try typeText(flash, "timers")
    try waitForTopRow(flash, "Timers")
    try postToQuery(flash, "Return") { KeyPoster.tap(kVK_Return) }
    guard AXReader.wait(3, { AXReader.queryValue(pid: flash.pid) == "" }) else {
        throw UIFailure("Timers scope did not clear the query")
    }
    if AXReader.wait(3, { AXReader.topRowTitle(pid: flash.pid) != nil }) {
        try postToQuery(flash, "Cmd+Return") { KeyPoster.command(kVK_Return) }
    }
    try postToQuery(flash, "Escape") { KeyPoster.tap(kVK_Escape) }
    try hidePanel(flash)
    return "show=\(show)"
}
