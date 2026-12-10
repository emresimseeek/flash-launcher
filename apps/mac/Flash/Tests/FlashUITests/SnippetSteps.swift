import AppKit
import ApplicationServices
import Carbon.HIToolbox
import CoreGraphics
import Foundation

/// Bit mask for `CGEventType.keyDown` in an event tap's `eventsOfInterest`.
private let keyDownMask: UInt64 = 1 << UInt64(CGEventType.keyDown.rawValue)
/// Temporary-paste restore delay in the app (ms), used to compute restore margin.
private let restoreDelayMs = 300.0
/// Deep AX search depth for SwiftUI welcome/settings rows.
private let swiftUIDeepDepth = 32

func accessGranted(_ state: RunState) throws -> String {
    let flash = state.current
    let windowsBefore = otherWindows(excluding: flash.pid)
    let ready = flash.ready
    guard ready["ax"] == "1", ready["post"] == "1" else {
        let version = ProcessInfo.processInfo.operatingSystemVersion
        if version.majorVersion == 27, version.minorVersion < 3 {
            throw UIFailure(
                "Flash.app has no Accessibility-class grant. Open System Settings > Privacy & Security > Device Control and Data Access, switch Flash on (if it is missing, add apps/mac/Flash/.build/app/Flash.app with +), then rerun `just mac-ui-test`."
            )
        }
        throw UIFailure(
            "Flash.app has no grant to post and watch keys. Open System Settings > Privacy & Security, find the setting that lists apps allowed to control the computer (macOS 27.3 split it), select Flash from the list, then rerun."
        )
    }
    guard ready["keys"] == "tap", ready["expand"] == "1" else {
        throw UIFailure("ready says keys=\(ready["keys"] ?? "-") expand=\(ready["expand"] ?? "-")")
    }
    let access = ready["pb_access"] ?? "-"
    guard access != "1", access != "3" else {
        throw UIFailure(
            "Flash's clipboard setting is Ask or Deny (pb_access=\(access)): set Flash to Allow in Privacy & Security > Paste from Other Apps, quit and rerun"
        )
    }
    guard flashTaps(flash.pid).isEmpty else { throw UIFailure("a tap exists with no snippet") }
    let appeared = otherWindows(excluding: flash.pid) - windowsBefore
    return "pb_access=\(access) new_windows=\(max(0, appeared))"
}

func editorAddsSnippets(_ state: RunState) throws -> String {
    let flash = state.current
    let windowsBefore = otherWindows(excluding: flash.pid)
    let editor = try SettingsDriver.open(flash)
    defer { try? editor.close() }
    let seenTap = flash.timing.lines(prefix: "tap mask=").count
    if let refused = try editor.add(name: "Typed", keyword: "tktk", text: typedText) {
        throw UIFailure("tktk was refused: \(refused)")
    }
    guard let tapLine = flash.timing.waitForLine("tap mask=", after: seenTap, seconds: 5) else {
        throw UIFailure("the first save started no tap")
    }
    let mask = UInt64(TimingLog.fields(tapLine)["mask"]?.dropFirst(2) ?? "0", radix: 16) ?? 0
    guard mask & keyDownMask != 0 else { throw UIFailure("the tap kept no key-down bit: \(tapLine)") }
    guard
        let tap = flashTaps(flash.pid).first, tap.tapPoint == .cgSessionEventTap, tap.options == .listenOnly,
        tap.enabled
    else { throw UIFailure("CGGetEventTapList lists no enabled, listen-only session tap of Flash") }
    for (name, keyword, text) in [
        ("Lines", "tkpp", pastedLines), ("Shift", "tkQ", shiftText), ("Accent", "tké", accentText),
    ] {
        if let refused = try editor.add(name: name, keyword: keyword, text: text) {
            throw UIFailure("\(keyword) was refused: \(refused)")
        }
    }
    guard let refusal = try editor.add(name: "Clash", keyword: "tkt", text: "never") else {
        throw UIFailure("tkt was added although it clashes with tktk")
    }
    guard !editor.tableTexts.contains("tkt") else { throw UIFailure("tkt is in the table") }
    let appeared = otherWindows(excluding: flash.pid) - windowsBefore
    return
        "mask=0x\(String(mask, radix: 16)) path=typed refusal_shown=\(!refusal.isEmpty) new_windows=\(max(0, appeared))"
}

