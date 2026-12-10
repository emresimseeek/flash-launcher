import AppKit
import Carbon.HIToolbox
import FlashCore
import Testing

@testable import FlashKit

@Suite struct ComboTests {
    @Test func comboParsesDefaultLauncherHotkey() throws {
        let combo = try Combo.fromSettingFragment("\"alt+Space\"")
        #expect(combo.key == .key(0x31))
        #expect(combo.carbonModifiers == UInt32(optionKey))
        #expect(combo.display == "Option+Space")
    }

    @Test func comboMapsModifiersToCarbonMasks() throws {
        #expect(try Combo(parsing: "ctrl+KeyK").carbonModifiers == UInt32(controlKey))
        #expect(try Combo(parsing: "alt+KeyK").carbonModifiers == UInt32(optionKey))
        #expect(try Combo(parsing: "shift+KeyK").carbonModifiers == UInt32(shiftKey))
        #expect(try Combo(parsing: "cmd+KeyK").carbonModifiers == UInt32(cmdKey))
        let all = try Combo(parsing: "ctrl+alt+shift+cmd+F19")
        #expect(all.carbonModifiers == UInt32(controlKey | optionKey | shiftKey | cmdKey))
        #expect(all.display == "Control+Option+Shift+Command+F19")
    }

    /// Every code of `core/flash-core/src/hotkey.rs` (`NAMED`, letters, digits, numpad digits,
    /// F1-F24) maps to a key or is unsupported, and only F21-F24 and Insert are unsupported.
    @Test func comboCoversEveryCoreCode() throws {
        let named = [
            "Space", "Enter", "Tab", "Escape", "Backspace", "Delete", "Insert", "Home", "End", "PageUp", "PageDown",
            "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Minus", "Equal", "BracketLeft", "BracketRight",
            "Backslash", "Semicolon", "Quote", "Backquote", "Comma", "Period", "Slash", "IntlBackslash", "NumpadAdd",
            "NumpadSubtract", "NumpadMultiply", "NumpadDivide", "NumpadDecimal", "NumpadEnter",
        ]
        let letters = (UInt8(ascii: "A")...UInt8(ascii: "Z")).map { "Key" + String(UnicodeScalar($0)) }
        let digits = (0...9).map { "Digit\($0)" }
        let numpad = (0...9).map { "Numpad\($0)" }
        let functions = (1...24).map { "F\($0)" }
        var unsupported: [String] = []
        var keys = Set<UInt32>()
        for code in named + letters + digits + numpad + functions {
            let mapped = try #require(KeyCodes.macKey(for: code), "\(code) has no mapping")
            switch mapped {
            case .unsupported: unsupported.append(code)
            case .key(let value): keys.insert(value)
            }
        }
        #expect(Set(unsupported) == ["F21", "F22", "F23", "F24", "Insert"])
        // Distinct codes map to distinct keys.
        #expect(keys.count == named.count + letters.count + digits.count + numpad.count + functions.count - 5)
    }

    @Test func keyCodesMatchSDKHeader() {
        let pinned: [(String, UInt32)] = [
            ("KeyA", 0x00), ("KeyS", 0x01), ("KeyF", 0x03), ("KeyK", 0x28), ("Enter", 0x24), ("Space", 0x31),
            ("Backspace", 0x33), ("Escape", 0x35), ("IntlBackslash", 0x0A), ("F13", 0x69), ("F20", 0x5A),
            ("ArrowDown", 0x7D), ("ArrowUp", 0x7E),
        ]
        for (code, value) in pinned {
            #expect(KeyCodes.macKey(for: code) == .key(value), "\(code)")
        }
        // The Option key itself (kVK_Option) is what the real-app tests post.
        #expect(kVK_Option == 0x3A)
    }

    @Test func comboRejectsMalformedText() {
        #expect(throws: ComboError.unknownCode) { try Combo(parsing: "alt+") }
        #expect(throws: ComboError.empty) { try Combo(parsing: "") }
        #expect(throws: ComboError.unknownModifier) { try Combo(parsing: "option+Space") }
        #expect(throws: ComboError.whitespace) { try Combo(parsing: "alt + Space") }
        #expect(throws: ComboError.unknownCode) { try Combo(parsing: "alt+space") }
        #expect(throws: ComboError.repeatedModifier) { try Combo(parsing: "alt+alt+Space") }
    }

