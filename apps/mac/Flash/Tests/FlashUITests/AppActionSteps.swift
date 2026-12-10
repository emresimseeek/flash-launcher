import AppKit
import Carbon.HIToolbox
import Darwin
import Foundation
import Synchronization

/// Runs a short probe launch of the built Flash app and returns its timing lines.
private func runAppActionsProbe(
    _ state: RunState,
    name: String,
    targetPID: pid_t,
    force: Bool
) throws -> [String: String] {
    guard let appPath = AppUnderTest.appPath else { throw UIFailure("FLASH_UI_APP is not set") }
    let binary = URL(filePath: appPath).appending(path: "Contents/MacOS/Flash")
    let data = state.scratch.path("\(name)-data")
    let cache = state.scratch.path("\(name)-cache")
    let timing = state.scratch.path("\(name)-timing.log")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    try FileManager.default.createDirectory(at: cache, withIntermediateDirectories: true)
    let process = Process()
    process.executableURL = binary
    var args = [
        "--data-dir", data.path(percentEncoded: false),
        "--cache-dir", cache.path(percentEncoded: false),
        "--timing-file", timing.path(percentEncoded: false),
        "--hotkey", "none",
        "--probe-app-actions", String(targetPID),
    ]
    if force { args.append("--probe-force") }
    process.arguments = args
    try process.run()
    state.extraFlashPIDs.withLock { $0.append(process.processIdentifier) }
    let done = AXReader.wait(15) { !process.isRunning }
    if !done {
        process.terminate()
        throw UIFailure("the app-actions probe did not finish within 15 s")
    }
    let log = TimingLog(url: timing)
    guard let line = log.lines(prefix: "probe app_actions ").first else {
        throw UIFailure("the app-actions probe wrote no result line: \(log.lines)")
    }
    return TimingLog.fields(line)
}

/// Launches a fresh, caller-owned TextEdit instance on a saved unmodified document.
private func launchOwnedTextEdit(_ state: RunState, fileName: String) throws -> NSRunningApplication {
    guard let appURL = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.TextEdit") else {
        throw UIFailure("TextEdit is not installed")
    }
    let file = state.scratch.path(fileName)
    try Data("flash-ui-test-probe\n".utf8).write(to: file)
    let config = NSWorkspace.OpenConfiguration()
    config.createsNewApplicationInstance = true
    config.activates = false
    let box = Mutex<Result<NSRunningApplication, Error>?>(nil)
    let semaphore = DispatchSemaphore(value: 0)
    NSWorkspace.shared.open([file], withApplicationAt: appURL, configuration: config) { app, error in
        if let app {
            box.withLock { $0 = .success(app) }
        } else {
            box.withLock { $0 = .failure(error ?? UIFailure("TextEdit did not open")) }
        }
        semaphore.signal()
    }
    guard semaphore.wait(timeout: .now() + .seconds(10)) == .success,
        let result = box.withLock({ $0 })
    else {
        throw UIFailure("TextEdit did not launch within 10 s")
    }
    let app = try result.get()
    state.started.withLock { $0.append(app.processIdentifier) }
    return app
}

