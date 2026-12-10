import AppKit
import ApplicationServices
import Foundation

private func readAXFrame(_ element: AXUIElement) -> CGRect? {
    var posRef: CFTypeRef?
    var sizeRef: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, kAXPositionAttribute as CFString, &posRef) == .success,
        AXUIElementCopyAttributeValue(element, kAXSizeAttribute as CFString, &sizeRef) == .success,
        let posVal = posRef, CFGetTypeID(posVal) == AXValueGetTypeID(),
        let sizeVal = sizeRef, CFGetTypeID(sizeVal) == AXValueGetTypeID()
    else {
        return nil
    }
    var point = CGPoint.zero
    var size = CGSize.zero
    guard AXValueGetValue(posVal as! AXValue, .cgPoint, &point),
        AXValueGetValue(sizeVal as! AXValue, .cgSize, &size)
    else {
        return nil
    }
    return CGRect(origin: point, size: size)
}

private func writeTargetFile(_ url: URL, pid: pid_t, title: String) throws {
    try "\(pid)\n\(title)\n".write(to: url, atomically: true, encoding: .utf8)
}

private func runSQL(_ dbURL: URL, _ sql: String) throws {
    guard let out = runTool("/usr/bin/sqlite3", arguments: [dbURL.path(percentEncoded: false), sql]),
        out.status == 0
    else {
        throw UIFailure("sqlite3 seed failed for \(dbURL.lastPathComponent)")
    }
}

private func runWindowQuery(_ flash: LaunchedFlash, _ doc: TextDocument, query: String, rowTitle: String) throws {
    guard doc.isFrontAndFocused else {
        throw UIFailure("\(doc.name) lost focus before running \(query)")
    }
    _ = try showPanel(flash)
    try typeText(flash, query)
    try waitForTopRow(flash, rowTitle)
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
}

/// Real-app step: places a scratch TextEdit document with built-in window commands (Left Half,
/// Maximize, Center, Restore) and a custom command ("Left 60"), strictly guarded by
/// `--window-test-target-file` (pid + title).
func windowCommandsPlaceATestWindow(_ state: RunState) throws -> String {
    let doc = try openDocument(state, "flash-win-cmd.txt", contents: "window test")
    defer { doc.close() }

    guard let initialFrame = readAXFrame(doc.window) else {
        throw UIFailure("could not read initial AX frame of \(doc.name)")
    }
    let targetFile = state.scratch.path("window-target.txt")
    try writeTargetFile(targetFile, pid: doc.pid, title: doc.name)

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("windows-data")
    let cache = state.scratch.path("windows-cache")
    let timing1 = state.scratch.path("timing-windows-1.log")
    let timing2 = state.scratch.path("timing-windows-2.log")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let launchArgs = suiteArguments + ["--window-test-target-file", targetFile.path(percentEncoded: false)]

    let first = try AppUnderTest.launch(data: data, cache: cache, timing: timing1, extra: launchArgs)
    state.relaunched.withLock { $0 = first }
    guard first.hotkeyStatus == 0 else {
        throw UIFailure("the windows Flash could not register the hotkey: \(first.hotkeyStatus)")
    }
    guard doc.activate() else { throw UIFailure("could not focus \(doc.name)") }

    try runWindowQuery(first, doc, query: "left half", rowTitle: "Left Half")
    guard AXReader.wait(5, { readAXFrame(doc.window) != initialFrame }) else {
        throw UIFailure("Left Half did not move \(doc.name)")
    }
    try runWindowQuery(first, doc, query: "maximize", rowTitle: "Maximize")
    try runWindowQuery(first, doc, query: "center", rowTitle: "Center")
    try runWindowQuery(first, doc, query: "restore", rowTitle: "Restore")
    guard
        AXReader.wait(
            5,
            {
                guard let f = readAXFrame(doc.window) else { return false }
                return abs(f.origin.x - initialFrame.origin.x) <= 2 && abs(f.origin.y - initialFrame.origin.y) <= 2
            })
    else {
        throw UIFailure("Restore did not return \(doc.name) to its initial frame")
    }

    // Seed custom command "Left 60" (anchor=Left(3), 60% x 100%) and relaunch so Flash loads it.
    AppUnderTest.terminate(first.pid)
    guard kill(first.pid, 0) != 0 else { throw UIFailure("first windows Flash did not quit") }
    let dbURL = data.appending(path: "db/flash.db")
    try runSQL(
        dbURL,
        "INSERT INTO window_command (id, name, anchor, width, width_unit, height, height_unit, offset_x, offset_x_unit, offset_y, offset_y_unit) VALUES (1, 'Left 60', 3, 60.0, 0, 100.0, 0, 0.0, 0, 0.0, 0);"
    )

    let second = try AppUnderTest.launch(data: data, cache: cache, timing: timing2, extra: launchArgs)
    state.relaunched.withLock { $0 = second }
    guard second.hotkeyStatus == 0 else {
        throw UIFailure("second windows Flash could not register the hotkey: \(second.hotkeyStatus)")
    }
    guard doc.activate() else { throw UIFailure("could not focus \(doc.name)") }
    try runWindowQuery(second, doc, query: "left 60", rowTitle: "Left 60")
    return ""
}