    @Test func settingFragmentIsUnquoted() throws {
        #expect(try Combo.unquoteBasicString("\"alt+Space\"") == "alt+Space")
        #expect(try Combo.unquoteBasicString(" \"a\\\"b\\\\c\" ") == "a\"b\\c")
        #expect(throws: ComboError.notAString) { try Combo.fromSettingFragment("42") }
        #expect(throws: ComboError.notAString) { try Combo.fromSettingFragment("[\"alt+Space\"]") }
        #expect(throws: ComboError.whitespace) { try Combo.fromSettingFragment("\"alt\\nSpace\"") }
        #expect(throws: ComboError.notAString) { try Combo.fromSettingFragment("\"alt\\qSpace\"") }
        #expect(throws: ComboError.notAString) { try Combo.fromSettingFragment("\"unterminated") }
    }
}

/// The only tests that touch real Carbon. They use a rare combo, never Option+Space, so they do not
/// depend on an installed Flash or any other app; a combo exists once per process, hence serialized.
@MainActor
@Suite(.serialized) struct CarbonHotKeyTests {
    private let keyCode = UInt32(kVK_F19)
    private let modifiers = UInt32(controlKey | optionKey | shiftKey | cmdKey)

    @Test func carbonRegistersAndUnregistersARareCombo() throws {
        let registrar = CarbonRegistrar()
        defer { registrar.removeHandler() }
        let result = registrar.register(keyCode: keyCode, modifiers: modifiers, options: UInt32(kEventHotKeyExclusive))
        #expect(
            result.status != OSStatus(eventHotKeyExistsErr),
            "ctrl+alt+shift+cmd+F19 is held by another process on this Mac")
        #expect(result.status == noErr)
        let token = try #require(result.token)
        #expect(registrar.unregister(token) == noErr)
    }

    @Test func registeringTheSameComboTwiceIsAnError() throws {
        let registrar = CarbonRegistrar()
        defer { registrar.removeHandler() }
        let first = registrar.register(keyCode: keyCode, modifiers: modifiers, options: UInt32(kEventHotKeyExclusive))
        #expect(
            first.status != OSStatus(eventHotKeyExistsErr),
            "ctrl+alt+shift+cmd+F19 is held by another process on this Mac")
        let token = try #require(first.token)
        defer { registrar.unregister(token) }
        let second = registrar.register(keyCode: keyCode, modifiers: modifiers, options: UInt32(kEventHotKeyExclusive))
        #expect(second.status == OSStatus(eventHotKeyExistsErr))
    }
}

@MainActor
@Suite struct HotKeyCenterTests {
    private func center(_ registrar: FakeRegistrar, notifications: NotificationCenter = NotificationCenter())
        -> HotKeyCenter
    {
        HotKeyCenter(
            registrar: registrar, option: .exclusive, log: RecordingLogSink(), notificationCenter: notifications
        ) { _ in
        }
    }

