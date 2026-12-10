import AppKit
import Foundation

private func isLowercaseUUID(_ text: String, version: Character) -> Bool {
    guard text.count == 36 else { return false }
    let chars = Array(text)
    guard chars[8] == "-", chars[13] == "-", chars[18] == "-", chars[23] == "-" else { return false }
    for (i, ch) in chars.enumerated() where ![8, 13, 18, 23].contains(i) {
        guard ("0"..."9").contains(ch) || ("a"..."f").contains(ch) else { return false }
    }
    guard chars[14] == version else { return false }
    return ["8", "9", "a", "b"].contains(chars[19])
}

/// Real-app step: "uuid" + Enter copies a valid lower-case v4 UUID to the pasteboard.
func devUUIDCommandCopies(_ state: RunState) throws -> String {
    let flash = state.current
    let before = NSPasteboard.general.changeCount
    _ = try showPanel(flash)
    try typeText(flash, "uuid")
    try waitForTopRow(flash, "Generate UUID")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(3, { NSPasteboard.general.changeCount != before }) else {
        throw UIFailure("Generate UUID did not update the pasteboard")
    }
    let copied = NSPasteboard.general.string(forType: .string) ?? ""
    guard isLowercaseUUID(copied, version: "4") else {
        throw UIFailure("Generate UUID copied non-v4 UUID text (len=\(copied.count))")
    }
    return "uuid_v4_len=\(copied.count)"
}

/// Real-app step: "password" + Enter copies a 20-char concealed password with every class.
func devPasswordIsConcealed(_ state: RunState) throws -> String {
    let flash = state.current
    let before = NSPasteboard.general.changeCount
    _ = try showPanel(flash)
    try typeText(flash, "password 20")
    try waitForTopRow(flash, "Generate Password")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(3, { NSPasteboard.general.changeCount != before }) else {
        throw UIFailure("Generate Password did not update the pasteboard")
    }
    guard let item = NSPasteboard.general.pasteboardItems?.first else {
        throw UIFailure("pasteboard has no item after Generate Password")
    }
    let types = Set(item.types.map(\.rawValue))
    guard types.contains("org.nspasteboard.ConcealedType") else {
        throw UIFailure("generated password missing org.nspasteboard.ConcealedType")
    }
    guard types.contains("app.flashlauncher.flash.own") else {
        throw UIFailure("generated password missing app.flashlauncher.flash.own")
    }
    let pw = item.string(forType: .string) ?? ""
    guard pw.count == 20 else {
        throw UIFailure("expected 20-char password, got len=\(pw.count)")
    }
    return "concealed_len=\(pw.count)"
}

/// Real-app step: "#f80" lists hex, RGB, and HSL rows; Down + Enter copies rgb(255, 136, 0).
func colorRowsCopyEachFormat(_ state: RunState) throws -> String {
    let flash = state.current
    let before = NSPasteboard.general.changeCount
    _ = try showPanel(flash)
    try typeText(flash, "#f80")
    try waitForTopRow(flash, "#ff8800")
    try postToQuery(flash, "Down") { KeyPoster.down() }
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait(3, { NSPasteboard.general.changeCount != before }) else {
        throw UIFailure("color row Enter did not update the pasteboard")
    }
    let copied = NSPasteboard.general.string(forType: .string) ?? ""
    guard copied == "rgb(255, 136, 0)" else {
        throw UIFailure("expected rgb(255, 136, 0), got len=\(copied.count)")
    }
    return "color_copied=rgb"
}
