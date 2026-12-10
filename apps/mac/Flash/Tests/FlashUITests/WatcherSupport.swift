import AppKit
import ApplicationServices
import Carbon.HIToolbox
import CoreGraphics
import Foundation

/// Short AX messaging timeout when probing the status-bar menu (menu tracking can stall AX calls).
private let axMenuTimeoutS: Float = 1.5
/// Default timeout for waiting on an `expand ` timing line.
private let expandLineTimeoutSeconds: Double = 3

/// The snippets the main Flash gets in the editor step (keywords no secondary instance uses).
let typedText = "flash-ui-test-typed"
let pastedLines = "flash-ui-test-line-one\nflash-ui-test-line-two"
let shiftText = "flash-ui-test-shift"
let accentText = "flash-ui-test-accent"

/// Runs the 20 watcher steps in fixed order.
func watcherSteps(_ state: RunState, _ step: (String, () throws -> String) throws -> Void) throws {
    try step("access_granted_without_a_second_prompt") { try accessGranted(state) }
    try step("snippet_editor_adds_snippets_and_the_tap_gets_keys") { try editorAddsSnippets(state) }
    try step("snippet_types_into_textedit") { try snippetTypes(state) }
    try step("snippet_pastes_multiline_and_restores_clipboard") { try snippetPastes(state) }
    try step("paste_key_follows_turkish_f_layout") { try turkishF(state) }
    try step("dead_key_and_marked_text") { try deadKey(state) }
    try step("user_types_during_expansion") { try typesDuringExpansion(state) }
    try step("secure_input_pauses_snippets") { try secureInputPauses(state) }
    try step("copy_enters_history_and_pasteboard_access") { try copyEntersHistory(state) }
    try step("ignored_app_copy_is_not_recorded") { try ignoredApp(state) }
    try step("enter_pastes_clip_and_cmd_enter_copies") { try clipPasteAndCopy(state) }
    try step("clip_pin_and_kind_filter") { try clipPinAndKindFilter(state) }
    try step("onboarding_sheet_and_deep_link") { try onboardingSheet(state) }
    try step("idle_watchers_on_vs_off") { try idleOnVsOff(state) }
    try step("expand_switch_removes_the_tap") { try expandSwitch(state) }
    try step("long_snippet_always_pastes") { try longSnippet(state) }
    try step("welcome_window_first_launch") { try welcomeWindow(state) }
    try step("typing_cost") { try typingCost(state) }
    try step("copy_cost") { try copyCost(state) }
    try step("expansion_latency") { try expansionLatency(state) }
    try step("memory_after_100_copies_and_100_expansions") { try memoryAfterCycles(state) }
}

/// Flash's taps in the system's tap list.
func flashTaps(_ pid: pid_t) -> [CGEventTapInformation] {
    var count: UInt32 = 0
    guard CGGetEventTapList(0, nil, &count) == .success, count > 0 else { return [] }
    var list = [CGEventTapInformation](repeating: CGEventTapInformation(), count: Int(count))
    var filled: UInt32 = 0
    guard CGGetEventTapList(count, &list, &filled) == .success else { return [] }
    return list.prefix(Int(filled)).filter { $0.tappingProcess == pid }
}

/// The on-screen windows of other processes, to see a system prompt appear.
func otherWindows(excluding pid: pid_t) -> Int {
    let own = getpid()
    return WindowList.onScreen().filter { $0.pid != pid && $0.pid != own }.count
}

/// Waits for the next `expand ` line after `count`.
func expandLine(_ flash: LaunchedFlash, after count: Int) throws -> [String: String] {
    guard let line = flash.timing.waitForLine("expand ", after: count, seconds: expandLineTimeoutSeconds) else {
        throw UIFailure("no expand line within \(Int(expandLineTimeoutSeconds)) s")
    }
    return TimingLog.fields(line)
}

/// Types `keys` into the document and waits for the expansion to land.
func expand(_ doc: TextDocument, _ flash: LaunchedFlash, _ keys: String, until match: (String) -> Bool) throws
    -> [String: String]
{
    let seen = flash.timing.lines(prefix: "expand ").count
    try doc.post("keys") { try KeyPoster.text(keys) }
    guard doc.waitForText(3, match) else {
        throw UIFailure("the document does not show the expansion of \(keys): \(doc.text.suffix(60))")
    }
    return try expandLine(flash, after: seen)
}

/// Launches a secondary Flash with its own folders, timing file and rare launcher combo.
func launchSecondFlash(
    _ state: RunState, _ name: String, combo: String, extra: [String] = [], relaunch: Bool = false
) throws -> LaunchedFlash {
    let data = state.scratch.path("\(name)-data")
    let secondary = try AppUnderTest.start(
        data: data, config: relaunch ? nil : baseConfig(launcher: combo),
        cache: state.scratch.path("\(name)-cache"),
        timing: state.scratch.path("\(name)\(relaunch ? "-2" : "").log"),
        extra: suiteArguments + extra, waitForSettled: true)
    state.extraFlashPIDs.withLock { $0.append(secondary.pid) }
    return secondary
}

func stopSecondFlash(_ state: RunState, _ secondary: LaunchedFlash) {
    AppUnderTest.terminate(secondary.pid)
    state.extraFlashPIDs.withLock { $0.removeAll { $0 == secondary.pid } }
}

