import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// Deep AX search depth for SwiftUI onboarding sheets.
private let onboardingSearchDepth = 32
/// Brief quiet wait past the 300 ms temporary-paste restore delay to prove no restore ran.
private let pastRestoreDelayUs: useconds_t = 600_000

func copyEntersHistory(_ state: RunState) throws -> String {
    let flash = state.current
    let doc = try openDocument(state, "copy.txt")
    defer { doc.close() }
    try doc.post("text") { try KeyPoster.text("flash-ui-test-copy-1") }
    guard doc.waitForText(2, { $0 == "flash-ui-test-copy-1" }) else { throw UIFailure("the copy text was not typed") }
    try copyAll(doc)
    guard AXReader.wait({ PasteboardGuard.string == "flash-ui-test-copy-1" }) else {
        throw UIFailure("⌘C did not copy")
    }
    try openClipboardScope(flash)
    guard AXReader.wait(2, { AXReader.topRowTitle(pid: flash.pid) == "flash-ui-test-copy-1" }) else {
        throw UIFailure("the top row is \(AXReader.topRowTitle(pid: flash.pid) ?? "none")")
    }
    try closeClipboardScope(flash)
    let clips = flash.timing.lines(prefix: "clip ").count
    PasteboardGuard.write("flash-ui-test-secret", extraTypes: ["org.nspasteboard.ConcealedType"])
    guard
        AXReader.wait(
            3,
            { flash.timing.lines(prefix: "clip ").dropFirst(clips).contains { $0.hasSuffix("skipped=concealed") } })
    else {
        throw UIFailure("no concealed skip line: \(Array(flash.timing.lines(prefix: "clip ").dropFirst(clips)))")
    }
    let afterConcealed = flash.timing.lines(prefix: "clip ").count
    PasteboardGuard.write("flash-ui-test-own", extraTypes: ["app.flashlauncher.flash.own"])
    guard
        AXReader.wait(
            3,
            { flash.timing.lines(prefix: "clip ").dropFirst(afterConcealed).contains { $0.hasSuffix("skipped=own") } })
    else {
        throw UIFailure("no own skip line: \(Array(flash.timing.lines(prefix: "clip ").dropFirst(clips)))")
    }
    try openClipboardScope(flash)
    let titles = try loadedRowTitles(flash, top: "flash-ui-test-copy-1")
    try closeClipboardScope(flash)
    guard !titles.contains("flash-ui-test-secret"), !titles.contains("flash-ui-test-own") else {
        throw UIFailure("a marked copy is in history")
    }
    let access = flash.timing.lines(prefix: "pasteboard access_before=").first.map(TimingLog.fields)
    return
        "pasteboard access_before=\(access?["access_before"] ?? "n/a") access_after=\(access?["access_after"] ?? "n/a")"
}

func ignoredApp(_ state: RunState) throws -> String {
    let flash = state.current
    let original = flash.configText
    try flash.writeConfig(
        withSetting(original, table: "clipboard", key: "ignored_apps", value: "[\"com.apple.TextEdit\"]"))
    defer { try? flash.writeConfig(original) }
    // Wait until config.toml is picked up by the core before opening TextEdit and copying.
    let doc = try openDocument(state, "ignored.txt")
    defer { doc.close() }
    try doc.post("text") { try KeyPoster.text("flash-ui-test-copy-2") }
    guard doc.waitForText(2, { $0 == "flash-ui-test-copy-2" }) else { throw UIFailure("the copy text was not typed") }
    let clips = flash.timing.lines(prefix: "clip ").count
    try copyAll(doc)
    guard
        AXReader.wait(
            3, { flash.timing.lines(prefix: "clip ").dropFirst(clips).contains { $0.hasSuffix("skipped=ignored") } })
    else { throw UIFailure("no skipped=ignored line") }
    try openClipboardScope(flash)
    let titles = try loadedRowTitles(flash, top: "flash-ui-test-copy-1")
    try closeClipboardScope(flash)
    guard !titles.contains("flash-ui-test-copy-2") else { throw UIFailure("the ignored copy is in history") }
    return ""
}

