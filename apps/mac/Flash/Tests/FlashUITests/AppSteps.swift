import AppKit
import ApplicationServices
import Carbon.HIToolbox
import CoreGraphics
import Foundation

private let safariExecutable = "/Safari.app/Contents/MacOS/Safari"
private let terminalExecutable = "/Terminal.app/Contents/MacOS/Terminal"
/// Timeout for clipboard restore after a temporary paste.
private let clipboardRestoreTimeoutSeconds: Double = 2
/// Timeout for full-screen space transitions.
private let fullScreenTimeoutSeconds: Double = 10

/// Step 8: Enter opens the app: a cold launch, an app in a nested root folder, a running app.
func enterOpensApps(_ state: RunState) throws -> String {
    let flash = state.flash
    let safariBefore = RunningProcess.pids(ofExecutable: safariExecutable)
    let terminalBefore = RunningProcess.pids(ofExecutable: terminalExecutable)
    defer {
        noteStarted(state, executable: safariExecutable, before: safariBefore)
        noteStarted(state, executable: terminalExecutable, before: terminalBefore)
    }
    for (query, title, bundle) in [
        ("saf", "Safari", "com.apple.Safari"),
        ("terminal", "Terminal", "com.apple.Terminal"),
        ("saf", "Safari", "com.apple.Safari"),
    ] {
        _ = try showPanel(flash)
        try typeText(flash, query)
        try waitForTopRow(flash, title)
        try postToQuery(flash, "Enter") { KeyPoster.enter() }
        guard waitFrontmost(bundleID: bundle) else { throw UIFailure("\(title) was not frontmost within 5 s") }
        guard AXReader.wait({ AXReader.panel(pid: flash.pid) == nil }) else {
            throw UIFailure("the panel stayed after Enter")
        }
    }
    return "safari_was_running=\(!safariBefore.isEmpty)"
}

private func displayBounds(containing point: CGPoint) -> CGRect? {
    var count: UInt32 = 0
    CGGetActiveDisplayList(0, nil, &count)
    var displays = [CGDirectDisplayID](repeating: 0, count: Int(count))
    CGGetActiveDisplayList(count, &displays, &count)
    return displays.map { CGDisplayBounds($0) }.first { $0.contains(point) }
}

private func isFullScreen(_ frame: CGRect?, on screen: CGRect) -> Bool {
    guard let frame else { return false }
    return abs(frame.width - screen.width) < 1 && frame.height >= screen.height - 40
        && abs(frame.maxY - screen.maxY) < 1
}

/// Waits until `window`'s AX frame matches `isFullScreen == target` and stays stable across two reads.
private func waitForFullScreenTransition(_ window: AXUIElement, on screen: CGRect, entering: Bool) -> Bool {
    var lastFrame: CGRect?
    return AXReader.wait(fullScreenTimeoutSeconds) {
        guard let frame = AXReader.frame(window), isFullScreen(frame, on: screen) == entering else {
            lastFrame = nil
            return false
        }
        if lastFrame == frame { return true }
        lastFrame = frame
        return false
    }
}

/// Step 9: the panel shows over a full-screen window the test owns.
func fullScreen(_ state: RunState) throws -> String {
    let flash = state.flash
    let document = try openDocument(state, "fullscreen.txt", contents: "Flash full-screen scenario\n")
    let window = document.window
    guard let start = AXReader.frame(window),
        let screen = displayBounds(containing: CGPoint(x: start.midX, y: start.midY))
    else {
        document.close()
        throw UIFailure("TextEdit's fullscreen.txt window has no screen bounds")
    }
    defer {
        if isFullScreen(AXReader.frame(window), on: screen), press(window, kAXFullScreenButtonAttribute) {
            _ = waitForFullScreenTransition(window, on: screen, entering: false)
        }
        document.close()
    }
    guard !isFullScreen(start, on: screen) else { throw UIFailure("the window was full screen before the step") }
    guard press(window, kAXFullScreenButtonAttribute) else {
        throw UIFailure("the full-screen button could not be pressed")
    }
    guard waitForFullScreenTransition(window, on: screen, entering: true) else {
        throw UIFailure("AX could not enter full screen within \(Int(fullScreenTimeoutSeconds)) s")
    }
    CGWarpMouseCursorPosition(CGPoint(x: screen.midX, y: screen.midY))
    _ = try showPanel(flash)
    defer { try? hidePanel(flash) }
    guard let panel = AXReader.panel(pid: flash.pid), let frame = AXReader.frame(panel), screen.contains(frame) else {
        throw UIFailure("the panel is not inside the full-screen window's screen")
    }
    return ""
}

