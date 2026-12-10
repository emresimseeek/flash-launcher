import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// Drives the Snippets page of a Flash's settings window through AX and typed keys. The test target
/// links neither FlashKit nor FlashCore, so snippets are seeded the way a user adds them. Fields are
/// focused through AX and typed into: whether setting an AX value commits a SwiftUI binding is not
/// documented, and typing also proves nothing expands inside Flash.
struct SettingsDriver {
    /// SwiftUI settings pages nest deep inside ScrollView/Form/Group boxes.
    static let settingsSearchDepth = 24
    /// Retries typing once if asynchronous focus landed after the first key.
    static let typeAttempts = 2
    /// Deadlines for element lookup, focus, value echo, and save completion.
    static let elementWaitSeconds: Double = 3
    static let focusWaitSeconds: Double = 1
    static let valueWaitSeconds: Double = 2
    static let saveWaitSeconds: Double = 5
    /// Identifier of the "Expand snippets as you type" switch.
    static let expandToggleID = "flash.snippets.expand"

    let flash: LaunchedFlash
    let window: AXUIElement

    init(flash: LaunchedFlash, window: AXUIElement) {
        self.flash = flash
        self.window = window
    }

    static func open(_ flash: LaunchedFlash) throws -> SettingsDriver {
        let window = try openSettings(flash)
        try showSettingsPage("snippets", in: window)
        return SettingsDriver(flash: flash, window: window)
    }

    func element(_ identifier: String) throws -> AXUIElement {
        var found: AXUIElement?
        guard
            AXReader.wait(
                Self.elementWaitSeconds,
                {
                    found = AXReader.find(identifier, under: window, depth: Self.settingsSearchDepth)
                    return found != nil
                }), let found
        else { throw UIFailure("the settings window has no \(identifier)") }
        return found
    }

    func press(_ identifier: String) throws {
        let target = try element(identifier)
        if AXReader.press(target) { return }
        _ = AXUIElementPerformAction(target, "AXScrollToVisible" as CFString)
        usleep(100_000)
        if AXReader.press(target) { return }
        if let fresh = AXReader.find(identifier, under: window, depth: Self.settingsSearchDepth),
            AXReader.press(fresh)
        {
            return
        }
        let role = AXReader.string(target, kAXRoleAttribute) ?? "nil"
        throw UIFailure("\(identifier) could not be pressed (role=\(role))")
    }

    /// Focuses a field, selects what it holds and types `text`; a line break is Return. The value
    /// is read back, and typed once more when a focus that landed late lost the first keys.
    func type(_ text: String, into identifier: String) throws {
        for attempt in 0..<Self.typeAttempts {
            let field = try element(identifier)
            _ = AXUIElementPerformAction(field, "AXScrollToVisible" as CFString)
            guard AXReader.focus(field) else { throw UIFailure("\(identifier) could not be focused") }
            guard AXReader.wait({ AXReader.frontmostPID() == flash.pid }) else {
                throw UIFailure("Flash is not in front; not typing into \(identifier)")
            }
            // The focus moves asynchronously; typing before it lands would fill another field.
            _ = AXReader.wait(Self.focusWaitSeconds) {
                AXReader.focusedElement(ofPID: flash.pid).map {
                    CFEqual($0, field) || AXReader.identifier($0) == identifier
                } == true
            }
            try clearFocusedField(in: flash)
            let lines = text.split(separator: "\n", omittingEmptySubsequences: false)
            for (index, line) in lines.enumerated() {
                if index > 0 { try postToFlashWindow(flash, "Return") { KeyPoster.enter() } }
                try postToFlashWindow(flash, "text") { try KeyPoster.textWithAccents(String(line)) }
            }
            let landed = AXReader.wait(Self.valueWaitSeconds) { value(identifier) == text }
            if landed || attempt == Self.typeAttempts - 1 { return }
        }
    }

    /// A field's value, read through AX.
    func value(_ identifier: String) -> String? {
        AXReader.find(identifier, under: window, depth: Self.settingsSearchDepth).flatMap {
            AXReader.string($0, kAXValueAttribute)
        }
    }

    /// The texts under the snippet table.
    var tableTexts: [String] {
        guard let table = AXReader.find("flash.snippets.table", under: window, depth: Self.settingsSearchDepth)
        else {
            return []
        }
        return AXReader.texts(under: table, depth: AXReader.axSearchDepth)
    }

    /// Adds one snippet; returns the refusal shown under the Keyword field, or nil once the table
    /// lists the keyword.
    @discardableResult
    func add(name: String, keyword: String, text: String) throws -> String? {
        try press("flash.snippets.add")
        try type(name, into: "flash.snippets.name")
        try type(keyword, into: "flash.snippets.keyword")
        try type(text, into: "flash.snippets.text")
        // Wait until the text field's AX value matches before pressing Save.
        _ = AXReader.wait(Self.valueWaitSeconds) { value("flash.snippets.text") == text }
        try press("flash.snippets.save")
        var refusal: String?
        let done = AXReader.wait(Self.saveWaitSeconds) {
            if tableTexts.contains(keyword) { return true }
            refusal = AXReader.find("flash.snippets.keyword.error", under: window, depth: Self.settingsSearchDepth)
                .flatMap {
                    AXReader.texts(under: $0, depth: AXReader.rowSearchDepth).first
                        ?? AXReader.string($0, kAXValueAttribute)
                }
            return refusal?.isEmpty == false
        }
        guard done else { throw UIFailure("saving \(keyword) neither listed it nor showed a refusal") }
        return tableTexts.contains(keyword) ? nil : refusal
    }

    /// Closes through the Done button (borderless Stitch Settings) or window close button:
    /// it needs no key, so it works also when another app took the front meanwhile.
    func close() throws {
        if let done = AXReader.find("flash.settings.done", under: window, depth: Self.settingsSearchDepth) {
            _ = AXReader.press(done)
        } else {
            _ = FlashUITests.press(window, kAXCloseButtonAttribute)
        }
        guard AXReader.wait({ AXReader.window(pid: flash.pid, identifier: "flash.settings") == nil }) else {
            throw UIFailure("the settings window did not close")
        }
    }
}
