import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

private func writeMultiTargetFile(_ url: URL, pid: pid_t, titles: [String]) throws {
    let lines = ([String(pid)] + titles).joined(separator: "\n") + "\n"
    try lines.write(to: url, atomically: true, encoding: .utf8)
}

private func isMinimized(_ window: AXUIElement) -> Bool {
    var ref: CFTypeRef?
    guard AXUIElementCopyAttributeValue(window, kAXMinimizedAttribute as CFString, &ref) == .success,
        let flag = ref as? Bool
    else {
        return false
    }
    return flag
}

private func launchSwitchWindowsFlash(
    _ state: RunState,
    name: String,
    targetFile: URL
) throws -> LaunchedFlash {
    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }
    let data = state.scratch.path("\(name)-data")
    let cache = state.scratch.path("\(name)-cache")
    let timing = state.scratch.path("timing-\(name).log")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let args = suiteArguments + ["--window-test-target-file", targetFile.path(percentEncoded: false)]
    let launched = try AppUnderTest.start(
        data: data, cache: cache, timing: timing, extra: args, waitForSettled: true)
    state.relaunched.withLock { $0 = launched }
    guard launched.hotkeyStatus == 0 else {
        throw UIFailure("switch-windows Flash could not register hotkey: \(launched.hotkeyStatus)")
    }
    return launched
}

@discardableResult
private func enterSwitchWindowsScope(_ flash: LaunchedFlash) throws -> String {
    let before = flash.timing.lines(prefix: "scope_entry open_windows ").count
    _ = try showPanel(flash)
    try typeText(flash, "switch windows")
    try waitForTopRow(flash, "Switch Windows")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard let line = flash.timing.waitForLine("scope_entry open_windows ", after: before, seconds: 5) else {
        throw UIFailure("missing scope_entry open_windows timing line")
    }
    return line
}

private func waitForOnlyRow(_ flash: LaunchedFlash, _ title: String) throws {
    guard AXReader.wait(3, { AXReader.selectableTitles(pid: flash.pid) == [title] }) else {
        throw UIFailure("rows did not filter to [\(title)]: \(AXReader.selectableTitles(pid: flash.pid))")
    }
}

/// Real-app step: opens a fresh TextEdit instance with two scratch documents, opens Switch Windows,
/// filters to the back document, presses Enter, verifies pid + focused window, and records five
/// scope entries for `scope_entry open_windows` timings.
func switchWindowsListsAndFocuses(_ state: RunState) throws -> String {
    let doc1Name = "flash-sw-first.txt"
    let doc2Name = "flash-sw-second.txt"
    let (pid, docs) = try openDocumentsInNewInstance(state, names: [doc1Name, doc2Name])
    defer { AppUnderTest.terminate(pid) }
    let doc2 = docs[1]

    let targetFile = state.scratch.path("sw-target-1.txt")
    try writeMultiTargetFile(targetFile, pid: pid, titles: [doc1Name, doc2Name])
    let flash = try launchSwitchWindowsFlash(state, name: "sw-focus", targetFile: targetFile)

    guard doc2.activate() else { throw UIFailure("could not focus \(doc2Name)") }
    try enterSwitchWindowsScope(flash)
    try typeText(flash, "sw-first")
    try waitForTopRow(flash, doc1Name)
    guard
        AXReader.wait(
            2,
            {
                AXReader.allRowTexts(pid: flash.pid).contains("TextEdit")
            })
    else {
        throw UIFailure("row 0 did not show TextEdit subtitle: \(AXReader.allRowTexts(pid: flash.pid))")
    }
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })

    let focused = AXReader.wait(2) {
        AXReader.frontmostPID() == pid
            && AXReader.focusedWindow(ofPID: pid).flatMap { AXReader.string($0, kAXTitleAttribute) } == doc1Name
    }
    guard focused else {
        throw UIFailure("Enter in Switch Windows did not focus \(doc1Name) on pid \(pid)")
    }

    var firstFeedSamples: [Int] = []
    for _ in 0..<5 {
        let line = try enterSwitchWindowsScope(flash)
        let fields = TimingLog.fields(line)
        guard let firstFeedMs = fields["first_feed_ms"].flatMap(Int.init) else {
            throw UIFailure("malformed scope_entry open_windows line: \(line)")
        }
        firstFeedSamples.append(firstFeedMs)
        try postToQuery(flash, "Esc") { KeyPoster.escape() }
        try postToQuery(flash, "Esc") { KeyPoster.escape() }
        _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
    }
    let sorted = firstFeedSamples.sorted()
    let medianMs = sorted[sorted.count / 2]
    return "focused \(doc1Name) on pid \(pid); 5 entries median_first_feed_ms=\(medianMs)"
}