    @Test func defaultComboIsRegisteredExclusively() {
        let registrar = FakeRegistrar()
        let hotkeys = center(registrar)
        hotkeys.apply(settingFragment: "\"\(defaultLauncherCombo)\"")
        #expect(
            registrar.registrations == [
                .init(
                    isRegistration: true, keyCode: UInt32(kVK_Space), modifiers: UInt32(optionKey),
                    options: UInt32(kEventHotKeyExclusive))
            ])
        #expect(hotkeys.state.message == nil)
    }

    @Test func existsErrorShowsTheConflictMessage() {
        let registrar = FakeRegistrar()
        registrar.scripted = [OSStatus(eventHotKeyExistsErr)]
        let hotkeys = center(registrar)
        hotkeys.apply(settingFragment: "\"alt+Space\"")
        #expect(hotkeys.state.message == "Option+Space is used by another app. Choose another shortcut.")
        // No fallback combo, no second registration.
        #expect(registrar.registrations.count == 1)
        #expect(hotkeys.registered == nil)
    }

    @Test func hotkeyReRegistersOnSettingChange() async throws {
        let scratch = Scratch("hotkey-setting")
        let box = SessionBox()
        let core = try realCore(scratch, box: box)
        let registrar = FakeRegistrar()
        let hotkeys = center(registrar)
        hotkeys.apply(settingFragment: try core.setting("commands.launcher_hotkey"))
        try core.setSetting("commands.launcher_hotkey", "\"ctrl+KeyK\"")
        hotkeys.apply(settingFragment: try core.setting("commands.launcher_hotkey"))
        #expect(registrar.unregistrations.map(\.keyCode) == [UInt32(kVK_Space)])
        #expect(registrar.registrations.last?.keyCode == UInt32(kVK_ANSI_K))
        #expect(registrar.registrations.last?.modifiers == UInt32(controlKey))
        #expect(hotkeys.registered?.text == "ctrl+KeyK")
    }

    @Test func failedReRegistrationKeepsTheOldHotkey() {
        let registrar = FakeRegistrar()
        let hotkeys = center(registrar)
        hotkeys.apply(settingFragment: "\"alt+Space\"")
        registrar.scripted = [-50]
        hotkeys.apply(settingFragment: "\"ctrl+KeyK\"")
        #expect(registrar.registrations.map(\.keyCode) == [UInt32(kVK_Space), UInt32(kVK_ANSI_K), UInt32(kVK_Space)])
        #expect(hotkeys.registered?.text == "alt+Space")
        #expect(hotkeys.state.message == "Control+K could not be registered (error -50)")
    }

    @Test func wakeReRegistersTheHotkey() async {
        let registrar = FakeRegistrar()
        let notifications = NotificationCenter()
        let hotkeys = center(registrar, notifications: notifications)
        hotkeys.apply(settingFragment: "\"alt+Space\"")
        notifications.post(name: NSWorkspace.didWakeNotification, object: nil)
        #expect(await eventually { registrar.unregistrations.count == 1 })
        #expect(registrar.registrations.count == 2)
        notifications.post(name: NSWorkspace.sessionDidBecomeActiveNotification, object: nil)
        #expect(await eventually { registrar.unregistrations.count == 2 })
        #expect(registrar.registrations.count == 3)
        #expect(hotkeys.registered?.text == "alt+Space")
        hotkeys.stop()
    }

    @Test func wakeKeepsTheConflictMessageOfAFailedChange() async {
        let registrar = FakeRegistrar()
        let notifications = NotificationCenter()
        let hotkeys = center(registrar, notifications: notifications)
        hotkeys.apply(settingFragment: "\"alt+Space\"")
        registrar.scripted = [OSStatus(eventHotKeyExistsErr)]
        hotkeys.apply(settingFragment: "\"ctrl+KeyK\"")
        let message = "Control+K is used by another app. Choose another shortcut."
        #expect(hotkeys.state.message == message)
        notifications.post(name: NSWorkspace.didWakeNotification, object: nil)
        #expect(await eventually { registrar.unregistrations.count == 2 })
        // The old combo is registered again, and the message about the wanted one stays.
        #expect(hotkeys.registered?.text == "alt+Space")
        #expect(hotkeys.state.message == message)
        hotkeys.stop()
    }

    @Test func wakeKeepsTheMessageOfAnUnsupportedOrInvalidChange() async {
        for fragment in ["\"alt+F22\"", "\"alt+Nope\""] {
            let registrar = FakeRegistrar()
            let notifications = NotificationCenter()
            let hotkeys = center(registrar, notifications: notifications)
            hotkeys.apply(settingFragment: "\"alt+Space\"")
            hotkeys.apply(settingFragment: fragment)
            let message = hotkeys.state.message
            #expect(message != nil)
            notifications.post(name: NSWorkspace.didWakeNotification, object: nil)
            #expect(await eventually { registrar.unregistrations.count == 1 })
            #expect(hotkeys.registered?.text == "alt+Space")
            // config.toml still names the combo, so its message stays.
            #expect(hotkeys.state.message == message, "\(fragment)")
            hotkeys.stop()
        }
    }

    @Test func unsupportedAndUnparsableCombosSayWhy() {
        let registrar = FakeRegistrar()
        let hotkeys = center(registrar)
        hotkeys.apply(settingFragment: "\"alt+F22\"")
        #expect(hotkeys.state.message == "alt+F22 is not supported on Mac")
        hotkeys.apply(settingFragment: "\"alt+Nope\"")
        #expect(hotkeys.state.message == "alt+Nope is not supported on Mac")
        #expect(registrar.registrations.isEmpty)
    }
}

/// The known-apps check: Carbon cannot say when another app holds the launcher combo without
/// claiming it, so Flash names the apps known to use it by default.
@Suite struct KnownHolderTests {
    private let alfred = [(id: "com.runningwithcrayons.Alfred", name: "Alfred 5")]

    @Test func everyTableComboParsesAndHasAMacKey() throws {
        #expect(!KnownHotkeyHolders.table.isEmpty)
        for holder in KnownHotkeyHolders.table {
            #expect(!holder.combos.isEmpty)
            for text in holder.combos {
                let combo = try Combo(parsing: text)
                #expect(combo.key != .unsupported)
            }
        }
    }