/// Step 10: exclusive registration against another process's registration.
func conflictOutcome(_ state: RunState) throws -> String {
    let flash = state.flash
    let rare = "ctrl+alt+shift+cmd+F19"
    let existsLine = "hotkey status=\(eventHotKeyExistsErr)"
    let holderData = state.scratch.path("h")
    var activeHolder: pid_t?
    func startHolder(_ option: String, log: String) throws -> LaunchedFlash {
        let holder = try AppUnderTest.start(
            data: holderData, config: "[commands]\nlauncher_hotkey = \"\(rare)\"\n",
            cache: state.scratch.path("h-cache"), timing: state.scratch.path(log),
            extra: ["--hotkey-options", option], waitForSettled: false)
        activeHolder = holder.pid
        state.extraFlashPIDs.withLock { $0.append(holder.pid) }
        return holder
    }
    defer {
        if let pid = activeHolder {
            AppUnderTest.terminate(pid)
            state.extraFlashPIDs.withLock { $0.removeAll { $0 == pid } }
        }
        let restoreSeen = flash.timing.lines(prefix: "hotkey status=").count
        try? flash.setLauncherHotkey("alt+Space")
        _ = flash.timing.waitForLine("hotkey status=", after: restoreSeen, seconds: 5)
    }
    var holder = try startHolder("exclusive", log: "h1.log")
    var seen = flash.timing.lines(prefix: "hotkey status=").count
    try flash.setLauncherHotkey(rare)
    guard let line = flash.timing.waitForLine("hotkey status=", after: seen, seconds: 10) else {
        throw UIFailure("the main Flash did not re-register after the config edit")
    }
    guard line == existsLine else { throw UIFailure("against an exclusive holder: \(line), expected \(existsLine)") }
    guard AXReader.panel(pid: flash.pid) == nil else { throw UIFailure("a panel appeared") }
    AppUnderTest.terminate(holder.pid)
    state.extraFlashPIDs.withLock { $0.removeAll { $0 == holder.pid } }
    activeHolder = nil
    holder = try startHolder("none", log: "h2.log")
    seen = flash.timing.lines(prefix: "hotkey status=").count
    try flash.setLauncherHotkey("alt+Space")
    _ = flash.timing.waitForLine("hotkey status=", after: seen, seconds: 2)
    seen = flash.timing.lines(prefix: "hotkey status=").count
    try flash.setLauncherHotkey(rare)
    guard let second = flash.timing.waitForLine("hotkey status=", after: seen, seconds: 10) else {
        throw UIFailure("the main Flash did not re-register after the second edit")
    }
    let outcome: Int
    if second == existsLine {
        outcome = 1
    } else if second == "hotkey status=0" {
        outcome = 2
        let holderShows = holder.timing.lines(prefix: "show ").count
        KeyPoster.hyper(kVK_F19)
        guard AXReader.wait({ AXReader.panel(pid: flash.pid) != nil && AXReader.queryIsFocused(pid: flash.pid) }) else {
            throw UIFailure("outcome 2: the rare combo did not open the main panel")
        }
        try? hidePanel(flash)
        guard holder.timing.lines(prefix: "show ").count == holderShows else {
            throw UIFailure("outcome 2: the holder's panel appeared too")
        }
    } else {
        throw UIFailure("against a non-exclusive holder: \(second)")
    }
    return "conflict outcome=\(outcome)"
}

