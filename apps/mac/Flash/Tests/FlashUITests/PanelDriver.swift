import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// Upper bound on Down/Up arrow presses when stepping to a target row.
let maxArrowPresses = 40
/// Default timeout for waiting on a `home ` timing line.
private let homeWaitTimeoutSeconds: Double = 5

func showPanel(_ flash: LaunchedFlash) throws -> UInt64 {
    let posted = KeyPoster.optionSpace()
    guard AXReader.wait({ AXReader.panel(pid: flash.pid) != nil && AXReader.queryIsFocused(pid: flash.pid) }) else {
        throw UIFailure("Option+Space did not show the panel with the search field focused within 2 s")
    }
    return posted
}

/// Posts a key only while Flash's field is focused, so a panel that lost the keyboard never sends
/// the key to another app (the terminal running the tests).
func postToQuery(_ flash: LaunchedFlash, _ name: String, _ post: () -> Void) throws {
    guard AXReader.queryIsFocused(pid: flash.pid) else {
        throw UIFailure("flash.query is not focused; not posting \(name)")
    }
    post()
}

/// Posts a key only while one of Flash's own fields has the keyboard.
func postToFlashField(_ flash: LaunchedFlash, _ name: String, _ post: () throws -> Void) throws {
    let focused = AXReader.focusedIdentifier(pid: flash.pid)
    guard focused == "flash.query" || focused == "flash.actions.query" else {
        throw UIFailure("no Flash field is focused (\(focused ?? "none")); not posting \(name)")
    }
    try post()
}

/// Posts a key only while Flash is the app with the keyboard (its settings window).
func postToFlashWindow(_ flash: LaunchedFlash, _ name: String, _ post: () throws -> Void) throws {
    guard AXReader.frontmostPID() == flash.pid else { throw UIFailure("Flash is not in front; not posting \(name)") }
    try post()
}

/// Selects all and deletes in the currently focused Flash window field.
func clearFocusedField(in flash: LaunchedFlash) throws {
    try postToFlashWindow(flash, "Cmd+A") { KeyPoster.command(kVK_ANSI_A) }
    try postToFlashWindow(flash, "Backspace") { KeyPoster.backspace() }
}

/// Clears the launcher's search field with Cmd+A and Backspace.
func clearQuery(_ flash: LaunchedFlash) throws {
    try postToQuery(flash, "Cmd+A") { KeyPoster.command(kVK_ANSI_A) }
    try postToQuery(flash, "Backspace") { KeyPoster.backspace() }
}

func typeText(_ flash: LaunchedFlash, _ text: String) throws {
    try postToFlashField(flash, "text") { try KeyPoster.text(text) }
}