func snippetTypes(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "type.txt")
    defer { doc.close() }
    let keyword = "tktk"
    let first = try expand(doc, flash, "x \(keyword)") { $0.lowercased() == "x " + typedText }
    guard first["mode"] == "type" else { throw UIFailure("mode=\(first["mode"] ?? "-")") }
    let expectedOwn = keyword.count + typedText.unicodeScalars.count
    let own = Int(first["own_dropped"] ?? "") ?? -1
    guard own == expectedOwn else {
        throw UIFailure("own_dropped=\(own), expected \(expectedOwn)")
    }
    _ = try expand(doc, flash, keyword) { $0.lowercased() == "x " + typedText + typedText }
    let seen = flash.timing.lines(prefix: "expand ").count
    try doc.post("tk") { try KeyPoster.text("tk") }
    // Intentional 150 ms Shift hold to verify the injector waits for held modifiers to release.
    try doc.post("Shift+Q") {
        KeyPoster.key(kVK_Shift, down: true, flags: .maskShift)
        KeyPoster.tap(kVK_ANSI_Q, flags: .maskShift)
        usleep(150_000)
        KeyPoster.key(kVK_Shift, down: false)
    }
    guard doc.waitForText(3, { $0.hasSuffix(shiftText) }) else {
        throw UIFailure("the Shift keyword gave \(doc.text.suffix(40))")
    }
    _ = try expandLine(flash, after: seen)
    return "own_dropped=\(own) by_tag=\(first["by_tag"] ?? "-") by_pid=\(first["by_pid"] ?? "-")"
}

func snippetPastes(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "paste-snippet.txt")
    defer { doc.close() }
    PasteboardGuard.write("flash-ui-test-sentinel")
    let count = PasteboardGuard.changeCount
    let pastes = flash.timing.lines(prefix: "paste ").count
    let keyword = "tkpp"
    let line = try expand(doc, flash, keyword) { $0 == pastedLines }
    let seenAt = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
    guard line["mode"] == "paste" else { throw UIFailure("mode=\(line["mode"] ?? "-")") }
    guard AXReader.wait(1, { PasteboardGuard.string == "flash-ui-test-sentinel" }) else {
        throw UIFailure("the clipboard was not restored: \(PasteboardGuard.string ?? "nil")")
    }
    guard PasteboardGuard.changeCount == count + 2 else {
        throw UIFailure("the change count moved \(PasteboardGuard.changeCount - count) times, expected 2")
    }
    let expectedOwn = keyword.count + 1
    let own = Int(line["own_dropped"] ?? "") ?? -1
    guard own == expectedOwn else { throw UIFailure("own_dropped=\(own), expected \(keyword.count) + 1") }
    var race = "?"
    if let paste = flash.timing.waitForLine("paste ", after: pastes, seconds: 2),
        let posted = paste.split(separator: " ").dropFirst(2).first.flatMap({ UInt64($0) })
    {
        race = fmt(restoreDelayMs - ms(Int64(seenAt) - Int64(posted)))
    }
    return "own_dropped=\(own) restore_margin_ms=\(race)"
}

func turkishF(_ state: RunState) throws -> String {
    let flash = state.current
    guard let target = onMain({ LayoutSwitcher.turkishF() }) else {
        throw UIFailure("no Turkish F layout is installed")
    }
    let doc = try openDocument(state, "turkish.txt")
    defer { doc.close() }
    let changes = flash.timing.lines(prefix: "keys layout_changes=").count
    let result = try LayoutSwitcher.with(target) {
        guard flash.timing.waitForLine("keys layout_changes=", after: changes, seconds: 3) != nil else {
            throw UIFailure("Flash saw no layout change")
        }
        guard let vKey = onMain({ KeyPoster.commandVKey() }) else { throw UIFailure("Turkish F has no ⌘V key") }
        guard vKey != kVK_ANSI_V else { throw UIFailure("Turkish F's V is on 0x09, so the step would prove nothing") }
        let seen = flash.timing.lines(prefix: "expand ").count
        try doc.post("tkpp") { try KeyPoster.typeInLayout("tkpp") }
        guard doc.waitForText(3, { $0 == pastedLines }) else {
            throw UIFailure("Turkish F paste gave \(doc.text.suffix(60))")
        }
        let line = try expandLine(flash, after: seen)
        guard line["vkey"] == String(vKey) else { throw UIFailure("vkey=\(line["vkey"] ?? "-"), layout V is \(vKey)") }
        return "vkey=\(vKey) layout=\(target.id)"
    }
    _ = flash.timing.waitForLine("keys layout_changes=", after: changes + 1, seconds: 3)
    return result
}

func deadKey(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "dead.txt")
    defer { doc.close() }
    try doc.post("Option+E E") { KeyPoster.deadKeyE() }
    let composed = doc.waitForText(2) { $0 == "é" }
    try doc.post("space") { try KeyPoster.text(" ") }
    let seen = flash.timing.lines(prefix: "expand ").count
    try doc.post("tké") { try KeyPoster.textWithAccents("tké") }
    let expanded = doc.waitForText(3) { $0.hasSuffix(accentText) }
    _ = flash.timing.waitForLine("expand ", after: seen, seconds: 1)
    let outcome = composed ? (expanded ? "composed_expanded" : "composed_not_expanded") : "not_composed"
    return "deadkey outcome=\(outcome)"
}