/// Step 12: every system command reaches the recording runner, and the panel hides.
func systemCommands(_ flash: LaunchedFlash) throws -> String {
    guard flash.ready["runner"] == "record" else {
        throw UIFailure(
            "Flash does not record system commands (runner=\(flash.ready["runner"] ?? "none")); refusing to run them")
    }
    let commands = [
        ("Sleep", "sleep"), ("Lock Screen", "lock"), ("Empty Trash", "empty_trash"), ("Restart", "restart"),
        ("Shut Down", "shut_down"), ("Log Out", "log_out"), ("Sleep Displays", "sleep_displays"),
        ("Start Screen Saver", "screen_saver"), ("Eject All Disks", "eject_all"),
        ("Volume Up", "volume_up"), ("Volume Down", "volume_down"), ("Toggle Mute", "toggle_mute"),
        ("Play/Pause", "play_pause"), ("Next Track", "next_track"), ("Previous Track", "previous_track"),
        ("Quit All Apps", "quit_all_apps"), ("Show Desktop", "show_desktop"),
        ("Unhide All Apps", "unhide_all_apps"), ("Toggle Hidden Files", "toggle_hidden_files"),
        ("Toggle Dark Mode", "toggle_dark_mode"),
    ]
    for (title, name) in commands {
        let seen = flash.timing.count(exactly: "system \(name)")
        _ = try showPanel(flash)
        try typeText(flash, title.lowercased())
        try waitForTopRow(flash, title)
        try postToQuery(flash, "Enter") { KeyPoster.enter() }
        guard flash.timing.waitForExactLine("system \(name)", after: seen, seconds: 2) else {
            throw UIFailure("\(title) did not reach the runner within 2 s")
        }
        guard AXReader.wait({ AXReader.panel(pid: flash.pid) == nil }) else {
            throw UIFailure("the panel stayed after \(title)")
        }
    }
    return ""
}

/// Step 13: Enter on a sum copies its answer.
func calculatorCopies(_ flash: LaunchedFlash) throws -> String {
    _ = try showPanel(flash)
    try typeText(flash, "2+3")
    try waitForTopRow(flash, "5")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait({ NSPasteboard.general.string(forType: .string) == "5" }) else {
        throw UIFailure("the clipboard is not 5")
    }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
    return ""
}

/// Step 14: a quicklink made in the settings window opens its URL in Finder.
func quicklinkOpens(_ state: RunState) throws -> String {
    let flash = state.flash
    let folderName = "flash-ql-\(UInt32.random(in: 100_000...999_999))"
    let folder = state.scratch.path(folderName)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let before = try footprintMB(flash.pid)
    let window = try openSettings(flash)
    try showSettingsPage("quicklinks", in: window)
    guard let add = AXReader.find("flash.settings.quicklinks.add", under: window, depth: AXReader.windowSearchDepth),
        AXReader.press(add)
    else { throw UIFailure("the Add button could not be pressed") }
    var name: AXUIElement?
    guard
        AXReader.wait({
            name = AXReader.find("flash.settings.quicklink.name", pid: flash.pid)
            return name != nil
        }),
        let name, AXReader.focus(name)
    else { throw UIFailure("the quicklink sheet did not show its name field") }
    _ = AXReader.wait({ AXReader.focusedIdentifier(pid: flash.pid) == "flash.settings.quicklink.name" })
    try postToFlashWindow(flash, "name") { try KeyPoster.text("flqltest") }
    guard AXReader.wait({ AXReader.string(name, kAXValueAttribute) == "flqltest" }) else {
        throw UIFailure("the name field reads \(AXReader.string(name, kAXValueAttribute) ?? "none")")
    }
    guard let url = AXReader.find("flash.settings.quicklink.url", pid: flash.pid), AXReader.focus(url) else {
        throw UIFailure("the quicklink sheet has no URL field")
    }
    _ = AXReader.wait({ AXReader.focusedIdentifier(pid: flash.pid) == "flash.settings.quicklink.url" })
    let link = folder.absoluteString
    try postToFlashWindow(flash, "url") { try KeyPoster.text(link) }
    guard
        AXReader.wait({
            AXReader.string(name, kAXValueAttribute) == "flqltest" && AXReader.string(url, kAXValueAttribute) == link
        })
    else {
        throw UIFailure(
            "the sheet reads name \(AXReader.string(name, kAXValueAttribute) ?? "none") and URL \(AXReader.string(url, kAXValueAttribute) ?? "none")"
        )
    }
    guard let save = AXReader.find("flash.settings.quicklink.save", pid: flash.pid), AXReader.press(save) else {
        throw UIFailure("the quicklink Save button could not be pressed")
    }
    guard AXReader.wait(5, { AXReader.find("flash.settings.quicklink.name", pid: flash.pid) == nil }) else {
        let texts = AXReader.windows(pid: flash.pid).flatMap { AXReader.texts(under: $0) }
        throw UIFailure("the quicklink sheet stayed after Save: \(texts.suffix(6))")
    }
    try closeSettings(flash)
    sleep(footprintSettleSeconds)
    let after = try footprintMB(flash.pid)
    state.firstSettingsGrowth.withLock { $0 = fmt(after - before) }
    _ = try showPanel(flash)
    try typeText(flash, "flqltest")
    try waitForTopRow(flash, "flqltest")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard let opened = waitForWindow(executable: finderExecutable, title: folderName, seconds: 5) else {
        throw UIFailure("no Finder window titled with the quicklink's folder within 5 s")
    }
    _ = press(opened.window, kAXCloseButtonAttribute)
    return "first_settings_open_growth_mb=\(state.firstSettingsGrowth.withLock { $0 })"
}

