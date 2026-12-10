import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// Launches Flash with `--shell-fake` and verifies `> <cmd>` enters the Output scope, lists output
/// lines, and Esc returns to `> <cmd>`.
func shellRunsAndListsOutput(_ state: RunState) throws -> String {
    let fakeURL = state.scratch.path("shell-fake.txt")
    try "alpha line\nbeta line\n".write(to: fakeURL, atomically: true, encoding: .utf8)

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("shell-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let flash = try AppUnderTest.launch(
        data: data,
        cache: state.scratch.path("shell-cache"),
        timing: state.scratch.path("timing-shell.log"),
        extra: suiteArguments + ["--shell-fake", fakeURL.path(percentEncoded: false)]
    )
    state.relaunched.withLock { $0 = flash }
    guard flash.hotkeyStatus == 0 else {
        throw UIFailure("the shell Flash could not register the hotkey: \(flash.hotkeyStatus)")
    }

    _ = try showPanel(flash)
    defer { try? hidePanel(flash) }
    try typeText(flash, "> echo test")
    try waitForTopRow(flash, "Run \u{201c}echo test\u{201d}")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard AXReader.wait(5, { flash.timing.lines.contains("program_done exited 0") }) else {
        throw UIFailure("shell fake run did not record program_done exited 0")
    }
    guard
        AXReader.wait(
            5,
            {
                let titles = AXReader.rowTitles(pid: flash.pid)
                return titles.contains("alpha line") && titles.contains("beta line")
            })
    else {
        throw UIFailure("output scope did not list alpha line and beta line: \(AXReader.rowTitles(pid: flash.pid))")
    }

    // Esc in empty filter returns to root with `> echo test`.
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait(3, { AXReader.queryValue(pid: flash.pid) == "> echo test" }) else {
        throw UIFailure(
            "Esc from Output scope did not restore '> echo test', got: \(AXReader.queryValue(pid: flash.pid) ?? "nil")")
    }
    return ""
}

/// Verifies that a terminal row records `terminal_open` under `--system-runner record` without
/// launching a terminal window.
func terminalRowsRecordTheirRoute(_ state: RunState) throws -> String {
    let flash = state.current
    let beforeLines = flash.timing.lines.count

    _ = try showPanel(flash)
    try typeText(flash, "new terminal tab")
    try waitForTopRow(flash, "New Terminal Tab")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard
        AXReader.wait(
            3,
            {
                flash.timing.lines.dropFirst(beforeLines).contains {
                    $0.hasPrefix("terminal_open kind=tab")
                }
            })
    else {
        throw UIFailure("terminal row did not record terminal_open kind=tab")
    }
    return ""
}

/// Launches Flash with `--packages-fake` and `[packages] enabled = true`, opens Homebrew scope,
/// searches `ripgrep`, and installs it through the fake runner.
func homebrewScopeListsAndInstalls(_ state: RunState) throws -> String {
    let fakeURL = state.scratch.path("packages-fake.json")
    let payload = """
        {
          "formulae": "ripgrep\\nfd\\nbat\\n",
          "casks": "firefox\\n",
          "installed": "{\\"formulae\\":[{\\"name\\":\\"bat\\",\\"full_name\\":\\"bat\\",\\"desc\\":\\"Clone of cat\\",\\"installed\\":[{\\"version\\":\\"0.24.0\\"}]}],\\"casks\\":[]}",
          "outdated": "{\\"formulae\\":[{\\"name\\":\\"bat\\",\\"installed_versions\\":[\\"0.24.0\\"],\\"current_version\\":\\"0.25.0\\"}],\\"casks\\":[]}"
        }
        """
    try payload.write(to: fakeURL, atomically: true, encoding: .utf8)

    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("packages-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    try "[packages]\nenabled = true\n".write(
        to: data.appending(path: "config.toml"), atomically: true, encoding: .utf8)
    let flash = try AppUnderTest.launch(
        data: data,
        cache: state.scratch.path("packages-cache"),
        timing: state.scratch.path("timing-packages.log"),
        extra: suiteArguments + ["--packages-fake", fakeURL.path(percentEncoded: false)]
    )
    state.relaunched.withLock { $0 = flash }
    guard flash.hotkeyStatus == 0 else {
        throw UIFailure("the packages Flash could not register the hotkey: \(flash.hotkeyStatus)")
    }

    _ = try showPanel(flash)
    defer { try? hidePanel(flash) }
    try typeText(flash, "Search Homebrew")
    try waitForTopRow(flash, "Search Homebrew")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    // Wait for catalog to load `bat`.
    guard AXReader.wait(5, { AXReader.rowTitles(pid: flash.pid).contains("bat") }) else {
        throw UIFailure("Homebrew scope did not list bat: \(AXReader.rowTitles(pid: flash.pid))")
    }

    try typeText(flash, "ripgrep")
    try waitForTopRow(flash, "ripgrep")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard AXReader.wait(5, { flash.timing.lines.contains("program_done exited 0") }) else {
        throw UIFailure("Homebrew install did not record program_done exited 0")
    }
    return ""
}
