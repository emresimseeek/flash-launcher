import CFlash
import Foundation
import Testing

@testable import FlashCore

private let slack = "apps:com.tinyspeck.slackmacgap"
private let safari = "apps:com.apple.Safari"

@Suite struct ShortcutsTests {
    @Test func anAliasPutsItsItemFirst() async throws {
        let (core, log, _) = try commandsCore("shortcuts-alias")
        try core.addAlias("chat", for: slack)
        #expect(try await log.settingsChanged() == "commands")
        let (_, exact) = try await rows(core, log, "chat")
        #expect(exact.first?.title == "Slack")
        let (_, prefix) = try await rows(core, log, "ch")
        #expect(prefix.contains { $0.title == "Slack" })
        #expect(try core.aliases().map(\.alias) == ["chat"])
        #expect(try core.aliases().map(\.itemKey) == [slack])
        let taken = #expect(throws: FlashError.self) { try core.addAlias("chat", for: safari) }
        #expect(taken?.kind == .invalidArgument)
        let calculator = #expect(throws: FlashError.self) { try core.addAlias("calc", for: "calculator:result") }
        #expect(calculator?.kind == .invalidArgument)
        try core.removeAlias("chat")
        let gone = #expect(throws: FlashError.self) { try core.removeAlias("chat") }
        #expect(gone?.kind == .notFound)
    }

    @Test func aHotkeyRunsItsItem() async throws {
        let (core, _, _) = try commandsCore("shortcuts-hotkey")
        try core.setHotkey("cmd+shift+KeyS", for: safari)
        #expect(try core.hotkeys().map(\.combo) == ["shift+cmd+KeyS"])
        #expect(try core.hotkeyFired("shift+cmd+KeyS") == .openApp("/Applications/Safari.app"))
        let taken = #expect(throws: FlashError.self) { try core.setHotkey("shift+cmd+KeyS", for: slack) }
        #expect(taken?.kind == .invalidArgument)
        let launcher = #expect(throws: FlashError.self) { try core.setHotkey("alt+Space", for: slack) }
        #expect(launcher?.kind == .invalidArgument)
        let unknown = #expect(throws: FlashError.self) { try core.hotkeyFired("ctrl+KeyQ") }
        #expect(unknown?.kind == .notFound)
        let invalid = #expect(throws: FlashError.self) { try core.hotkeyFired("cmd+k") }
        #expect(invalid?.kind == .invalidArgument)
        #expect(try core.setting("commands.launcher_hotkey") == "\"alt+Space\"")
    }

    @Test func shortcutsPersistInConfigToml() async throws {
        let directory = testDataDirectory("shortcuts-persist")
        do {
            let (core, _) = try makeCore(at: directory)
            try core.addAlias("chat", for: slack)
            try core.setHotkey("cmd+shift+KeyS", for: safari)
        }
        let (core, _) = try makeCore(at: directory)
        #expect(try core.aliases().map(\.alias) == ["chat"])
        #expect(try core.hotkeys().map(\.itemKey) == [safari])
        let text = try String(contentsOf: directory.appending(path: "config.toml"), encoding: .utf8)
        #expect(text.contains("\"chat\""))
        #expect(text.contains("\"shift+cmd+KeyS\""))
    }

    @Test func commandsDescriptorsFollowTheCoreSection() throws {
        let (core, _) = try makeCore(at: testDataDirectory("shortcuts-descriptors"))
        let descriptors = try core.settingDescriptors()
        // [core] gained `learning` in 0.5.1.
        #expect(
            descriptors.prefix(5).map(\.key) == [
                "core.developer_mode", "core.learning", "commands.launcher_hotkey", "commands.hotkeys",
                "commands.aliases",
            ])
        #expect(descriptors.prefix(5).map(\.kind) == [.bool, .bool, .string, .stringMap, .stringListMap])
    }
}
