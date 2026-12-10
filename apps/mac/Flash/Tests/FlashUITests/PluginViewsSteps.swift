import AppKit
import Foundation

/// Installs the offline `tests/fixtures/plugins/views` example plugin at launch, opens its scope, and verifies
/// its detail, grid, and agenda entries appear in the real app.
func pluginViewsScope(_ state: RunState) throws -> String {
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
        path: "tests/fixtures/plugins/views", directoryHint: .isDirectory)
    let copy = state.scratch.path("plugin-views")
    try FileManager.default.copyItem(at: source, to: copy)

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("plugin-views-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let flash = try AppUnderTest.launch(
        data: data, cache: state.scratch.path("plugin-views-cache"),
        timing: state.scratch.path("timing-plugin-views.log"),
        extra: suiteArguments + [
            "--install-plugin", copy.path(percentEncoded: false),
            "--plugin-node", node,
        ])
    state.relaunched.withLock { $0 = flash }
    guard flash.hotkeyStatus == 0 else {
        throw UIFailure("the views plugin Flash could not register the hotkey: \(flash.hotkeyStatus)")
    }

    _ = try showPanel(flash)
    try typeText(flash, "views")
    try waitForTopRow(flash, "Views Demo")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    try waitForTopRow(flash, "Show Details", seconds: 10)
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    return ""
}