/// Verifies running-only app actions appear only for running apps and Control shortcuts reach the panel.
func commandKAppActionsFollowRunning(_ state: RunState) throws -> String {
    let flash = state.current
    guard NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.Chess").isEmpty else {
        throw UIFailure("Chess is already running: quit Chess and rerun")
    }
    let doc = try openDocument(state, "app-actions.txt")
    defer { doc.close() }
    _ = try showPanel(flash)
    try typeText(flash, "textedit")
    try waitForTopRow(flash, "TextEdit")
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    let runningTitles = [
        "Quit Application", "Hide Application", "Restart Application", "Force Quit Application",
    ]
    guard
        AXReader.wait(
            3,
            {
                let names = AXReader.actionTexts(pid: flash.pid).map {
                    $0.split(separator: ",").first.map(String.init) ?? $0
                }
                return runningTitles.allSatisfy(names.contains)
            })
    else {
        throw UIFailure("running TextEdit did not list app actions: \(AXReader.actionTexts(pid: flash.pid))")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait(2) { AXReader.queryIsFocused(pid: flash.pid) }
    let hideBefore = flash.timing.lines(prefix: "app_action hide ").count
    try postToQuery(flash, "Ctrl+Cmd+H") {
        KeyPoster.combo(kVK_ANSI_H, modifiers: [(kVK_Control, .maskControl), (kVK_Command, .maskCommand)])
    }
    guard flash.timing.waitForLine("app_action hide ", after: hideBefore, seconds: 2) != nil else {
        throw UIFailure("Ctrl+Cmd+H did not record app_action hide")
    }
    _ = try showPanel(flash)
    try typeText(flash, "textedit")
    try waitForTopRow(flash, "TextEdit")
    let quitBefore = flash.timing.lines(prefix: "app_action quit ").count
    try postToQuery(flash, "Ctrl+Shift+Q") {
        KeyPoster.combo(kVK_ANSI_Q, modifiers: [(kVK_Control, .maskControl), (kVK_Shift, .maskShift)])
    }
    guard flash.timing.waitForLine("app_action quit ", after: quitBefore, seconds: 2) != nil else {
        throw UIFailure("Ctrl+Shift+Q did not record app_action quit")
    }
    guard kill(doc.pid, 0) == 0 else {
        throw UIFailure("recording app_action quit terminated TextEdit")
    }
    _ = try showPanel(flash)
    try typeText(flash, "chess")
    try waitForTopRow(flash, "Chess")
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait(2, { !AXReader.actionTexts(pid: flash.pid).isEmpty }) else {
        throw UIFailure("Chess action list did not open")
    }
    let chessNames = AXReader.actionTexts(pid: flash.pid).map {
        $0.split(separator: ",").first.map(String.init) ?? $0
    }
    guard runningTitles.allSatisfy({ !chessNames.contains($0) }) else {
        throw UIFailure("stopped Chess listed running-only actions: \(chessNames)")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait(2, { AXReader.queryIsFocused(pid: flash.pid) }) else {
        throw UIFailure("Esc did not return focus to flash.query")
    }
    try hidePanel(flash)
    return ""
}

/// Probes hide, unhide, terminate and forceTerminate on caller-owned TextEdit instances.
func appActionsOnOwnInstance(_ state: RunState) throws -> String {
    let first = try launchOwnedTextEdit(state, fileName: "probe-quit.txt")
    defer { if !first.isTerminated { _ = first.forceTerminate() } }
    let quitFields = try runAppActionsProbe(state, name: "probe-quit", targetPID: first.processIdentifier, force: false)
    guard quitFields["hide"] == "1", quitFields["unhide"] == "1", quitFields["terminate"] == "1" else {
        throw UIFailure("terminate probe failed: \(quitFields)")
    }
    let second = try launchOwnedTextEdit(state, fileName: "probe-force.txt")
    defer { if !second.isTerminated { _ = second.forceTerminate() } }
    let forceFields = try runAppActionsProbe(
        state, name: "probe-force", targetPID: second.processIdentifier, force: true)
    guard forceFields["hide"] == "1", forceFields["unhide"] == "1", forceFields["terminate"] == "1" else {
        throw UIFailure("force probe failed: \(forceFields)")
    }
    guard quitFields["automation"] == forceFields["automation"] else {
        throw UIFailure(
            "TextEdit automation state changed from \(quitFields["automation"] ?? "?") to \(forceFields["automation"] ?? "?")"
        )
    }
    return
        "automation=\(quitFields["automation"] ?? "?") quit_ms=\(quitFields["ended_ms"] ?? "?") force_ms=\(forceFields["ended_ms"] ?? "?")"
}