    @Test func tableStartsWithGeminiAndAlfred() {
        #expect(KnownHotkeyHolders.table.map(\.entry) == ["gemini", "alfred", "rectangle"])
        #expect(KnownHotkeyHolders.table.map(\.namePrefix) == ["Gemini", "Alfred", "Rectangle"])
    }

    @Test func rectangleDefaultsAreKnown() throws {
        let rectangle = [(id: "com.knollsoft.Rectangle", name: "Rectangle")]
        let note = KnownHotkeyHolders.note(for: try Combo(parsing: "ctrl+alt+ArrowLeft"), installed: rectangle)
        #expect(note?.text.contains("Rectangle") == true)
        // A different app named "Rectangle" without com.knollsoft. does not match.
        let other = [(id: "com.example.Rectangle", name: "Rectangle")]
        #expect(KnownHotkeyHolders.note(for: try Combo(parsing: "ctrl+alt+ArrowLeft"), installed: other) == nil)
    }

    @Test func installedHolderOfTheComboGetsTheNote() throws {
        let note = KnownHotkeyHolders.note(for: try Combo(parsing: "alt+Space"), installed: alfred)
        #expect(note?.text == "Alfred 5 also uses Option+Space. Choose another shortcut in one of them.")
    }

    @Test func knownAppNoteIgnoresOtherCombos() throws {
        #expect(KnownHotkeyHolders.note(for: try Combo(parsing: "ctrl+alt+Space"), installed: alfred) == nil)
        #expect(KnownHotkeyHolders.note(for: try Combo(parsing: "alt+Space"), installed: []) == nil)
        // Gemini's full-chat default, but only Alfred is installed.
        #expect(KnownHotkeyHolders.note(for: try Combo(parsing: "alt+shift+Space"), installed: alfred) == nil)
    }

    @Test func modifierOrderDoesNotMatter() throws {
        let gemini = [(id: "com.google.GeminiMacOS", name: "Gemini")]
        let note = KnownHotkeyHolders.note(for: try Combo(parsing: "shift+alt+Space"), installed: gemini)
        #expect(note?.text == "Gemini also uses Option+Shift+Space. Choose another shortcut in one of them.")
    }

    @Test func bothInstalledNamesTheFirstInTableOrder() throws {
        let both = [
            (id: "com.runningwithcrayons.Alfred", name: "Alfred 5"), (id: "com.google.GeminiMacOS", name: "Gemini"),
        ]
        let note = KnownHotkeyHolders.note(for: try Combo(parsing: "alt+Space"), installed: both)
        #expect(note?.text == "Gemini also uses Option+Space. Choose another shortcut in one of them.")
    }

    @Test func installedKeysAreMatchedWithoutCase() throws {
        let table = [
            KnownHotkeyHolder(
                entry: "holder", bundlePrefixes: ["Com.Example.Holder"], namePrefix: "Zz", combos: ["alt+Space"])
        ]
        let note = KnownHotkeyHolders.note(
            for: try Combo(parsing: "alt+Space"), installed: [(id: "com.example.holder", name: "Holder")], table: table)
        #expect(note?.text == "Holder also uses Option+Space. Choose another shortcut in one of them.")
    }

    @Test func knownAppNoteMatchesByNameWhenTheIdIsUnknown() throws {
        // An Alfred with another bundle id is still Alfred by name.
        let renamed = [(id: "com.example.alfred-beta", name: "Alfred Beta")]
        #expect(KnownHotkeyHolders.note(for: try Combo(parsing: "alt+Space"), installed: renamed) != nil)
        // Gemini needs a Google id too: a "Gemini" from someone else is not Google's app.
        let otherGemini = [(id: "com.example.gemini", name: "Gemini Notes")]
        #expect(KnownHotkeyHolders.note(for: try Combo(parsing: "alt+Space"), installed: otherGemini) == nil)
        let googleGemini = [(id: "com.google.Gemini2", name: "Gemini")]
        #expect(KnownHotkeyHolders.note(for: try Combo(parsing: "alt+Space"), installed: googleGemini) != nil)
        // The shown-once key names the app and the combo.
        let note = KnownHotkeyHolders.note(for: try Combo(parsing: "alt+Space"), installed: googleGemini)
        #expect(note?.storeKey.hasPrefix("knownHotkeyNote.gemini.") == true)
    }
}