func typesDuringExpansion(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "during.txt")
    defer { doc.close() }
    let seen = flash.timing.lines(prefix: "expand ").count
    try doc.post("tktk") {
        try KeyPoster.text("tktk")
        for letter in "abcde" {
            usleep(1000)
            try KeyPoster.text(String(letter))
        }
    }
    let line = flash.timing.waitForLine("expand ", after: seen, seconds: 2).map(TimingLog.fields) ?? [:]
    _ = doc.waitForText(2) { $0.count >= 9 }
    let text = doc.text
    let outcome = text == "tktkabcde" ? "kept_keyword" : (text.contains(typedText) ? "expanded" : "other")
    return
        "outcome=\(outcome) length=\(text.count) expand_cancelled=\(line["expand_cancelled"] ?? "-") refused=\(line["refused"] ?? "-")"
}

func secureInputPauses(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "secure.txt")
    defer { doc.close() }
    var enabled = 0
    defer {
        while enabled > 0 {
            DisableSecureEventInput()
            enabled -= 1
        }
    }
    let seenSecure = flash.timing.lines(prefix: "secure ").count
    let seenStatus = flash.timing.lines(prefix: "status ").count
    EnableSecureEventInput()
    enabled += 1
    let finder = NSRunningApplication.runningApplications(withBundleIdentifier: "com.apple.finder").first
    finder?.activate()
    _ = waitFrontmost(bundleID: "com.apple.finder", seconds: 2)
    guard doc.activate() else { throw UIFailure("TextEdit did not come back to the front") }
    guard flash.timing.waitForLine("secure on", after: seenSecure, seconds: 3) != nil else {
        throw UIFailure("Flash wrote no secure on line")
    }
    guard
        AXReader.wait(
            2,
            {
                flash.timing.lines(prefix: "status ").dropFirst(seenStatus).contains("status secure_paused")
            })
    else { throw UIFailure("no status secure_paused") }
    let expands = flash.timing.lines(prefix: "expand ").count
    try doc.post("tktk") { try KeyPoster.text("tktk") }
    _ = doc.waitForText(1) { $0 == "tktk" }
    let whileOn = doc.text
    let noExpand = flash.timing.lines(prefix: "expand ").dropFirst(expands).allSatisfy { $0.contains("refused=secure") }
    guard noExpand else { throw UIFailure("an expansion ran while secure input was on") }
    DisableSecureEventInput()
    enabled -= 1
    finder?.activate()
    _ = waitFrontmost(bundleID: "com.apple.finder", seconds: 2)
    guard doc.activate() else { throw UIFailure("TextEdit did not come back to the front") }
    guard flash.timing.waitForLine("secure off", after: seenSecure, seconds: 3) != nil else {
        throw UIFailure("Flash wrote no secure off line")
    }
    try doc.post("space") { try KeyPoster.text(" ") }
    _ = try expand(doc, flash, "tktk") { $0.hasSuffix(typedText) }
    return "while_on=\(whileOn == "tktk" ? "keys_arrived" : (whileOn.isEmpty ? "keys_swallowed" : "other"))"
}

func expandSwitch(_ state: RunState) throws -> String {
    let flash = state.current
    let statuses = flash.timing.lines(prefix: "status ").count
    let switchedOff = {
        flash.timing.lines(prefix: "status ").dropFirst(statuses).contains("status expand_off")
    }
    var path = "page_toggle"
    if pressExpandInMenu(flash) {
        path = AXReader.wait(2, switchedOff) ? "menu" : "page_toggle menu=no_effect"
    }
    let viaMenu = path == "menu"
    func togglePage() throws {
        let editor = try SettingsDriver.open(flash)
        do { try editor.press(SettingsDriver.expandToggleID) } catch {
            try? editor.close()
            throw error
        }
        try editor.close()
    }
    if !viaMenu { try togglePage() }
    guard AXReader.wait(1, { flashTaps(flash.pid).isEmpty }) else {
        throw UIFailure("the tap is still listed after the switch went off (menu=\(viaMenu))")
    }
    guard AXReader.wait(2, { flash.configText.contains("expand = false") }) else {
        throw UIFailure("config.toml does not read expand = false")
    }
    guard switchedOff() else { throw UIFailure("no status expand_off") }
    let doc = try openDocument(state, "switch.txt")
    defer { doc.close() }
    try doc.post("tktk") { try KeyPoster.text("tktk") }
    _ = doc.waitForText(1) { $0.lowercased() == "tktk" }
    guard doc.text.lowercased() == "tktk" else { throw UIFailure("tktk changed while off: \(doc.text)") }
    if viaMenu {
        guard pressExpandInMenu(flash) else { throw UIFailure("the menu item was reachable once, not twice") }
    } else {
        try togglePage()
    }
    guard AXReader.wait(2, { !flashTaps(flash.pid).isEmpty }) else {
        throw UIFailure("the tap did not come back")
    }
    guard doc.activate() else { throw UIFailure("TextEdit did not come back") }
    try doc.post("space") { try KeyPoster.text(" ") }
    _ = try expand(doc, flash, "tktk") { $0.lowercased() == "tktk " + typedText }
    return "path=\(path)"
}

