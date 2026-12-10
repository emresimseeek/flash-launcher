import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// Verifies that typing "bluetooth" finds the Settings pane row and Enter records
/// `open_url x-apple.systempreferences` without launching System Settings.
func settingsPaneOpensByURL(_ state: RunState) throws -> String {
    let flash = state.current
    let settingsBundleID = "com.apple.systempreferences"
    let beforeCount = NSRunningApplication.runningApplications(withBundleIdentifier: settingsBundleID).count
    let beforeLines = flash.timing.lines.count

    _ = try showPanel(flash)
    try typeText(flash, "bluetooth")
    try waitForTopRow(flash, "Bluetooth")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard
        AXReader.wait(
            2,
            {
                flash.timing.lines.dropFirst(beforeLines).contains("open_url x-apple.systempreferences")
            })
    else {
        throw UIFailure("settings pane did not record open_url x-apple.systempreferences")
    }
    let afterCount = NSRunningApplication.runningApplications(withBundleIdentifier: settingsBundleID).count
    guard afterCount <= beforeCount else {
        throw UIFailure("System Settings was launched while recording")
    }
    return ""
}

/// Launches Flash with `--apple-shortcuts-list` and verifies running a succeeding shortcut,
/// a failing shortcut's status line, and Cmd+Enter recording `open_url shortcuts`.
func appleShortcutRunsThroughTheCore(_ state: RunState) throws -> String {
    let uuid1 = "11111111-1111-1111-1111-111111111111"
    let uuid2 = "22222222-2222-2222-2222-222222222222"
    let fixtureURL = state.scratch.path("apple-shortcuts.txt")
    try "Fixture One (\(uuid1))\nFixture Two (\(uuid2))\n"
        .write(to: fixtureURL, atomically: true, encoding: .utf8)

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("shortcuts-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let flash = try AppUnderTest.launch(
        data: data,
        cache: state.scratch.path("shortcuts-cache"),
        timing: state.scratch.path("timing-shortcuts.log"),
        extra: suiteArguments + ["--apple-shortcuts-list", fixtureURL.path(percentEncoded: false)]
    )
    state.relaunched.withLock { $0 = flash }
    guard flash.hotkeyStatus == 0 else {
        throw UIFailure("the shortcuts Flash could not register the hotkey: \(flash.hotkeyStatus)")
    }

    let shortcutsBundleID = "com.apple.shortcuts"
    let beforeShortcutsCount = NSRunningApplication.runningApplications(withBundleIdentifier: shortcutsBundleID).count

    // 1. First shortcut succeeds: `program_done exited 0`, no status line at next show.
    _ = try showPanel(flash)
    try typeText(flash, "fixture one")
    try waitForTopRow(flash, "Fixture One")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(5, { flash.timing.lines.contains("program_done exited 0") }) else {
        throw UIFailure("first fixture shortcut did not record program_done exited 0")
    }

    // 2. Next show has no status line; second shortcut fails and shows "That shortcut failed".
    _ = try showPanel(flash)
    if let message = AXReader.find("flash.message", pid: flash.pid),
        let text = AXReader.string(message, kAXValueAttribute), !text.isEmpty
    {
        throw UIFailure("successful shortcut left unexpected status line: \(text)")
    }
    try typeText(flash, "fixture two")
    try waitForTopRow(flash, "Fixture Two")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(5, { flash.timing.lines.contains("program_done exited 1") }) else {
        throw UIFailure("second fixture shortcut did not record program_done exited 1")
    }
    guard
        AXReader.wait(
            5,
            {
                guard AXReader.queryIsFocused(pid: flash.pid),
                    let message = AXReader.find("flash.message", pid: flash.pid)
                else { return false }
                return AXReader.string(message, kAXValueAttribute) == "That shortcut failed"
            })
    else {
        throw UIFailure("failed shortcut did not show 'That shortcut failed' with focused query")
    }

    // 3. Cmd+Enter on the first records `open_url shortcuts` without launching Shortcuts.
    if let existing = AXReader.queryValue(pid: flash.pid), !existing.isEmpty {
        try postToQuery(flash, "Esc") { KeyPoster.escape() }
        guard AXReader.wait({ AXReader.queryValue(pid: flash.pid) == "" }) else {
            throw UIFailure("Esc did not clear the query before Cmd+Enter step")
        }
    }
    try typeText(flash, "fixture one")
    try waitForTopRow(flash, "Fixture One")
    try postToQuery(flash, "Cmd+Enter") { KeyPoster.command(kVK_Return) }
    guard AXReader.wait(2, { flash.timing.lines.contains("open_url shortcuts") }) else {
        throw UIFailure("Cmd+Enter on shortcut did not record open_url shortcuts")
    }
    let afterShortcutsCount = NSRunningApplication.runningApplications(withBundleIdentifier: shortcutsBundleID).count
    guard afterShortcutsCount <= beforeShortcutsCount else {
        throw UIFailure("Shortcuts app was launched while recording")
    }
    return ""
}