/// Step 15: ⌘K pins a row, Esc closes only the list, ⌘⇧H hides a suggestion.
func commandKPinAndHide(_ flash: LaunchedFlash) throws -> String {
    _ = try showPanel(flash)
    defer { try? hidePanel(flash) }
    try typeText(flash, "sleep displays")
    try waitForTopRow(flash, "Sleep Displays")
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait({ AXReader.focusedIdentifier(pid: flash.pid) == "flash.actions.query" }) else {
        throw UIFailure("Cmd+K did not open the action list with its field focused")
    }
    let searched = [
        "Run Command, ↵", "Pin, ⌘⇧P", "Add Alias…", "Set Hotkey…", "Disable", "Reset Ranking", "Copy Link",
    ]
    guard AXReader.wait({ AXReader.actionTexts(pid: flash.pid) == searched }) else {
        throw UIFailure(
            "the action list reads \(AXReader.actionTexts(pid: flash.pid)), expected \(searched); tree: "
                + AXReader.actionTree(pid: flash.pid))
    }
    try typeText(flash, "pin")
    try postToFlashField(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait({ flash.configArray("pins").contains("commands:system.sleep_displays") }) else {
        throw UIFailure("config.toml pins did not gain Sleep Displays: \(flash.configArray("pins"))")
    }
    guard AXReader.wait({ AXReader.queryIsFocused(pid: flash.pid) }) else {
        throw UIFailure("the search field did not get the keyboard back")
    }
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait({ AXReader.focusedIdentifier(pid: flash.pid) == "flash.actions.query" }) else {
        throw UIFailure("Cmd+K did not open the action list again")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    guard
        AXReader.wait({
            AXReader.queryIsFocused(pid: flash.pid) && AXReader.panel(pid: flash.pid) != nil
                && AXReader.find("flash.actions.table", pid: flash.pid) == nil
        })
    else { throw UIFailure("Esc did not close only the action list") }
    try clearQuery(flash)
    guard AXReader.wait({ rows(under: "Pinned", flash).contains("Sleep Displays") }) else {
        throw UIFailure("Sleep Displays is not under Pinned: \(AXReader.rowTexts(pid: flash.pid))")
    }
    guard let pinnedRow = AXReader.rowTitles(pid: flash.pid).firstIndex(of: "Sleep Displays") else {
        throw UIFailure("no Sleep Displays row")
    }
    try selectRow(flash, index: pinnedRow)
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    let pinned = [
        "Run Command, ↵", "Unpin, ⌘⇧P", "Add Alias…", "Set Hotkey…", "Disable", "Reset Ranking", "Copy Link",
        "Move Up, ⌘⌥↑", "Move Down, ⌘⌥↓",
    ]
    guard AXReader.wait({ AXReader.actionTexts(pid: flash.pid) == pinned }) else {
        throw UIFailure("the pinned row's list reads \(AXReader.actionTexts(pid: flash.pid)), expected \(pinned)")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait({ AXReader.queryIsFocused(pid: flash.pid) }) else {
        throw UIFailure("Esc did not give the search field the keyboard back")
    }
    guard AXReader.wait({ !rows(under: "Suggested", flash).isEmpty }) else {
        throw UIFailure("no Suggested row: \(AXReader.rowTexts(pid: flash.pid))")
    }
    let texts = AXReader.rowTexts(pid: flash.pid)
    guard let header = texts.firstIndex(of: "Suggested") else { throw UIFailure("no Suggested header") }
    let target = header + 1
    let title = AXReader.rowTitles(pid: flash.pid)[target]
    try selectRow(flash, index: target)
    let hidden = flash.configArray("hidden").count
    try postToQuery(flash, "Cmd+Shift+H") { KeyPoster.command(kVK_ANSI_H, shift: true) }
    guard AXReader.wait({ flash.configArray("hidden").count == hidden + 1 }) else {
        throw UIFailure("config.toml hidden did not gain the suggestion")
    }
    guard AXReader.wait({ !rows(under: "Suggested", flash).contains(title) }) else {
        throw UIFailure("\(title) is still suggested")
    }
    try typeText(flash, title.lowercased())
    try waitForTopRow(flash, title)
    return ""
}

/// Step 16: the clipboard scope, whose first row is the calculator copy, and Esc twice.
func clipboardScope(_ flash: LaunchedFlash) throws -> String {
    _ = try showPanel(flash)
    try typeText(flash, "clipboard history")
    try waitForTopRow(flash, "Clipboard History")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard
        AXReader.wait({
            AXReader.showsHeader("Clipboard History", pid: flash.pid)
                && AXReader.topRowTitle(pid: flash.pid) == "5"
        })
    else {
        throw UIFailure(
            "the clipboard scope did not show its header with row 0 \"5\": \(AXReader.rowTitles(pid: flash.pid).prefix(3))"
        )
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    guard
        AXReader.wait({
            AXReader.panel(pid: flash.pid) != nil && (AXReader.queryValue(pid: flash.pid) ?? "x") == ""
                && rows(under: "Pinned", flash).contains("Clipboard History")
        })
    else { throw UIFailure("the first Esc did not go back to the empty window") }
    try hidePanel(flash)
    return ""
}

/// Step 17: a Flash that was updated shows What's New once.
func whatsNewRow(_ state: RunState) throws -> String {
    let notes = state.scratch.path("notes.md")
    try "## 0.0.1 (test)\n\n- A note the release-notes step shows.\n".write(
        to: notes, atomically: true, encoding: .utf8)
    let flash = try AppUnderTest.relaunch(
        old: state.current, cache: state.scratch.path("cache"), timing: state.scratch.path("timing2.log"),
        extra: suiteArguments + mainFilesArguments + [
            "--last-seen-version", "0.0.0", "--release-notes", notes.path(percentEncoded: false),
        ])
    state.relaunched.withLock { $0 = flash }
    _ = try showPanel(flash)
    guard AXReader.wait({ !AXReader.rowTitles(pid: flash.pid).isEmpty }) else { throw UIFailure("no rows") }
    let first = AXReader.topRowTitle(pid: flash.pid) ?? ""
    guard first.hasPrefix("What's New in Flash ") else { throw UIFailure("row 0 is \(first), not What's New") }
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    var window: AXUIElement?
    guard
        AXReader.wait({
            window = AXReader.window(pid: flash.pid, identifier: "flash.whats-new")
            return window != nil
        }), let window
    else { throw UIFailure("the What's New window did not appear within 2 s") }
    let closed: Bool
    if let cont = AXReader.find("flash.whats-new.continue", under: window, depth: SettingsDriver.settingsSearchDepth) {
        closed = AXReader.press(cont)
    } else {
        closed = press(window, kAXCloseButtonAttribute)
    }
    guard closed,
        AXReader.wait({ AXReader.window(pid: flash.pid, identifier: "flash.whats-new") == nil })
    else { throw UIFailure("the What's New window did not close") }
    _ = try showPanel(flash)
    defer { try? hidePanel(flash) }
    guard AXReader.wait({ !AXReader.rowTitles(pid: flash.pid).isEmpty }) else { throw UIFailure("no rows") }
    guard AXReader.topRowTitle(pid: flash.pid)?.hasPrefix("What's New in Flash") != true else {
        throw UIFailure("the What's New row is still there")
    }
    return "notes=injected row=shown_once"
}

/// Step 18: the settings window becomes key, lists its pages, and gives its memory back.
func settingsOpensAndCloses(_ state: RunState) throws -> String {
    let flash = state.current
    var afterFirst = 0.0
    var routes: [String] = []
    for round in 0..<5 {
        let seen = flash.timing.lines(prefix: "settings key").count
        let window = try openSettings(flash)
        guard let line = flash.timing.waitForLine("settings key", after: seen, seconds: 2) else {
            throw UIFailure("no settings key line within 2 s")
        }
        routes.append(String(line.split(separator: " ").dropFirst(2).first ?? ""))
        for tab in ["general", "shortcuts", "account", "advanced", "import-export"] {
            guard
                AXReader.find("flash.settings.tab.\(tab)", under: window, depth: AXReader.windowSearchDepth)
                    != nil
            else { throw UIFailure("the settings sidebar does not list \(tab)") }
        }
        guard AXReader.find("flash.settings.sidebar", under: window, depth: AXReader.windowSearchDepth) != nil else {
            throw UIFailure("the settings sidebar did not appear")
        }
        try showSettingsPage("quicklinks", in: window)
        try showSettingsPage("advanced", in: window)
        guard let title = AXReader.string(window, kAXTitleAttribute), title == "Flash Settings" else {
            throw UIFailure("the settings window is titled \(AXReader.string(window, kAXTitleAttribute) ?? "nothing")")
        }
        try closeSettings(flash)
        // SwiftUI lets go of a closed window's views a main-loop turn later.
        sleep(footprintSettleSeconds)
        if round == 0 {
            afterFirst = try footprintMB(flash.pid)
        }
    }
    let growth = try footprintMB(flash.pid) - afterFirst
    let summary =
        "growth_after_5_mb=\(fmt(growth)) first_open_growth_mb=\(state.firstSettingsGrowth.withLock { $0 }) routes=\(Set(routes).sorted().joined(separator: ","))"
    guard growth <= settingsGrowthBudgetMB else { throw UIFailure("settings grew: \(summary)") }
    return summary
}

/// Step 19: the recorder sets the launcher hotkey, which then opens the panel.
func recorderChangesHotkey(_ flash: LaunchedFlash) throws -> String {
    defer {
        let seen = flash.timing.lines(prefix: "hotkey status=").count
        try? flash.setLauncherHotkey("alt+Space")
        _ = flash.timing.waitForLine("hotkey status=", after: seen, seconds: 5)
    }
    let window = try openSettings(flash)
    try showSettingsPage("general", in: window)
    guard
        let field = AXReader.find(
            "flash.settings.launcher-shortcut", under: window, depth: AXReader.windowSearchDepth),
        AXReader.press(field)
    else { throw UIFailure("the launcher shortcut field could not be pressed") }
    // Wait until the button reflects the armed recording state ("Press shortcut…").
    _ = AXReader.wait({
        AXReader.string(field, kAXTitleAttribute)?.contains("Press") == true
            || AXReader.texts(under: field, depth: AXReader.rowSearchDepth).contains { $0.contains("Press") }
    })
    try postToFlashWindow(flash, "the new combo") { KeyPoster.hyper(kVK_F18) }
    guard AXReader.wait({ flash.configText.contains("launcher_hotkey = \"ctrl+alt+shift+cmd+F18\"") }) else {
        throw UIFailure("config.toml did not get the recorded combo")
    }
    guard
        let fieldAgain = AXReader.find(
            "flash.settings.launcher-shortcut", under: window, depth: AXReader.windowSearchDepth),
        AXReader.press(fieldAgain)
    else { throw UIFailure("the launcher shortcut field could not be pressed again") }
    _ = AXReader.wait({
        AXReader.string(fieldAgain, kAXTitleAttribute)?.contains("Press") == true
            || AXReader.texts(under: fieldAgain, depth: AXReader.rowSearchDepth).contains { $0.contains("Press") }
    })
    try postToFlashWindow(flash, "Cmd+Y") { KeyPoster.command(kVK_ANSI_Y) }
    guard
        AXReader.wait({
            let words =
                AXReader.texts(under: window, depth: SettingsDriver.settingsSearchDepth)
                + [AXReader.description(under: window, depth: SettingsDriver.settingsSearchDepth) ?? ""]
            return words.contains { $0.contains("Used by Flash") }
        })
    else {
        throw UIFailure(
            "recording Cmd+Y did not say \"Used by Flash\": \(AXReader.texts(under: window, depth: SettingsDriver.settingsSearchDepth))"
        )
    }
    guard flash.configText.contains("launcher_hotkey = \"ctrl+alt+shift+cmd+F18\"") else {
        throw UIFailure("a refused combo changed config.toml")
    }
    try closeSettings(flash)
    let seen = flash.timing.lines(prefix: "show ").count
    KeyPoster.hyper(kVK_F18)
    guard flash.timing.waitForLine("show ", after: seen, seconds: 2) != nil,
        AXReader.wait({ AXReader.panel(pid: flash.pid) != nil && AXReader.queryIsFocused(pid: flash.pid) })
    else { throw UIFailure("the recorded combo did not open the panel") }
    try hidePanel(flash)
    return ""
}

/// Step 20: a command hotkey from config.toml runs its command.
func commandHotkeyRuns(_ flash: LaunchedFlash) throws -> String {
    guard flash.ready["runner"] == "record" else {
        throw UIFailure(
            "Flash does not record system commands (runner=\(flash.ready["runner"] ?? "none")); refusing to run one")
    }
    let registered = flash.timing.lines(prefix: "command hotkeys ").count
    try flash.writeConfig(baseConfig())
    guard
        flash.timing.waitForLine("command hotkeys ", after: registered, seconds: 5).map({
            $0.contains("problems=0")
        }) == true
    else { throw UIFailure("the command hotkeys were not registered after the config edit") }
    let seen = flash.timing.lines(prefix: "system screen_saver").count
    KeyPoster.hyper(kVK_F17)
    guard flash.timing.waitForLine("system screen_saver", after: seen, seconds: 2) != nil else {
        throw UIFailure("Ctrl+Option+Shift+Cmd+F17 did not run Start Screen Saver")
    }
    return ""
}

/// Step 21: ⌘Enter on a sum pastes it into the front app, and the clipboard comes back.
func pasteIntoTextEdit(_ state: RunState) throws -> String {
    let flash = state.current
    guard flash.ready["post"] == "1" else {
        throw UIFailure(
            "Flash.app has no grant to post keys (ready post=\(flash.ready["post"] ?? "none")): open System Settings > Privacy & Security, the pane where the terminal was allowed, press +, pick apps/mac/Flash/.build/app/Flash.app and switch it on"
        )
    }
    let document = try openDocument(state, "paste.txt")
    defer { document.close() }
    let marker = "flash-ui-marker-\(UInt32.random(in: 100_000...999_999))"
    PasteboardGuard.write(marker)
    let seen = flash.timing.lines(prefix: "paste ").count
    _ = try showPanel(flash)
    try typeText(flash, "6*7")
    try waitForTopRow(flash, "42")
    try postToQuery(flash, "Cmd+Enter") { KeyPoster.command(kVK_Return) }
    guard document.waitForText(2, { $0.contains("42") }) else {
        throw UIFailure("paste.txt does not contain 42 within 2 s")
    }
    guard let line = flash.timing.waitForLine("paste ", after: seen, seconds: 2) else {
        throw UIFailure("no paste line")
    }
    let kv = TimingLog.fields(line)
    let behavior = kv["behavior"] ?? "?"
    let times = line.split(separator: " ").dropFirst().prefix(2).compactMap { Int64($0) }
    let enterToPost = times.count == 2 ? fmt(ms(times[1] - times[0])) : "?"
    // `.alwaysAllow` is 2 (NSPasteboard.h); only then does Flash save and restore.
    if behavior == "2" {
        guard AXReader.wait(clipboardRestoreTimeoutSeconds, { PasteboardGuard.string == marker }) else {
            throw UIFailure("the clipboard was not restored after the paste")
        }
        return "restore=proven enter_to_post_ms=\(enterToPost)"
    }
    guard PasteboardGuard.string == "42" else {
        throw UIFailure("behavior=\(behavior) skips the restore, so the clipboard should read 42")
    }
    return "restore=skipped behavior=\(behavior) enter_to_post_ms=\(enterToPost)"
}