func clipPasteAndCopy(_ state: RunState) throws -> String {
    let flash = state.current
    let source = try openDocument(state, "source.txt")
    try source.post("text") { try KeyPoster.text("flash-ui-test-copy-3") }
    guard source.waitForText(2, { $0 == "flash-ui-test-copy-3" }) else { throw UIFailure("copy-3 was not typed") }
    let beforeCopy3 = flash.timing.lines(prefix: "clip ").count
    try copyAll(source)
    _ = flash.timing.waitForLine("clip ", after: beforeCopy3, seconds: 3)
    source.close()
    let beforeSentinel = flash.timing.lines(prefix: "clip ").count
    PasteboardGuard.write("flash-ui-test-sentinel-clip")
    _ = flash.timing.waitForLine("clip ", after: beforeSentinel, seconds: 3)
    let doc = try openDocument(state, "clip-paste.txt")
    defer { doc.close() }
    try openClipboardScope(flash)
    try typeText(flash, "copy 1")
    try waitForTopRow(flash, "flash-ui-test-copy-1")
    let front = NSRunningApplication(processIdentifier: doc.pid)?.localizedName ?? "?"
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    let clipList = [
        "Paste to \(front), ↵", "Copy, ⌘↵", "Paste to \(front) as Plain Text, ⌘⇧⌥V", "Pin, ⌘⇧P", "Delete, ⌘⌫",
        "Rename…, ⌘E", "Edit Content…", "Save as Snippet…", "Delete Entries…", "Show QR Code", "Add to Paste Stack",
    ]
    guard AXReader.wait({ AXReader.actionTexts(pid: flash.pid) == clipList }) else {
        throw UIFailure("the clip's list reads \(AXReader.actionTexts(pid: flash.pid)), expected \(clipList)")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait({ AXReader.queryIsFocused(pid: flash.pid) }) else {
        throw UIFailure("Esc did not close only the clip's action list")
    }
    let beforeEnter = PasteboardGuard.changeCount
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard doc.waitForText(2, { $0 == "flash-ui-test-copy-1" }) else {
        throw UIFailure("Enter did not paste the clip: \(doc.text)")
    }
    // Wait past the 300 ms temporary-paste restore window to confirm the clip stayed on the board.
    usleep(pastRestoreDelayUs)
    guard PasteboardGuard.string == "flash-ui-test-copy-1" else {
        throw UIFailure("the pasted clip is not left on the clipboard: \(PasteboardGuard.string ?? "nil")")
    }
    guard PasteboardGuard.changeCount == beforeEnter + 1 else {
        throw UIFailure("Enter moved the change count \(PasteboardGuard.changeCount - beforeEnter) times, expected 1")
    }
    try openClipboardScope(flash)
    try typeText(flash, "copy 3")
    try waitForTopRow(flash, "flash-ui-test-copy-3")
    let count = PasteboardGuard.changeCount
    try postToQuery(flash, "Cmd+Enter") { KeyPoster.command(kVK_Return) }
    guard AXReader.wait({ PasteboardGuard.string == "flash-ui-test-copy-3" }) else {
        throw UIFailure("⌘Enter did not copy the clip")
    }
    guard PasteboardGuard.changeCount != count else { throw UIFailure("the change count did not move") }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
    guard AXReader.wait(2, { AXReader.frontmostPID() == doc.pid }) else {
        throw UIFailure("TextEdit did not return to the front before plain paste")
    }
    guard doc.text == "flash-ui-test-copy-1" else { throw UIFailure("⌘Enter pasted: \(doc.text)") }
    try verifyPlainPaste(flash, doc: doc)
    return ""
}

private func verifyPlainPaste(_ flash: LaunchedFlash, doc: TextDocument) throws {
    let beforeHTML = flash.timing.lines(prefix: "clip ").count
    PasteboardGuard.writeHTML("flash-ui-test-rich-plain", html: "<b>flash-ui-test-rich-plain</b>")
    _ = flash.timing.waitForLine("clip ", after: beforeHTML, seconds: 3)
    try openClipboardScope(flash)
    // The rich clip was just copied so it is already row 0; avoid typing a redundant filter query
    // whose async result blocks would race with Cmd+Shift+Opt+V.
    try waitForTopRow(flash, "flash-ui-test-rich-plain")
    try postToQuery(flash, "Cmd+Shift+Opt+V") {
        KeyPoster.combo(
            kVK_ANSI_V,
            modifiers: [
                (kVK_Command, .maskCommand), (kVK_Shift, .maskShift), (kVK_Option, .maskAlternate),
            ])
    }
    guard doc.waitForText(2, { $0.contains("flash-ui-test-rich-plain") }) else {
        throw UIFailure("⌘⇧⌥V did not paste the plain text: \(doc.text)")
    }
    let types = NSPasteboard.general.types ?? []
    guard types.contains(.string), !types.contains(.html), !types.contains(.rtf) else {
        throw UIFailure("⌘⇧⌥V left rich types on the pasteboard: \(types.map(\.rawValue))")
    }
}

func clipPinAndKindFilter(_ state: RunState) throws -> String {
    let flash = state.current
    let beforeOlder = flash.timing.lines(prefix: "clip ").count
    PasteboardGuard.write("flash-ui-pin-older")
    _ = flash.timing.waitForLine("clip ", after: beforeOlder, seconds: 3)
    let beforeNewer = flash.timing.lines(prefix: "clip ").count
    PasteboardGuard.write("flash-ui-pin-newer")
    _ = flash.timing.waitForLine("clip ", after: beforeNewer, seconds: 3)
    guard let png = PasteboardGuard.image(sidePixels: 8, png: true) else {
        throw UIFailure("could not build a test PNG image")
    }
    let beforeImage = flash.timing.lines(prefix: "clip ").count
    PasteboardGuard.writePNG(png)
    _ = flash.timing.waitForLine("clip ", after: beforeImage, seconds: 3)
    try openClipboardScope(flash)
    try typeText(flash, "pin older")
    try waitForTopRow(flash, "flash-ui-pin-older")
    try postToQuery(flash, "Cmd+Shift+P") { KeyPoster.command(kVK_ANSI_P, shift: true) }
    try closeClipboardScope(flash)
    try openClipboardScope(flash)
    guard
        AXReader.wait(
            3,
            {
                AXReader.topRowTitle(pid: flash.pid) == "flash-ui-pin-older"
                    && (AXReader.panel(pid: flash.pid).map { AXReader.texts(under: $0) } ?? []).contains("Pinned")
            })
    else {
        throw UIFailure("pinned clip did not lead under Pinned: \(AXReader.rowTitles(pid: flash.pid).prefix(4))")
    }
    try postToQuery(flash, "Cmd+P") { KeyPoster.command(kVK_ANSI_P) }
    // Menu order: All Types (0), Text (1), Images (2), Files (3).
    // NSPopUpButton runs a modal menu tracking loop, so post arrows and Enter directly.
    usleep(150_000)
    guard AXReader.panel(pid: flash.pid) != nil else {
        throw UIFailure("panel closed before selecting Images in kind filter")
    }
    KeyPoster.down()
    KeyPoster.down()
    KeyPoster.enter()
    guard
        AXReader.wait(
            3,
            {
                let titles = AXReader.rowTitles(pid: flash.pid)
                return !titles.isEmpty && !titles.contains("flash-ui-pin-older")
                    && !titles.contains("flash-ui-pin-newer")
            })
    else {
        throw UIFailure("Images filter did not narrow the clipboard list: \(AXReader.rowTitles(pid: flash.pid))")
    }
    try closeClipboardScope(flash)
    try openClipboardScope(flash)
    guard AXReader.wait(3, { AXReader.topRowTitle(pid: flash.pid) == "flash-ui-pin-older" }) else {
        throw UIFailure("re-entering clipboard scope did not reset the kind filter")
    }
    // Unpin so later steps see an unpinned history.
    try postToQuery(flash, "Cmd+Shift+P") { KeyPoster.command(kVK_ANSI_P, shift: true) }
    try closeClipboardScope(flash)
    return ""
}

func onboardingSheet(_ state: RunState) throws -> String {
    let secondary = try launchSecondFlash(
        state, "onboarding", combo: "ctrl+alt+shift+cmd+F15", extra: ["--access-override", "denied"])
    defer { stopSecondFlash(state, secondary) }
    let settingsBefore = Set(RunningProcess.pids(ofExecutable: systemSettingsExecutable))
    defer { quitNewSystemSettings(before: settingsBefore) }
    let editor = try secondFlashSettings(secondary, key: kVK_F15)
    _ = try editor.add(name: "Helper", keyword: "hhsn", text: "flash-ui-test-helper")
    guard AXReader.wait(3, { secondary.timing.lines(prefix: "onboarding shown").count == 1 }) else {
        throw UIFailure("no sheet after the first expandable save")
    }
    var attached: AXUIElement?
    guard
        AXReader.wait(
            3,
            {
                guard let focused = AXReader.focusedWindow(ofPID: secondary.pid),
                    AXReader.string(focused, kAXRoleAttribute) == kAXSheetRole,
                    AXReader.identifier(focused) == "flash.onboarding.sheet",
                    let parent = AXReader.attribute(focused, kAXParentAttribute),
                    CFGetTypeID(parent) == AXUIElementGetTypeID(),
                    AXReader.identifier(parent as! AXUIElement) == "flash.settings"
                else { return false }
                attached = focused
                return true
            }), let attached
    else {
        let dump = AXReader.windows(pid: secondary.pid).map { AXReader.axTree(under: $0) }.joined(separator: " || ")
        throw UIFailure("the save showed no key sheet on the settings window: \(dump)")
    }
    guard let notNow = AXReader.find("flash.onboarding.notnow", under: attached, depth: onboardingSearchDepth),
        AXReader.press(notNow)
    else { throw UIFailure("the sheet's Not now could not be pressed: \(AXReader.axTree(under: attached))") }
    guard
        AXReader.wait(
            3,
            {
                AXReader.find("flash.onboarding.notnow", pid: secondary.pid, depth: onboardingSearchDepth) == nil
                    && AXReader.focusedWindow(ofPID: secondary.pid).flatMap { AXReader.identifier($0) }
                        == "flash.settings"
            })
    else { throw UIFailure("Not now left the sheet open") }
    try editor.close()
    KeyPoster.hyper(kVK_F15)
    guard AXReader.wait({ AXReader.queryIsFocused(pid: secondary.pid) }) else {
        throw UIFailure("no secondary panel")
    }
    try typeText(secondary, "hhsn")
    try waitForTopRow(secondary, "Helper")
    try postToQuery(secondary, "Enter") { KeyPoster.enter() }
    var sheet: AXUIElement?
    guard
        AXReader.wait(
            3,
            {
                sheet = AXReader.focusedWindow(ofPID: secondary.pid)
                return sheet.flatMap { AXReader.identifier($0) } == "flash.onboarding"
            }), let sheet
    else { throw UIFailure("the paste pick showed no key sheet window") }
    let windowsBefore = otherWindows(excluding: secondary.pid)
    guard let open = AXReader.find("flash.onboarding.open", under: sheet, depth: onboardingSearchDepth),
        AXReader.press(open)
    else { throw UIFailure("Open System Settings could not be pressed") }
    _ = AXReader.wait(1) { otherWindows(excluding: secondary.pid) > windowsBefore }
    let promptWindows = otherWindows(excluding: secondary.pid) - windowsBefore
    guard AXReader.frontmostPID().flatMap({ RunningProcess.bundleID(of: $0) }) != "com.apple.systempreferences" else {
        throw UIFailure("the first press opened System Settings")
    }
    guard AXReader.press(open) else { throw UIFailure("the second press failed") }
    guard waitFrontmost(bundleID: "com.apple.systempreferences", seconds: 5) else {
        throw UIFailure("System Settings did not come to the front within 5 s")
    }
    let settingsPID = AXReader.frontmostPID() ?? 0
    let title = AXReader.focusedWindow(ofPID: settingsPID).flatMap { AXReader.string($0, kAXTitleAttribute) } ?? "?"
    return "prompt_windows=\(max(0, promptWindows)) pane_title=\(title.replacingOccurrences(of: " ", with: "_"))"
}