/// Real-app step: verifies ⌘K entries, ⌘M minimize + subtitle, Enter restore, ⌃⌘F record,
/// ⌃⌘H record (`instances=1`), and ⌘⇧W close on the step's own TextEdit instance.
func windowActionsFollowTheRow(_ state: RunState) throws -> String {
    let doc1Name = "flash-act-first.txt"
    let doc2Name = "flash-act-second.txt"
    let (pid, docs) = try openDocumentsInNewInstance(state, names: [doc1Name, doc2Name])
    defer { AppUnderTest.terminate(pid) }
    let doc1 = docs[0]

    let targetFile = state.scratch.path("sw-target-2.txt")
    try writeMultiTargetFile(targetFile, pid: pid, titles: [doc1Name, doc2Name])
    let flash = try launchSwitchWindowsFlash(state, name: "sw-actions", targetFile: targetFile)

    guard doc1.activate() else { throw UIFailure("could not focus \(doc1Name)") }
    try enterSwitchWindowsScope(flash)
    try typeText(flash, "act-first")
    try waitForOnlyRow(flash, doc1Name)

    // Verify ⌘K menu lists every expected window action, then close it with Esc.
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    let expectedActions = [
        "Switch to Window", "Minimize Window", "Enter Full Screen", "Close Window", "Hide Application",
    ]
    guard
        AXReader.wait(
            3,
            {
                let names = AXReader.actionTexts(pid: flash.pid).map {
                    $0.split(separator: ",").first.map(String.init) ?? $0
                }
                return expectedActions.allSatisfy(names.contains)
            })
    else {
        throw UIFailure("window row ⌘K missing expected entries: \(AXReader.actionTexts(pid: flash.pid))")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait(2) { AXReader.queryIsFocused(pid: flash.pid) }

    // Minimize via ⌘M while panel stays open and verify subtitle updates to "TextEdit · Minimized".
    try postToQuery(flash, "Cmd+M") { KeyPoster.command(kVK_ANSI_M) }
    guard AXReader.wait(3, { isMinimized(doc1.window) }) else {
        throw UIFailure("Cmd+M did not minimize \(doc1Name)")
    }
    guard
        AXReader.wait(
            3,
            {
                AXReader.allRowTexts(pid: flash.pid).contains("TextEdit \u{00b7} Minimized")
            })
    else {
        throw UIFailure("minimized row subtitle did not update: \(AXReader.allRowTexts(pid: flash.pid))")
    }

    // Enter unminimizes and focuses doc1.
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
    guard AXReader.wait(3, { !isMinimized(doc1.window) && doc1.isFrontAndFocused }) else {
        throw UIFailure("Enter did not restore and focus minimized \(doc1Name)")
    }

    // Re-enter scope and verify ⌃⌘F records `open_window full_screen recorded` and hides panel.
    try enterSwitchWindowsScope(flash)
    try typeText(flash, "act-first")
    try waitForOnlyRow(flash, doc1Name)
    let fsBefore = flash.timing.lines(prefix: "open_window full_screen ").count
    try postToQuery(flash, "Ctrl+Cmd+F") {
        _ = KeyPoster.combo(kVK_ANSI_F, modifiers: [(kVK_Control, .maskControl), (kVK_Command, .maskCommand)])
    }
    guard
        let fsLine = flash.timing.waitForLine("open_window full_screen ", after: fsBefore, seconds: 3),
        fsLine.contains("recorded")
    else {
        throw UIFailure("Ctrl+Cmd+F did not record open_window full_screen recorded")
    }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })

    // Re-enter scope and verify ⌃⌘H records `app_action hide instances=1` and hides panel.
    try enterSwitchWindowsScope(flash)
    try typeText(flash, "act-first")
    try waitForOnlyRow(flash, doc1Name)
    let hideBefore = flash.timing.lines(prefix: "app_action hide ").count
    try postToQuery(flash, "Ctrl+Cmd+H") {
        _ = KeyPoster.combo(kVK_ANSI_H, modifiers: [(kVK_Control, .maskControl), (kVK_Command, .maskCommand)])
    }
    guard
        let hideLine = flash.timing.waitForLine("app_action hide ", after: hideBefore, seconds: 3),
        hideLine.contains("instances=1")
    else {
        throw UIFailure("Ctrl+Cmd+H did not record app_action hide instances=1")
    }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })

    // Re-enter scope and close doc2 via ⌘⇧W.
    try enterSwitchWindowsScope(flash)
    try typeText(flash, "act-second")
    try waitForOnlyRow(flash, doc2Name)
    try postToQuery(flash, "Cmd+Shift+W") {
        KeyPoster.command(kVK_ANSI_W, shift: true)
    }
    let closed = AXReader.wait(4) {
        !AXReader.windows(pid: pid).contains { AXReader.string($0, kAXTitleAttribute) == doc2Name }
    }
    guard closed else {
        throw UIFailure("Cmd+Shift+W did not close \(doc2Name)")
    }
    // Close does not hide the panel; leave Switch Windows and hide so the next step starts clean.
    if AXReader.panel(pid: flash.pid) != nil {
        try postToQuery(flash, "Esc") { KeyPoster.escape() }
        _ = AXReader.wait({ AXReader.queryValue(pid: flash.pid) == "" })
        try postToQuery(flash, "Esc") { KeyPoster.escape() }
        _ = AXReader.wait({ !AXReader.showsHeader("Switch Windows", pid: flash.pid) })
        if AXReader.panel(pid: flash.pid) != nil {
            try hidePanel(flash)
        }
    }
    return "verified ⌘K, minimized, restored, recorded full-screen & hide, and closed \(doc2Name)"
}

