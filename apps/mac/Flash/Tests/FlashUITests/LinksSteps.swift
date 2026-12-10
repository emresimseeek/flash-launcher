import AppKit
import Carbon.HIToolbox
import Foundation

private func openFlashLink(_ urlString: String) throws {
    guard let appPath = AppUnderTest.appPath else {
        throw UIFailure("FLASH_UI_APP is not set")
    }
    guard let url = URL(string: urlString) else {
        throw UIFailure("invalid test URL: \(urlString)")
    }
    let appURL = URL(fileURLWithPath: appPath)
    let config = NSWorkspace.OpenConfiguration()
    config.activates = false
    config.createsNewApplicationInstance = false
    let semaphore = DispatchSemaphore(value: 0)
    nonisolated(unsafe) var openError: (any Error)?
    NSWorkspace.shared.open([url], withApplicationAt: appURL, configuration: config) { _, error in
        openError = error
        semaphore.signal()
    }
    if semaphore.wait(timeout: .now() + 5) == .timedOut {
        throw UIFailure("timed out opening link via NSWorkspace")
    }
    if let openError {
        throw UIFailure("NSWorkspace.open failed: \(openError)")
    }
}

/// Real-app step: opens `flash://item/commands%3Asystem.lock` targeting the built bundle, checks
/// that "Lock Screen" is shown alone, presses Enter to record `lock` in the recording runner, and
/// checks that Esc on a second link hides without recording anything.
func itemLinkShowsARow(_ state: RunState) throws -> String {
    let flash = state.current
    let beforeSys = flash.timing.lines(prefix: "system ").count

    try openFlashLink("flash://item/commands%3Asystem.lock")
    guard AXReader.wait(5, { AXReader.panel(pid: flash.pid) != nil }) else {
        throw UIFailure("panel did not open for item link")
    }
    guard AXReader.wait(3, { AXReader.rowTitles(pid: flash.pid) == ["", "Lock Screen"] }) else {
        throw UIFailure("expected only Lock Screen row, got \(AXReader.rowTitles(pid: flash.pid))")
    }
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard let line = flash.timing.waitForLine("system ", after: beforeSys, seconds: 3) else {
        throw UIFailure("Enter on item link did not record system command")
    }
    guard line.contains("lock") else {
        throw UIFailure("expected recorded lock command, got \(line)")
    }
    guard AXReader.wait(3, { AXReader.panel(pid: flash.pid) == nil }) else {
        throw UIFailure("panel did not hide after activating item link")
    }

    let afterFirst = flash.timing.lines(prefix: "system ").count
    try openFlashLink("flash://item/commands%3Asystem.lock")
    guard AXReader.wait(5, { AXReader.rowTitles(pid: flash.pid) == ["", "Lock Screen"] }) else {
        throw UIFailure("second item link did not show Lock Screen")
    }
    KeyPoster.escape()
    guard AXReader.wait(3, { AXReader.panel(pid: flash.pid) == nil }) else {
        throw UIFailure("Esc did not hide item link panel")
    }
    let afterSecond = flash.timing.lines(prefix: "system ").count
    guard afterSecond == afterFirst else {
        throw UIFailure("Esc on item link unexpectedly recorded a system command")
    }
    return "row=LockScreen enter=lock esc=cancel"
}

/// Real-app step: opens `flash://search?text=budget&scope=files`, checks that the field holds
/// "budget" with no row selected, Enter does nothing, and Down Arrow selects the first result row.
func searchLinkOpensTheFilesScope(_ state: RunState) throws -> String {
    var flash = state.current
    if flash.ready["files"] != "on" || flash.ready["files_roots"] != "1" {
        AppUnderTest.terminate(flash.pid)
        guard kill(flash.pid, 0) != 0 else { throw UIFailure("previous Flash did not exit before search link step") }
        let relaunched = try AppUnderTest.start(
            data: state.scratch.path("search-link-data"),
            config: baseConfig(home: filesConfig(state.mainTree)),
            cache: state.scratch.path("search-link-cache"),
            timing: state.scratch.path("timing-search-link.log"),
            extra: suiteArguments + mainFilesArguments
        )
        state.relaunched.withLock { $0 = relaunched }
        flash = relaunched
    }
    guard waitForReadyIndex(flash, entries: state.mainTree.indexed) else {
        throw UIFailure("file index did not become ready for search link step")
    }

    try openFlashLink("flash://search?text=budget&scope=files")
    guard AXReader.wait(5, { AXReader.panel(pid: flash.pid) != nil }) else {
        throw UIFailure("panel did not open for search link")
    }
    guard
        AXReader.wait(
            5,
            {
                AXReader.queryValue(pid: flash.pid) == "budget"
                    && AXReader.rowTitles(pid: flash.pid).contains("budget-2026.xlsx")
            })
    else {
        throw UIFailure(
            "search link in files scope did not populate budget/files: query=\(String(describing: AXReader.queryValue(pid: flash.pid))) rows=\(AXReader.rowTitles(pid: flash.pid))"
        )
    }
    guard AXReader.selectedRows(pid: flash.pid).isEmpty else {
        throw UIFailure("search link unexpectedly selected a row: \(AXReader.selectedRows(pid: flash.pid))")
    }

    // Enter while unselected must do nothing (panel stays open).
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.panel(pid: flash.pid) != nil, AXReader.selectedRows(pid: flash.pid).isEmpty else {
        throw UIFailure("Enter while unselected closed the panel or changed selection")
    }

    // Down Arrow selects the first result row (table index 1 below the scope header).
    try postToQuery(flash, "Down") { KeyPoster.down() }
    guard AXReader.wait(3, { AXReader.selectedRows(pid: flash.pid) == [1] }) else {
        throw UIFailure("Down Arrow did not select the first result row: \(AXReader.selectedRows(pid: flash.pid))")
    }

    try leaveFiles(flash)
    return "scope=files unselected=ok enter_noop=ok down=1"
}