/// Opens a secondary Flash's Snippets settings page using its own hyper combo.
func secondFlashSettings(_ secondary: LaunchedFlash, key: Int) throws -> SettingsDriver {
    let window = try openSettings(secondary) { flash in
        KeyPoster.hyper(key)
        guard AXReader.wait({ AXReader.panel(pid: flash.pid) != nil && AXReader.queryIsFocused(pid: flash.pid) }) else {
            throw UIFailure("the secondary instance's combo did not show its panel")
        }
    }
    try showSettingsPage("snippets", in: window)
    return SettingsDriver(flash: secondary, window: window)
}

func openClipboardScope(_ flash: LaunchedFlash) throws {
    _ = try showPanel(flash)
    try typeText(flash, "clipboard history")
    try waitForTopRow(flash, "Clipboard History")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait({ AXReader.showsHeader("Clipboard History", pid: flash.pid) }) else {
        throw UIFailure("the clipboard scope did not open")
    }
}

/// The clipboard scope's row titles once row 0 is `top`, a clip known to be recorded.
func loadedRowTitles(_ flash: LaunchedFlash, top: String) throws -> [String] {
    var titles: [String] = []
    guard
        AXReader.wait(
            2,
            {
                titles = AXReader.rowTitles(pid: flash.pid)
                return titles.first { !$0.isEmpty } == top
            })
    else { throw UIFailure("the top row is \(titles.first { !$0.isEmpty } ?? "none"), expected \(top)") }
    return titles
}

func closeClipboardScope(_ flash: LaunchedFlash) throws {
    // Clear typed query first if non-empty, then leave clipboard scope, then hide the panel.
    if let query = AXReader.queryValue(pid: flash.pid), !query.isEmpty {
        try postToQuery(flash, "Esc") { KeyPoster.escape() }
        _ = AXReader.wait { AXReader.queryValue(pid: flash.pid) == "" }
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait { AXReader.queryValue(pid: flash.pid) == "" }
    try hidePanel(flash)
}

/// `text` with `key = value` in `[table]`.
func withSetting(_ text: String, table: String, key: String, value: String) -> String {
    var lines = text.components(separatedBy: "\n")
    let line = "\(key) = \(value)"
    let header = "[\(table)]"
    let trimmed = { (index: Int) in lines[index].trimmingCharacters(in: .whitespaces) }
    guard let start = lines.indices.first(where: { trimmed($0) == header }) else {
        return text + (text.hasSuffix("\n") ? "" : "\n") + "\n\(header)\n\(line)\n"
    }
    let end = lines.indices.dropFirst(start + 1).first(where: { trimmed($0).hasPrefix("[") }) ?? lines.count
    let keyLine = (start + 1..<end).first(where: {
        trimmed($0).hasPrefix("\(key) =") || trimmed($0).hasPrefix("# \(key) =")
    })
    if let keyLine {
        lines[keyLine] = line
    } else {
        lines.insert(line, at: start + 1)
    }
    return lines.joined(separator: "\n")
}

/// Clicks "Expand Snippets" in Flash's menu bar menu through AX.
func pressExpandInMenu(_ flash: LaunchedFlash) -> Bool {
    let app = AXUIElementCreateApplication(flash.pid)
    AXUIElementSetMessagingTimeout(app, axMenuTimeoutS)
    guard let raw = AXReader.attribute(app, kAXExtrasMenuBarAttribute), CFGetTypeID(raw) == AXUIElementGetTypeID()
    else { return false }
    let bar = raw as! AXUIElement
    AXUIElementSetMessagingTimeout(bar, axMenuTimeoutS)
    guard let item = AXReader.elements(bar, kAXChildrenAttribute).first else { return false }
    AXUIElementSetMessagingTimeout(item, axMenuTimeoutS)
    _ = AXUIElementPerformAction(item, kAXPressAction as CFString)
    func openMenu() -> AXUIElement? {
        AXReader.elements(item, kAXChildrenAttribute).first { AXReader.string($0, kAXRoleAttribute) == kAXMenuRole }
    }
    var entry: AXUIElement?
    _ = AXReader.wait(2) {
        entry = openMenu().flatMap { menu in
            AXReader.elements(menu, kAXChildrenAttribute).first {
                AXReader.string($0, kAXTitleAttribute) == "Expand Snippets"
            }
        }
        return entry != nil
    }
    func closeMenu() {
        if let menu = openMenu() {
            _ = AXUIElementPerformAction(menu, kAXCancelAction as CFString)
        }
        if !AXReader.wait(1, { openMenu() == nil }) {
            KeyPoster.escape()
            _ = AXReader.wait(1) { openMenu() == nil }
        }
    }
    guard let entry else {
        closeMenu()
        return false
    }
    AXUIElementSetMessagingTimeout(entry, axMenuTimeoutS)
    _ = AXUIElementPerformAction(entry, kAXPressAction as CFString)
    if !AXReader.wait(2, { openMenu() == nil }) { closeMenu() }
    return true
}

/// Copies the document's whole text with ⌘A ⌘C.
func copyAll(_ doc: TextDocument) throws {
    try doc.post("Cmd+A") { KeyPoster.command(kVK_ANSI_A) }
    try doc.post("Cmd+C") { KeyPoster.command(kVK_ANSI_C) }
}