@discardableResult
private func enterMenuItemsScope(_ flash: LaunchedFlash) throws -> String {
    let before = flash.timing.lines(prefix: "scope_entry menu_items ").count
    _ = try showPanel(flash)
    try typeText(flash, "search menu items")
    try waitForTopRow(flash, "Search Menu Items")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard let line = flash.timing.waitForLine("scope_entry menu_items ", after: before, seconds: 5) else {
        throw UIFailure("missing scope_entry menu_items timing line")
    }
    return line
}

private func selectedRangeLength(of doc: TextDocument) -> Int? {
    guard let focused = AXReader.focusedElement(ofPID: doc.pid) else { return nil }
    var ref: CFTypeRef?
    guard
        AXUIElementCopyAttributeValue(focused, kAXSelectedTextRangeAttribute as CFString, &ref) == .success,
        let ref,
        CFGetTypeID(ref) == AXValueGetTypeID()
    else {
        return nil
    }
    let val = ref as! AXValue
    var range = CFRange()
    guard AXValueGetType(val) == .cfRange, AXValueGetValue(val, .cfRange, &range) else {
        return nil
    }
    return range.length
}

/// Real-app step: opens a fresh TextEdit instance with one scratch document, opens Search Menu
/// Items, verifies placeholder names TextEdit, verifies Select All shows Edit and ⌘A, verifies the
/// Apple menu is absent, and records five scope entries for `scope_entry menu_items` timings.
func menuItemsListsTheFrontAppsMenus(_ state: RunState) throws -> String {
    let docName = "flash-menu-list.txt"
    let (pid, docs) = try openDocumentsInNewInstance(state, names: [docName])
    defer { AppUnderTest.terminate(pid) }
    let doc = docs[0]

    let targetFile = state.scratch.path("menu-target-1.txt")
    try writeMultiTargetFile(targetFile, pid: pid, titles: [docName])
    let flash = try launchSwitchWindowsFlash(state, name: "menu-list", targetFile: targetFile)

    guard doc.activate() else { throw UIFailure("could not focus \(docName)") }
    try enterMenuItemsScope(flash)

    guard
        AXReader.wait(
            2,
            {
                guard let panel = AXReader.panel(pid: flash.pid),
                    let field = AXReader.find("flash.query", under: panel)
                else { return false }
                let placeholder = AXReader.string(field, kAXPlaceholderValueAttribute) ?? ""
                return placeholder.contains("TextEdit")
            })
    else {
        throw UIFailure("menu items placeholder did not name TextEdit")
    }

    try typeText(flash, "select all")
    try waitForTopRow(flash, "Select All")
    guard
        AXReader.wait(
            2,
            {
                let texts = AXReader.allRowTexts(pid: flash.pid)
                return texts.contains("Edit") && texts.contains("\u{2318}A")
            })
    else {
        throw UIFailure("Select All row missing Edit or ⌘A: \(AXReader.allRowTexts(pid: flash.pid))")
    }

    try postToQuery(flash, "Cmd+A") { KeyPoster.command(kVK_ANSI_A) }
    try postToQuery(flash, "Backspace") { KeyPoster.backspace() }
    try typeText(flash, "about this mac")
    guard AXReader.wait(2, { !AXReader.selectableTitles(pid: flash.pid).contains("Select All") }) else {
        throw UIFailure("query did not update after typing about this mac")
    }
    let aboutTitles = AXReader.selectableTitles(pid: flash.pid)
    guard !aboutTitles.contains(where: { $0.localizedCaseInsensitiveContains("About This Mac") }) else {
        throw UIFailure("Apple menu item appeared: \(aboutTitles)")
    }

    try postToQuery(flash, "Escape") { KeyPoster.escape() }
    try postToQuery(flash, "Escape") { KeyPoster.escape() }
    try postToQuery(flash, "Escape") { KeyPoster.escape() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })

    var firstFeedSamples: [Int] = []
    for _ in 0..<5 {
        guard doc.activate() else { throw UIFailure("could not re-focus \(docName)") }
        let line = try enterMenuItemsScope(flash)
        let fields = TimingLog.fields(line)
        guard let firstFeedMs = fields["first_feed_ms"].flatMap(Int.init) else {
            throw UIFailure("malformed scope_entry menu_items line: \(line)")
        }
        firstFeedSamples.append(firstFeedMs)
        try postToQuery(flash, "Escape") { KeyPoster.escape() }
        try postToQuery(flash, "Escape") { KeyPoster.escape() }
        _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
    }
    let sorted = firstFeedSamples.sorted()
    let medianMs = sorted[sorted.count / 2]
    return "listed TextEdit menus, excluded Apple menu, 5 entries median_first_feed_ms=\(medianMs)"
}

