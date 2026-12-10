import Foundation
import Testing

@testable import FlashCore

@Suite struct SettingsTests {
    @Test func setSettingWritesTheFileAndNotifiesOnce() async throws {
        let directory = testDataDirectory("settings-set")
        let (core, log) = try makeCore(at: directory)
        #expect(try core.setting("core.developer_mode") == "false")
        try core.setSetting("core.developer_mode", "true")
        #expect(try core.setting("core.developer_mode") == "true")
        let file = try String(contentsOf: directory.appending(path: "config.toml"), encoding: .utf8)
        #expect(file.contains("developer_mode = true"))
        #expect(try await log.settingsChanged() == "core")
        #expect(try await log.settingsChanged(within: 1) == nil, "a second notice followed")
    }

    @Test func unknownKeysAndWrongKindsAreRefused() throws {
        let (core, _) = try makeCore(at: testDataDirectory("settings-errors"))
        let unknown = #expect(throws: FlashError.self) { try core.setting("core.nope") }
        #expect(unknown?.kind == .notFound)
        let wrongKind = #expect(throws: FlashError.self) { try core.setSetting("core.developer_mode", "\"yes\"") }
        #expect(wrongKind?.kind == .invalidArgument)
    }

    @Test func descriptorsStartWithTheCoreSection() throws {
        let (core, _) = try makeCore(at: testDataDirectory("settings-descriptors"))
        let first = try #require(try core.settingDescriptors().first)
        #expect(first.key == "core.developer_mode")
        #expect(first.kind == .bool)
        #expect(first.defaultValue == "false")
        #expect(!first.doc.isEmpty)
    }

    @Test func aHandEditArrivesOnTheMainActor() async throws {
        let directory = testDataDirectory("settings-hand-edit")
        let (core, log) = try makeCore(at: directory)
        try saveByRename("[core]\ndeveloper_mode = true\n", in: directory)
        #expect(try await log.settingsChanged() == "core")
        #expect(try core.setting("core.developer_mode") == "true")
    }

    @Test func aBrokenHandEditKeepsTheLastGoodValue() async throws {
        let directory = testDataDirectory("settings-broken")
        let (core, log) = try makeCore(at: directory)
        try saveByRename("[core]\ndeveloper_mode = \n", in: directory)
        let error = try #require(try await log.backgroundError())
        #expect(error.kind == .configInvalid)
        #expect(error.message.contains("line"))
        #expect(try core.setting("core.developer_mode") == "false")
    }

    @Test func flushWaitsAndRefusesAZeroTimeout() throws {
        let (core, _) = try makeCore(at: testDataDirectory("settings-flush"))
        try core.flush(timeout: .seconds(5))
        let zero = #expect(throws: FlashError.self) { try core.flush(timeout: .zero) }
        #expect(zero?.kind == .invalidArgument)
        // Large enough that seconds * 1000 overflows Int64: refused, not a trap.
        let huge = #expect(throws: FlashError.self) {
            try core.flush(timeout: .seconds(Int64.max))
        }
        #expect(huge?.kind == .invalidArgument)
    }
}
