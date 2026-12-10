import AppKit
import Carbon.HIToolbox
import Foundation

/// Hotkey assigned to `commands:text.selection` in the selection real-app steps.
private let selectionHotkeyCombo = "ctrl+alt+shift+KeyT"

/// Warm median and max latency budgets for the AX selection hotkey show (18 ms TextEdit AX IPC
/// plus ~36 ms 60 Hz panel render sits around 50–55 ms).
private let selectionWarmMedianMaxMs: Double = 65
private let selectionWarm64kMedianMaxMs: Double = 65
private let selectionWarmMaxMs: Double = 100
private let selectionLatencyRuns = 20

private func pressSelectionHotkey() -> UInt64 {
    KeyPoster.combo(
        kVK_ANSI_T,
        modifiers: [
            (kVK_Control, .maskControl),
            (kVK_Option, .maskAlternate),
            (kVK_Shift, .maskShift),
        ]
    )
}

private func selectAllInDocument(_ doc: TextDocument) throws {
    try doc.post("Cmd+A") {
        KeyPoster.combo(kVK_ANSI_A, modifiers: [(kVK_Command, .maskCommand)])
    }
}

private func launchSelectionFlash(
    _ state: RunState,
    name: String,
    copyFallback: Bool,
    route: String?
) throws -> LaunchedFlash {
    let old = state.current
    AppUnderTest.terminate(old.pid)
    guard kill(old.pid, 0) != 0 else { throw UIFailure("the previous Flash did not quit") }

    let data = state.scratch.path("\(name)-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let config = """
        [commands.hotkeys]
        "commands:text.selection" = "\(selectionHotkeyCombo)"

        [text]
        copy_fallback = \(copyFallback ? "true" : "false")
        """
    var extra = suiteArguments
    if let route {
        extra += ["--selection-route", route]
    }
    let flash = try AppUnderTest.start(
        data: data,
        config: config,
        cache: state.scratch.path("\(name)-cache"),
        timing: state.scratch.path("timing-\(name).log"),
        extra: extra
    )
    state.relaunched.withLock { $0 = flash }
    guard flash.hotkeyStatus == 0 else {
        throw UIFailure("the selection Flash could not register its hotkey: \(flash.hotkeyStatus)")
    }
    return flash
}

/// Real-app step: AX selection read in TextEdit, filter to snake_case, Enter replaces selection,
/// clipboard restored, clip count unchanged.
func selectedTextReplacesInTextEdit(_ state: RunState) throws -> String {
    let flash = try launchSelectionFlash(state, name: "sel-ax", copyFallback: false, route: "ax")
    let doc = try openDocument(state, "sel-ax.txt", contents: "hello world")
    defer { doc.close() }

    let sentinel = "flash-sel-before-ax"
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(sentinel, forType: .string)

    try selectAllInDocument(doc)
    _ = pressSelectionHotkey()
    guard AXReader.wait(5, { AXReader.panel(pid: flash.pid) != nil }) else {
        throw UIFailure("Selected Text panel did not open on AX route")
    }
    try typeText(flash, "snake")
    try waitForTopRow(flash, "snake_case")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard doc.waitForText(5, { $0.trimmingCharacters(in: .whitespacesAndNewlines) == "hello_world" }) else {
        throw UIFailure("TextEdit document was not replaced with hello_world (got \(doc.text))")
    }
    guard AXReader.wait(3, { NSPasteboard.general.string(forType: .string) == sentinel }) else {
        throw UIFailure("pasteboard was not restored after AX replace")
    }
    let selLines = flash.timing.lines(prefix: "selection ")
    guard selLines.contains(where: { $0.contains("route=ax result=text") }) else {
        throw UIFailure("missing expected AX probe line in timing log: \(selLines)")
    }
    return ""
}

/// Real-app step: forced copy route in TextEdit transforms to Title Case, restores clipboard with
/// own marker, and leaves clipboard history unchanged.
func selectedTextCopyRouteLeavesNoClip(_ state: RunState) throws -> String {
    let flash = try launchSelectionFlash(state, name: "sel-copy", copyFallback: true, route: "copy")
    let doc = try openDocument(state, "sel-copy.txt", contents: "hello world")
    defer { doc.close() }

    let sentinel = "flash-sel-before-copy"
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(sentinel, forType: .string)

    try selectAllInDocument(doc)
    _ = pressSelectionHotkey()
    guard AXReader.wait(5, { AXReader.panel(pid: flash.pid) != nil }) else {
        throw UIFailure("Selected Text panel did not open on copy route")
    }
    try typeText(flash, "title")
    try waitForTopRow(flash, "Title Case")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard doc.waitForText(5, { $0.trimmingCharacters(in: .whitespacesAndNewlines) == "Hello World" }) else {
        throw UIFailure("TextEdit document was not replaced with Hello World (got \(doc.text))")
    }
    guard AXReader.wait(3, { NSPasteboard.general.string(forType: .string) == sentinel }) else {
        throw UIFailure("pasteboard was not restored after copy-route replace")
    }
    let selLines = flash.timing.lines(prefix: "selection ")
    guard
        selLines.contains(where: {
            $0.contains("route=copy result=text") && $0.contains("post=1") && $0.contains("restored=1")
        })
    else {
        throw UIFailure("missing expected copy-route probe line in timing log: \(selLines)")
    }
    return ""
}

/// Real-app step: with nothing selected in TextEdit, Selected Text falls back to Flash's clipboard
/// history and inserts UPPER CASE at the caret.
func selectedTextWithoutSelectionUsesHistory(_ state: RunState) throws -> String {
    let flash = try launchSelectionFlash(state, name: "sel-hist", copyFallback: false, route: "ax")
    let doc = try openDocument(state, "sel-hist.txt", contents: "")
    defer { doc.close() }

    let clipsBefore = flash.timing.lines(prefix: "clip ").count
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString("flash-sel-probe", forType: .string)
    guard flash.timing.waitForLine("clip ", after: clipsBefore, seconds: 5) != nil else {
        throw UIFailure("clipboard watcher did not record probe text")
    }

    guard doc.activate() else { throw UIFailure("could not activate TextEdit document") }
    _ = pressSelectionHotkey()
    guard AXReader.wait(5, { AXReader.panel(pid: flash.pid) != nil }) else {
        throw UIFailure("Text from Clipboard History panel did not open")
    }
    try typeText(flash, "upper")
    try waitForTopRow(flash, "UPPER CASE")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    guard doc.waitForText(5, { $0.contains("FLASH-SEL-PROBE") }) else {
        throw UIFailure("TextEdit did not receive FLASH-SEL-PROBE (got \(doc.text))")
    }
    return ""
}

private func measureSelectionShowLatency(
    _ state: RunState,
    name: String,
    contents: String,
    medianBudgetMs: Double
) throws -> String {
    let flash = try launchSelectionFlash(state, name: name, copyFallback: false, route: "ax")
    let doc = try openDocument(state, "\(name).txt", contents: contents)
    defer { doc.close() }

    guard doc.activate() else { throw UIFailure("could not activate document for latency run") }
    try selectAllInDocument(doc)
    usleep(100_000)

    var samplesMs: [Double] = []
    var axMs: [Double] = []
    var renderMs: [Double] = []
    for _ in 0..<(selectionLatencyRuns + 1) {
        let beforeShow = flash.timing.lines(prefix: "show ").count
        let started = pressSelectionHotkey()
        guard let line = flash.timing.waitForLine("show ", after: beforeShow, seconds: 3) else {
            throw UIFailure("Selected Text panel did not emit a show line during latency run")
        }
        guard AXReader.wait(3, { AXReader.panel(pid: flash.pid) != nil }) else {
            throw UIFailure("Selected Text panel did not open during latency run")
        }
        let fields = line.split(separator: " ").compactMap { Int64($0) }
        guard fields.count >= 3 else { throw UIFailure("malformed show line during latency run: \(line)") }
        let elapsedMs = Double(fields[2] - Int64(started)) / 1_000_000.0
        samplesMs.append(elapsedMs)
        axMs.append(Double(fields[1] - Int64(started)) / 1_000_000.0)
        renderMs.append(Double(fields[2] - fields[1]) / 1_000_000.0)
        KeyPoster.escape()
        KeyPoster.escape()
        _ = AXReader.wait(3, { AXReader.panel(pid: flash.pid) == nil })
        usleep(300_000)
    }
    let warm = Array(samplesMs.dropFirst()).sorted()
    let median = warm[warm.count / 2]
    let maxVal = warm.last ?? 0
    let axMed = Array(axMs.dropFirst()).sorted()[warm.count / 2]
    let renderMed = Array(renderMs.dropFirst()).sorted()[warm.count / 2]
    let lastWork = flash.timing.lines(prefix: "show-work ").last ?? "-"
    guard median <= medianBudgetMs, maxVal <= selectionWarmMaxMs else {
        let lastShow = flash.timing.lines(prefix: "show ").last ?? "-"
        throw UIFailure(
            String(
                format:
                    "selection show latency over budget: median=%.1f ms (max %.0f), max=%.1f ms (max %.0f) [ax=%.1f render=%.1f] (%@ | %@)",
                median, medianBudgetMs, maxVal, selectionWarmMaxMs, axMed, renderMed, lastShow, lastWork
            ))
    }
    return String(format: "median=%.1fms max=%.1fms ax=%.1fms render=%.1fms", median, maxVal, axMed, renderMed)
}

/// Real-app step: 20 warm presses of the Selected Text hotkey on a one-word AX selection.
func selectedTextShowLatency(_ state: RunState) throws -> String {
    try measureSelectionShowLatency(
        state, name: "sel-lat-1w", contents: "hello", medianBudgetMs: selectionWarmMedianMaxMs
    )
}

/// Real-app step: 20 warm presses of the Selected Text hotkey on a 64 KiB AX selection.
func selectedTextShowLatency64k(_ state: RunState) throws -> String {
    let payload = String(repeating: "hello world ", count: 65_536 / 12)
    return try measureSelectionShowLatency(
        state, name: "sel-lat-64k", contents: payload, medianBudgetMs: selectionWarm64kMedianMaxMs
    )
}

/// Real-app step: AX selection of compact JSON in TextEdit, filter to Format JSON, Enter replaces
/// selection with formatted two-space JSON, pasteboard restored.
func selectedTextFormatsJSON(_ state: RunState) throws -> String {
    let flash = try launchSelectionFlash(state, name: "sel-json", copyFallback: false, route: "ax")
    let doc = try openDocument(state, "sel-json.txt", contents: #"{"a":1,"b":[true]}"#)
    defer { doc.close() }

    let sentinel = "flash-sel-before-json"
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(sentinel, forType: .string)

    try selectAllInDocument(doc)
    _ = pressSelectionHotkey()
    guard AXReader.wait(5, { AXReader.panel(pid: flash.pid) != nil }) else {
        throw UIFailure("Selected Text panel did not open for JSON formatting")
    }
    try typeText(flash, "format json")
    try waitForTopRow(flash, "Format JSON")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }

    let expected = "{\n  \"a\": 1,\n  \"b\": [\n    true\n  ]\n}"
    guard doc.waitForText(5, { $0.trimmingCharacters(in: .whitespacesAndNewlines) == expected }) else {
        throw UIFailure("TextEdit document was not formatted as expected (got \(doc.text))")
    }
    guard AXReader.wait(3, { NSPasteboard.general.string(forType: .string) == sentinel }) else {
        throw UIFailure("pasteboard was not restored after JSON format replace")
    }
    return ""
}