/// Real-app step: types text into a fresh TextEdit scratch document, runs Edit > Select All
/// through Search Menu Items, and verifies the document's `kAXSelectedTextRangeAttribute` covers
/// the whole text within 1 second.
func menuItemPressReachesTheDocument(_ state: RunState) throws -> String {
    let docName = "flash-menu-press.txt"
    let sample = "flash menu test"
    let (pid, docs) = try openDocumentsInNewInstance(state, names: [docName])
    defer { AppUnderTest.terminate(pid) }
    let doc = docs[0]

    let targetFile = state.scratch.path("menu-target-2.txt")
    try writeMultiTargetFile(targetFile, pid: pid, titles: [docName])
    let flash = try launchSwitchWindowsFlash(state, name: "menu-press", targetFile: targetFile)

    guard doc.activate() else { throw UIFailure("could not focus \(docName)") }
    try doc.post("type sample") { try KeyPoster.text(sample) }
    guard AXReader.wait(2, { doc.text.contains(sample) }) else {
        throw UIFailure("sample text did not arrive in \(docName)")
    }

    try enterMenuItemsScope(flash)
    try typeText(flash, "select all")
    try waitForTopRow(flash, "Select All")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })

    let selected = AXReader.wait(2) {
        (selectedRangeLength(of: doc) ?? 0) >= sample.count
    }
    guard selected else {
        throw UIFailure(
            "Select All press did not select text (len=\(selectedRangeLength(of: doc) ?? -1), want>=\(sample.count))"
        )
    }
    return "Select All selected \(selectedRangeLength(of: doc) ?? 0) chars in \(docName)"
}