/// Real-app step: saves a layout for a single scratch TextEdit document, moves it away with
/// Left Half, then runs the saved layout from root and verifies it returns to the saved frame.
func windowLayoutPlacesATestWindow(_ state: RunState) throws -> String {
    let doc = try openDocument(state, "flash-win-layout.txt", contents: "layout test")
    defer { doc.close() }

    guard let savedFrame = readAXFrame(doc.window) else {
        throw UIFailure("could not read AX frame of \(doc.name)")
    }
    let targetFile = state.scratch.path("window-layout-target.txt")
    try writeTargetFile(targetFile, pid: doc.pid, title: doc.name)

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("window-layout-data")
    let cache = state.scratch.path("window-layout-cache")
    let timingBoot = state.scratch.path("timing-window-layout-boot.log")
    let timing = state.scratch.path("timing-window-layout.log")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let launchArgs = suiteArguments + ["--window-test-target-file", targetFile.path(percentEncoded: false)]

    // Boot once to run migrations on flash.db, then seed the saved layout row.
    let bootstrap = try AppUnderTest.launch(data: data, cache: cache, timing: timingBoot, extra: launchArgs)
    AppUnderTest.terminate(bootstrap.pid)
    guard kill(bootstrap.pid, 0) != 0 else { throw UIFailure("bootstrap Flash did not quit") }

    let readPrimaryVisible: @MainActor @Sendable () -> CGRect = {
        let primaryMaxY = NSScreen.screens.first?.frame.maxY ?? 0
        guard let screen = NSScreen.screens.first else {
            return CGRect(x: 0, y: 0, width: 1440, height: 900)
        }
        return CGRect(
            x: screen.visibleFrame.origin.x,
            y: primaryMaxY - screen.visibleFrame.maxY,
            width: screen.visibleFrame.width,
            height: screen.visibleFrame.height
        )
    }
    let vis =
        Thread.isMainThread
        ? MainActor.assumeIsolated(readPrimaryVisible)
        : DispatchQueue.main.sync { MainActor.assumeIsolated(readPrimaryVisible) }
    let nx = max(0, min(1, Double((savedFrame.origin.x - vis.origin.x) / vis.width)))
    let ny = max(0, min(1, Double((savedFrame.origin.y - vis.origin.y) / vis.height)))
    let nw = max(0.05, min(1, Double(savedFrame.width / vis.width)))
    let nh = max(0.05, min(1, Double(savedFrame.height / vis.height)))

    let dbURL = data.appending(path: "db/flash.db")
    try runSQL(
        dbURL,
        "INSERT INTO window_layout (id, name, others) VALUES (1, 'Test Desk', 0); "
            + "INSERT INTO window_layout_entry (layout_id, position, app, display, x, y, width, height, opens_app) "
            + "VALUES (1, 0, 'com.apple.TextEdit', 0, \(nx), \(ny), \(nw), \(nh), 1);"
    )

    let flash = try AppUnderTest.start(
        data: data, config: baseConfig(), cache: cache, timing: timing, extra: launchArgs)
    state.relaunched.withLock { $0 = flash }
    guard doc.activate() else { throw UIFailure("could not focus \(doc.name)") }

    try runWindowQuery(flash, doc, query: "left half", rowTitle: "Left Half")
    try runWindowQuery(flash, doc, query: "test desk", rowTitle: "Test Desk")
    guard
        AXReader.wait(
            5,
            {
                guard let f = readAXFrame(doc.window) else { return false }
                return abs(f.origin.x - savedFrame.origin.x) <= 2 && abs(f.origin.y - savedFrame.origin.y) <= 2
            })
    else {
        throw UIFailure("Test Desk layout did not restore \(doc.name) to its saved frame")
    }
    // LayoutApplier re-opens the panel with "Placed X of Y windows"; dismiss it so the next step
    // starts with the panel hidden.
    if AXReader.wait(2, { AXReader.panel(pid: flash.pid) != nil }) {
        try hidePanel(flash)
    }
    return ""
}
