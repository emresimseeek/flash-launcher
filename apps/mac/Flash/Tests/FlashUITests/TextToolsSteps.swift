import AppKit
import Carbon.HIToolbox
import Foundation

/// Real-app UI step covering the Search Snippets / Search Quicklinks scopes, Settings > Import &
/// Export page, and the lazy QR code overlay from Clipboard History.
func textToolsScopesAndQR(_ state: RunState) throws -> String {
    let flash = state.current

    // 1. Settings > Import & Export page renders its core controls.
    let window = try openSettings(flash)
    try showSettingsPage("import-export", in: window)
    guard AXReader.find("flash.settings.import.file", under: window, depth: AXReader.windowSearchDepth) != nil,
        AXReader.find("flash.settings.export.backup", under: window, depth: AXReader.windowSearchDepth) != nil,
        AXReader.find("flash.settings.restore.backup", under: window, depth: AXReader.windowSearchDepth) != nil
    else {
        throw UIFailure("Import & Export page is missing expected controls")
    }
    NSRunningApplication(processIdentifier: flash.pid)?.activate()
    _ = AXReader.wait(2, { AXReader.frontmostPID() == flash.pid })
    try closeSettings(flash)

    // 2. Search Snippets scope opens from root.
    _ = try showPanel(flash)
    try typeText(flash, "search snippets")
    try waitForTopRow(flash, "Search Snippets")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait({ AXReader.panel(pid: flash.pid) != nil }) else {
        throw UIFailure("panel closed instead of entering Search Snippets scope")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })

    // 3. Search Quicklinks scope opens from root.
    _ = try showPanel(flash)
    try typeText(flash, "search quicklinks")
    try waitForTopRow(flash, "Search Quicklinks")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait({ AXReader.panel(pid: flash.pid) != nil }) else {
        throw UIFailure("panel closed instead of entering Search Quicklinks scope")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })

    // 4. Copy a text clip, open Clipboard History -> ⌘K -> Show QR Code -> Copy Image PNG.
    let qrPayload = "https://flash.example/ui-qr-\(UInt32.random(in: 100_000...999_999))"
    PasteboardGuard.write(qrPayload)
    try openClipboardScope(flash)
    guard AXReader.wait(3, { AXReader.topRowTitle(pid: flash.pid)?.contains("flash.example/ui-qr") == true }) else {
        throw UIFailure("clipboard history did not show the copied QR payload")
    }
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait(2, { AXReader.find("flash.actions", pid: flash.pid) != nil }) else {
        throw UIFailure("actions panel did not open in clipboard history")
    }
    try postToFlashWindow(flash, "qr") { try KeyPoster.text("qr") }
    try postToFlashWindow(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(3, { AXReader.find("flash.qr.image", pid: flash.pid) != nil }) else {
        throw UIFailure("QR code overlay did not appear")
    }
    guard let copyBtn = AXReader.find("flash.qr.copyImage", pid: flash.pid), AXReader.press(copyBtn) else {
        throw UIFailure("QR Copy Image button could not be pressed")
    }
    guard AXReader.wait(3, { NSPasteboard.general.data(forType: .png) != nil }) else {
        throw UIFailure("QR Copy Image did not write PNG data to the pasteboard")
    }
    _ = AXReader.wait({ AXReader.panel(pid: flash.pid) == nil })
    return "qr_png_bytes=\(NSPasteboard.general.data(forType: .png)?.count ?? 0)"
}
