import AppKit
import Foundation

/// Step 62: a local TypeScript plugin installed at launch via `--install-plugin` and `--plugin-node`
/// enters its scope on `uuid` + Enter, lists its rows, and copies a UUID on Enter.
func pluginUUID(_ state: RunState) throws -> String {
    guard let node = ProcessInfo.processInfo.environment["FLASH_NODE"], !node.isEmpty, node.hasPrefix("/") else {
        throw UIFailure("FLASH_NODE must be an absolute path to Node.js 24.12 or newer")
    }
    let repoRoot = URL(filePath: #filePath)
        .deletingLastPathComponent()  // FlashUITests
        .deletingLastPathComponent()  // Tests
        .deletingLastPathComponent()  // Flash
        .deletingLastPathComponent()  // mac
        .deletingLastPathComponent()  // apps
        .deletingLastPathComponent()  // repo root
    let source = repoRoot.appending(
        path: "tests/fixtures/plugins/uuid", directoryHint: .isDirectory)
    let copy = state.scratch.path("plugin-uuid")
    try FileManager.default.copyItem(at: source, to: copy)

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("plugin-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let flash = try AppUnderTest.launch(
        data: data, cache: state.scratch.path("plugin-cache"), timing: state.scratch.path("timing-plugin.log"),
        extra: suiteArguments + [
            "--install-plugin", copy.path(percentEncoded: false),
            "--plugin-node", node,
        ])
    state.relaunched.withLock { $0 = flash }
    guard flash.hotkeyStatus == 0 else {
        throw UIFailure("the plugin Flash could not register the hotkey: \(flash.hotkeyStatus)")
    }

    _ = try showPanel(flash)
    try typeText(flash, "uuid")
    try waitForTopRow(flash, "UUID")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    try waitForTopRow(flash, "New UUID", seconds: 10)
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard
        AXReader.wait(
            5,
            {
                guard let text = NSPasteboard.general.string(forType: .string) else { return false }
                return UUID(uuidString: text) != nil
            })
    else {
        throw UIFailure("the clipboard does not hold a UUID")
    }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
    return ""
}

/// A compact script command installed via `--install-scripts` runs on Enter and displays its last
/// output line in the panel status area.
func scriptCommandCompact(_ state: RunState) throws -> String {
    let scriptsDir = state.scratch.path("script-commands")
    try FileManager.default.createDirectory(at: scriptsDir, withIntermediateDirectories: true)
    let scriptFile = scriptsDir.appending(path: "hello.sh")
    let body = """
        #!/bin/sh
        # @flash.schemaVersion 1
        # @flash.title Flash Script Check
        # @flash.mode compact
        # @flash.keyword hello
        echo flash-script-ok
        """
    try body.write(to: scriptFile, atomically: true, encoding: .utf8)
    try FileManager.default.setAttributes(
        [.posixPermissions: 0o755], ofItemAtPath: scriptFile.path(percentEncoded: false))

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("scripts-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let flash = try AppUnderTest.launch(
        data: data, cache: state.scratch.path("scripts-cache"), timing: state.scratch.path("timing-scripts.log"),
        extra: suiteArguments + ["--install-scripts", scriptsDir.path(percentEncoded: false)])
    state.relaunched.withLock { $0 = flash }
    guard flash.hotkeyStatus == 0 else {
        throw UIFailure("the script Flash could not register the hotkey: \(flash.hotkeyStatus)")
    }

    _ = try showPanel(flash)
    try typeText(flash, "hello")
    try waitForTopRow(flash, "Flash Script Check")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard
        AXReader.wait(
            5,
            {
                guard let message = AXReader.find("flash.message", pid: flash.pid) else { return false }
                return AXReader.string(message, kAXValueAttribute) == "flash-script-ok"
            })
    else {
        throw UIFailure("the script command did not show flash-script-ok in the status line")
    }
    try hidePanel(flash)
    return ""
}

/// Launches Flash with `--review-plugin` on the `settings-echo` fixture, verifies the review sheet
/// opens, confirms installation, and verifies the plugin appears on the Settings > Plugins page.
func pluginReviewInstall(_ state: RunState) throws -> String {
    guard let node = ProcessInfo.processInfo.environment["FLASH_NODE"], !node.isEmpty, node.hasPrefix("/") else {
        throw UIFailure("FLASH_NODE must be an absolute path to Node.js 24.12 or newer")
    }
    let repoRoot = URL(filePath: #filePath)
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
        .deletingLastPathComponent()
    let source = repoRoot.appending(
        path: "core/flash-plugin-host/tests/fixtures/settings-echo", directoryHint: .isDirectory)
    let copy = state.scratch.path("plugin-settings-echo")
    try FileManager.default.copyItem(at: source, to: copy)

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("plugin-review-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let flash = try AppUnderTest.launch(
        data: data, cache: state.scratch.path("plugin-review-cache"),
        timing: state.scratch.path("timing-plugin-review.log"),
        extra: suiteArguments + [
            "--review-plugin", copy.path(percentEncoded: false),
            "--plugin-node", node,
        ])
    state.relaunched.withLock { $0 = flash }
    guard flash.hotkeyStatus == 0 else {
        throw UIFailure("the review Flash could not register the hotkey: \(flash.hotkeyStatus)")
    }

    var settingsWindow: AXUIElement?
    guard
        AXReader.wait(
            10,
            {
                settingsWindow = AXReader.window(pid: flash.pid, identifier: "flash.settings")
                return settingsWindow != nil
            }), let window = settingsWindow
    else {
        throw UIFailure("the Settings window did not open for --review-plugin")
    }

    var confirmButton: AXUIElement?
    guard
        AXReader.wait(
            10,
            {
                confirmButton = AXReader.find("flash.plugins.review.confirm", pid: flash.pid)
                return confirmButton != nil
            }), let confirm = confirmButton
    else {
        let seen = AXReader.texts(under: window, depth: SettingsDriver.settingsSearchDepth)
        throw UIFailure("the review sheet did not show flash.plugins.review.confirm; window texts: \(seen)")
    }
    guard AXReader.press(confirm) else {
        throw UIFailure("flash.plugins.review.confirm could not be pressed")
    }

    guard
        AXReader.wait(
            10,
            {
                AXReader.find("flash.plugins.review.confirm", pid: flash.pid) == nil
                    && AXReader.find(
                        "flash.plugins.row.flash/settings-echo", under: window,
                        depth: SettingsDriver.settingsSearchDepth) != nil
            })
    else {
        throw UIFailure("confirming the review sheet did not install test/settings-echo")
    }
    try closeSettings(flash)
    return ""
}

/// With `test/settings-echo` installed in `NEEDS_SETUP`, pressing Enter on its launcher row opens
/// Settings > Plugins; filling the required `greeting` setting clears `NEEDS_SETUP` and lets the
/// real-Node plugin answer its scope with the configured value.
func pluginSettingsRequired(_ state: RunState) throws -> String {
    let flash = state.current
    _ = try showPanel(flash)
    try typeText(flash, "Settings Echo")
    try waitForTopRow(flash, "Settings Echo")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    var settingsWindow: AXUIElement?
    guard
        AXReader.wait(
            10,
            {
                settingsWindow = AXReader.window(pid: flash.pid, identifier: "flash.settings")
                return settingsWindow != nil
            }), let window = settingsWindow
    else {
        throw UIFailure("Enter on a NEEDS_SETUP plugin did not open Settings")
    }

    let driver = SettingsDriver(flash: flash, window: window)
    try driver.type("hello", into: "flash.plugins.setting.greeting")
    try driver.press("flash.plugins.setting.greeting.save")
    try closeSettings(flash)

    _ = try showPanel(flash)
    try typeText(flash, "Settings Echo")
    try waitForTopRow(flash, "Settings Echo")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    try waitForTopRow(flash, "greeting: hello, mode: short", seconds: 10)
    // First Escape leaves the plugin scope; second hides the panel.
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    try hidePanel(flash)
    return ""
}
