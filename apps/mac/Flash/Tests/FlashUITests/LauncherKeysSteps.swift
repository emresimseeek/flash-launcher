import AppKit
import Carbon.HIToolbox
import Foundation

/// Page size matching `PanelMetrics.visibleRows(forPanelHeight:)` for the active panel.
private func launcherPageStep(_ flash: LaunchedFlash) -> Int {
    SizeTokens.expectedVisibleRows(forPanelHeight: launcherBounds(flash)?.height ?? SizeTokens.expectedBaseSize.height)
}

private func waitForSelectedRow(_ flash: LaunchedFlash, _ expected: Int, label: String) throws {
    guard AXReader.wait(2, { (try? AXReader.selectedRowNumber(pid: flash.pid)) == expected }) else {
        let actual = (try? AXReader.selectedRowNumber(pid: flash.pid)) ?? -1
        throw UIFailure("\(label): expected row \(expected), got \(actual)")
    }
}

/// Real-app step: verifies ⌥↓, ⌥↑, PageDown, PageUp, ⌘↓, ⌘↑, ⌃N, ⌃P, ⌥↵ on an app row (no newline),
/// and ⌥↵ on a text clip (pastes plain text into TextEdit).
func launcherPageAndSectionKeys(_ state: RunState) throws -> String {
    let flash = state.current
    _ = try showPanel(flash)
    let pageStep = launcherPageStep(flash)
    try typeText(flash, "a")
    guard AXReader.wait(3, { AXReader.selectableTitles(pid: flash.pid).count > pageStep }) else {
        throw UIFailure("query 'a' did not list more than one page: \(AXReader.selectableTitles(pid: flash.pid).count)")
    }
    let total = AXReader.selectableTitles(pid: flash.pid).count
    let firstPage = min(pageStep, total - 1)

    try postToQuery(flash, "Option+Down") {
        KeyPoster.combo(kVK_DownArrow, modifiers: [(kVK_Option, .maskAlternate)])
    }
    try waitForSelectedRow(flash, firstPage, label: "Option+Down")

    try postToQuery(flash, "Option+Up") {
        KeyPoster.combo(kVK_UpArrow, modifiers: [(kVK_Option, .maskAlternate)])
    }
    try waitForSelectedRow(flash, 0, label: "Option+Up")

    try postToQuery(flash, "PageDown") { KeyPoster.tap(kVK_PageDown, flags: .maskSecondaryFn) }
    try waitForSelectedRow(flash, firstPage, label: "PageDown")

    try postToQuery(flash, "PageUp") { KeyPoster.tap(kVK_PageUp, flags: .maskSecondaryFn) }
    try waitForSelectedRow(flash, 0, label: "PageUp")

    try postToQuery(flash, "Cmd+Down") { KeyPoster.command(kVK_DownArrow) }
    guard AXReader.wait(2, { ((try? AXReader.selectedRowNumber(pid: flash.pid)) ?? 0) > 0 }) else {
        throw UIFailure("Cmd+Down did not move off row 0")
    }
    try postToQuery(flash, "Cmd+Up") { KeyPoster.command(kVK_UpArrow) }
    try postToQuery(flash, "Cmd+Up") { KeyPoster.command(kVK_UpArrow) }
    try waitForSelectedRow(flash, 0, label: "Cmd+Up")

    try postToQuery(flash, "Ctrl+N") { KeyPoster.combo(kVK_ANSI_N, modifiers: [(kVK_Control, .maskControl)]) }
    try waitForSelectedRow(flash, 1, label: "Ctrl+N")
    try postToQuery(flash, "Ctrl+P") { KeyPoster.combo(kVK_ANSI_P, modifiers: [(kVK_Control, .maskControl)]) }
    try waitForSelectedRow(flash, 0, label: "Ctrl+P")

    // Option-Return on a non-tertiary row must never insert a newline into the search field.
    try postToQuery(flash, "Option+Return") {
        KeyPoster.combo(kVK_Return, modifiers: [(kVK_Option, .maskAlternate)])
    }
    guard let query = AXReader.queryValue(pid: flash.pid), !query.contains("\n"), !query.contains("\r") else {
        throw UIFailure("Option+Return inserted a line break into the search field")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })

    let clipText = "flash-ui-tertiary-plain"
    let beforeClip = flash.timing.lines(prefix: "clip ").count
    PasteboardGuard.write(clipText)
    _ = flash.timing.waitForLine("clip ", after: beforeClip, seconds: 3)

    let doc = try openDocument(state, "keys-plain.txt")
    defer { doc.close() }
    try openClipboardScope(flash)
    // The clip was just copied so it is already row 0; avoid a redundant filter query whose
    // in-flight block would race with Option+Return.
    try waitForTopRow(flash, clipText)
    try postToQuery(flash, "Option+Return") {
        KeyPoster.combo(kVK_Return, modifiers: [(kVK_Option, .maskAlternate)])
    }
    guard doc.waitForText(2, { $0 == clipText }) else {
        throw UIFailure("Option+Return on text clip did not paste plain text: \(doc.text)")
    }
    return "rows=\(total) page=\(firstPage) plain_paste=ok"
}

/// Real-app step: searches for TextEdit and activates it, reopens the panel, and verifies ↑ recalls
/// the query into the empty root field.
func queryRecall(_ state: RunState) throws -> String {
    let flash = state.current
    _ = try showPanel(flash)
    try typeText(flash, "TextEdit")
    try waitForTopRow(flash, "TextEdit")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil }) else {
        throw UIFailure("panel did not hide after activating TextEdit")
    }

    _ = try showPanel(flash)
    try postToQuery(flash, "Up") { KeyPoster.tap(kVK_UpArrow) }
    guard AXReader.wait(2, { AXReader.queryValue(pid: flash.pid) == "TextEdit" }) else {
        throw UIFailure("Up did not recall query: \(AXReader.queryValue(pid: flash.pid) ?? "nil")")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
    return "recalled=TextEdit"
}