func hidePanel(_ flash: LaunchedFlash) throws {
    // Esc clears typed text before it hides, so a field with text takes two presses.
    if let query = AXReader.queryValue(pid: flash.pid), !query.isEmpty {
        try postToQuery(flash, "Esc") { KeyPoster.escape() }
        guard AXReader.wait({ AXReader.queryValue(pid: flash.pid) == "" }) else {
            throw UIFailure("Esc did not clear the typed text within 2 s")
        }
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait({ AXReader.panel(pid: flash.pid) == nil }) else {
        throw UIFailure("Esc did not hide the panel within 2 s")
    }
}

func waitForTopRow(_ flash: LaunchedFlash, _ title: String, seconds: Double = 3) throws {
    guard AXReader.wait(seconds, { AXReader.topRowTitle(pid: flash.pid) == title }) else {
        throw UIFailure("the top row is not \(title): \(AXReader.rowTitles(pid: flash.pid).prefix(4))")
    }
}

/// Moves the launcher's selection to `target` using Up/Down arrows, waiting for each key to land.
func selectRow(_ flash: LaunchedFlash, index target: Int) throws {
    for _ in 0..<maxArrowPresses {
        let current = AXReader.selectedRows(pid: flash.pid)
        if current == [target] { return }
        let movingDown = (current.first ?? 0) < target
        try postToQuery(flash, movingDown ? "Down" : "Up") {
            if movingDown { KeyPoster.down() } else { KeyPoster.tap(kVK_UpArrow) }
        }
        _ = AXReader.wait(0.5) { AXReader.selectedRows(pid: flash.pid) != current }
    }
    guard AXReader.selectedRows(pid: flash.pid) == [target] else {
        throw UIFailure("arrows did not reach row \(target): selected \(AXReader.selectedRows(pid: flash.pid))")
    }
}

/// The first `home` timing line after `count` that satisfies `match`.
func waitForHome(_ flash: LaunchedFlash, after count: Int, _ match: (String) -> Bool) -> String? {
    var found: String?
    _ = AXReader.wait(homeWaitTimeoutSeconds) {
        found = flash.timing.lines(prefix: "home ").dropFirst(count).first(where: match)
        return found != nil
    }
    return found
}

/// The rows under the header `name` (up to the next header, which has no title element).
func rows(under name: String, _ flash: LaunchedFlash) -> [String] {
    let texts = AXReader.rowTexts(pid: flash.pid)
    let titles = AXReader.rowTitles(pid: flash.pid)
    guard let header = texts.firstIndex(of: name) else { return [] }
    var out: [String] = []
    for index in texts.indices.dropFirst(header + 1) {
        guard index < titles.count, !titles[index].isEmpty else { break }
        out.append(titles[index])
    }
    return out
}

/// Shows the panel (using `show`, defaulting to `showPanel`), presses ⌘, and waits for the settings window.
func openSettings(
    _ flash: LaunchedFlash, show: (LaunchedFlash) throws -> Void = { _ = try showPanel($0) }
) throws -> AXUIElement {
    try show(flash)
    try postToQuery(flash, "Cmd+,") { KeyPoster.command(kVK_ANSI_Comma) }
    var window: AXUIElement?
    guard
        AXReader.wait({
            window = AXReader.focusedWindow(ofPID: flash.pid)
            return window.flatMap { AXReader.identifier($0) } == "flash.settings"
        }), let window
    else { throw UIFailure("the settings window did not become Flash's focused window within 2 s") }
    return window
}

func closeSettings(_ flash: LaunchedFlash) throws {
    try postToFlashWindow(flash, "Cmd+W") { KeyPoster.command(kVK_ANSI_W) }
    guard AXReader.wait({ AXReader.window(pid: flash.pid, identifier: "flash.settings") == nil }) else {
        throw UIFailure("Cmd+W did not close the settings window")
    }
}

/// Navigates the Settings sidebar (account row, General, Shortcuts, Advanced, Import & Export, then
/// every extension) to `page` and waits for its page root to appear.
func showSettingsPage(_ page: String, in window: AXUIElement) throws {
    let topTab: (tab: String, pageID: String)? =
        switch page {
        case "general": ("general", "general")
        case "commands": ("shortcuts", "commands")
        case "account": ("account", "account")
        case "advanced": ("advanced", "advanced")
        case "import-export": ("import-export", "import-export")
        default: nil
        }

    if let topTab {
        guard
            let button = AXReader.find(
                "flash.settings.tab.\(topTab.tab)", under: window, depth: AXReader.windowSearchDepth),
            AXReader.press(button)
        else { throw UIFailure("the settings top bar has no \(topTab.tab) tab") }
        guard
            AXReader.wait({
                AXReader.find(
                    "flash.settings.page.\(topTab.pageID)", under: window, depth: AXReader.windowSearchDepth) != nil
            })
        else { throw UIFailure("the \(topTab.pageID) page did not show") }
        return
    }

    if AXReader.find("flash.settings.sidebar", under: window, depth: AXReader.windowSearchDepth) == nil {
        guard
            let extTab = AXReader.find(
                "flash.settings.tab.extensions", under: window, depth: AXReader.windowSearchDepth),
            AXReader.press(extTab)
        else { throw UIFailure("the settings top bar has no extensions tab") }
        guard
            AXReader.wait({
                AXReader.find("flash.settings.sidebar", under: window, depth: AXReader.windowSearchDepth) != nil
            })
        else { throw UIFailure("the extensions sidebar did not appear") }
    }

    let targetID = "flash.settings.sidebar.\(page)"
    let selected: Bool
    if let entry = AXReader.find(targetID, under: window, depth: AXReader.windowSearchDepth) {
        selected = AXReader.press(entry) || AXReader.selectRow(holding: entry)
    } else if let row = AXReader.findRow(containing: targetID, under: window, depth: AXReader.windowSearchDepth) {
        selected = AXReader.selectRow(row)
    } else {
        throw UIFailure("the sidebar has no \(page) entry")
    }
    guard selected else { throw UIFailure("the sidebar entry \(page) could not be selected") }
    guard
        AXReader.wait({
            AXReader.find("flash.settings.page.\(page)", under: window, depth: AXReader.windowSearchDepth) != nil
        })
    else { throw UIFailure("the \(page) page did not show") }
}

/// Advances the 4-step Onboarding wizard from Step 1 (Welcome) -> Step 2 (Hotkey) -> Step 3 (Permissions).
func advanceWelcomeToPermissions(in window: AXUIElement, depth: Int = SettingsDriver.settingsSearchDepth) throws {
    for stepName in ["hotkey", "permissions"] {
        guard let next = AXReader.find("flash.welcome.next", under: window, depth: depth), AXReader.press(next) else {
            throw UIFailure("welcome Next button could not be pressed to reach \(stepName)")
        }
        let targetID = stepName == "hotkey" ? "flash.welcome.hotkey.option" : "flash.welcome.typing"
        guard AXReader.wait(3, { AXReader.find(targetID, under: window, depth: depth) != nil }) else {
            throw UIFailure("welcome wizard did not reach \(stepName) step (\(targetID))")
        }
    }
}