func longSnippet(_ state: RunState) throws -> String {
    let flash = state.current
    let original = flash.configText
    try flash.writeConfig(withSetting(original, table: "snippets", key: "paste_threshold", value: "65537"))
    defer { try? flash.writeConfig(original) }
    let long = String(repeating: "abcdefghij", count: 200) + "z"
    let editor = try SettingsDriver.open(flash)
    guard AXReader.wait(5, { editor.value("flash.snippets.threshold")?.filter(\.isNumber) == "65537" }) else {
        let shown = editor.value("flash.snippets.threshold") ?? "nil"
        try? editor.close()
        throw UIFailure("the threshold did not become 65537 after the hand edit (the page shows \(shown))")
    }
    if let refused = try editor.add(name: "Long", keyword: "tklg", text: long) {
        try? editor.close()
        throw UIFailure("tklg was refused: \(refused)")
    }
    try editor.close()
    PasteboardGuard.write("flash-ui-test-sentinel-long")
    let doc = try openDocument(state, "long.txt")
    defer { doc.close() }
    let line = try expand(doc, flash, "tklg") { $0 == long }
    guard line["mode"] == "paste" else { throw UIFailure("mode=\(line["mode"] ?? "-") for 2001 scalars") }
    guard AXReader.wait(1, { PasteboardGuard.string == "flash-ui-test-sentinel-long" }) else {
        throw UIFailure("the clipboard was not restored")
    }
    return "scalars=\(line["scalars"] ?? "-")"
}

func welcomeWindow(_ state: RunState) throws -> String {
    let secondary = try launchSecondFlash(
        state, "welcome", combo: "ctrl+alt+shift+cmd+F12",
        extra: ["--welcome", "show", "--access-override", "denied"])
    defer { stopSecondFlash(state, secondary) }
    var window: AXUIElement?
    guard
        AXReader.wait(
            2,
            {
                window = AXReader.focusedWindow(ofPID: secondary.pid)
                return window.flatMap { AXReader.identifier($0) } == "flash.welcome"
            }), let window
    else { throw UIFailure("the welcome window is not visible and key within 2 s") }
    try advanceWelcomeToPermissions(in: window, depth: swiftUIDeepDepth)
    guard let typing = AXReader.find("flash.welcome.typing", under: window, depth: swiftUIDeepDepth) else {
        throw UIFailure("no typing row")
    }
    let before = otherWindows(excluding: secondary.pid)
    guard
        let allow = AXReader.find(
            "flash.welcome.typing.allow", under: typing, depth: SettingsDriver.settingsSearchDepth),
        AXReader.press(allow)
    else { throw UIFailure("the typing row has no Allow button") }
    _ = AXReader.wait(1) { otherWindows(excluding: secondary.pid) > before }
    let prompts = max(0, otherWindows(excluding: secondary.pid) - before)
    guard let clipboard = AXReader.find("flash.welcome.clipboard", under: window, depth: swiftUIDeepDepth) else {
        throw UIFailure("no clipboard row")
    }
    let allowed = AXReader.texts(under: clipboard, depth: SettingsDriver.settingsSearchDepth).contains("Allowed")
    let read = secondary.timing.lines(prefix: "welcome clipboard").count
    guard !allowed || read == 0 else { throw UIFailure("the Allowed row read the clipboard \(read) times") }
    guard let next = AXReader.find("flash.welcome.next", under: window, depth: swiftUIDeepDepth), AXReader.press(next)
    else { throw UIFailure("Continue could not be pressed to reach Step 4") }
    guard AXReader.wait(3, { AXReader.find("flash.welcome.done", under: window, depth: swiftUIDeepDepth) != nil })
    else { throw UIFailure("Step 4 Open Flash button did not appear") }
    guard let done = AXReader.find("flash.welcome.done", under: window, depth: swiftUIDeepDepth), AXReader.press(done)
    else { throw UIFailure("Done could not be pressed") }
    guard AXReader.wait({ AXReader.window(pid: secondary.pid, identifier: "flash.welcome") == nil }) else {
        throw UIFailure("Done did not close the welcome window")
    }
    return "prompt_windows=\(prompts) clipboard_row=\(allowed ? "allowed" : "not_pressed") reads=\(read)"
}
