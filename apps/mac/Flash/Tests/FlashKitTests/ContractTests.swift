import Carbon.HIToolbox
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
@Suite struct ContractTests {
    @Test func unknownFlashCommandLogsOnce() throws {
        let harness = DelegateHarness(scratch: Scratch("unknown-cmd"))
        let delegate = harness.start()
        defer { delegate.shutdown() }
        let executor = try #require(delegate.executor)
        executor.perform(.flashCommand("teleport"), row: nil, origin: .panel)
        #expect(harness.log.count { $0.contains("an unknown Flash command was asked for") } == 1)
        #expect(harness.log.count { $0.contains("teleport") } == 0)
        #expect(delegate.model.statusLine == nil)
    }

    @Test func unknownListLogsOnce() throws {
        let harness = DelegateHarness(scratch: Scratch("unknown-list"))
        let delegate = harness.start()
        defer { delegate.shutdown() }
        let controller = try #require(delegate.controller)
        let executor = try #require(delegate.executor)
        controller.show()
        executor.perform(.showList("mystery"), row: nil, origin: .panel)
        #expect(harness.log.count { $0.contains("an unknown list was asked for") } == 1)
        #expect(harness.log.count { $0.contains("mystery") } == 0)
        #expect(controller.session.scope == .root)
        #expect(controller.isShown)
        #expect(delegate.model.statusLine == nil)
    }

    @Test func tomlFragmentsRoundTripThroughTheCore() throws {
        let scratch = Scratch("toml-roundtrip")
        let box = SessionBox()
        let core = try realCore(scratch, box: box)
        let items = ["Ärger mit Leerzeichen", "say \"hi\"", "back\\slash", "tab\there"]
        try core.setSetting("files.skip", TomlList.encode(items))
        let stored = try core.setting("files.skip")
        #expect(TomlList.decode(stored) == items)
        for item in items {
            #expect(TomlList.decodeString(TomlList.encodeString(item)) == item)
        }
    }

    @Test func malformedFragmentsReadAsNil() {
        #expect(TomlList.decodeBool("yes") == nil)
        #expect(TomlList.decodeBool("") == nil)
        #expect(TomlList.decodeInt("abc") == nil)
        #expect(TomlList.decodeInt("12.5") == nil)
        #expect(TomlList.decodeString("unquoted") == nil)
        #expect(TomlList.decodeString("\"unterminated") == nil)
        #expect(TomlList.decodeString("'unterminated") == nil)
        #expect(TomlList.decodeString("\"bad\\qescape\"") == nil)
        #expect(TomlList.decode("not a list") == nil)
    }

    @Test func settingFallbacksStayAsToday() {
        let core = FakeCore()
        #expect(core.boolSetting("missing.bool") == nil)
        #expect(core.intSetting("missing.int") == nil)
        #expect(core.stringSetting("missing.str") == nil)
        #expect(core.expandSetting() == true)
        core.state.withLock {
            $0.settings["bad.bool"] = "maybe"
            $0.settings["bad.int"] = "nope"
            $0.settings["bad.str"] = "42"
            $0.settings["snippets.expand"] = "false"
        }
        #expect(core.boolSetting("bad.bool") == nil)
        #expect(core.intSetting("bad.int") == nil)
        #expect(core.stringSetting("bad.str") == nil)
        #expect(core.expandSetting() == false)
    }

    @Test func itemKeysSpellAsTheCoreDoes() throws {
        let scratch = Scratch("item-keys")
        let box = SessionBox()
        let core = try realCore(scratch, box: box)
        let id = try core.addQuicklink(name: "Docs", urlTemplate: "https://example.com/{query}")
        let quicklinkKey = ItemKey.quicklink(id)
        try core.setPin(quicklinkKey, at: 0)
        #expect(try core.pins() == [quicklinkKey])
        #expect(ItemKey.quicklinkID(from: quicklinkKey) == id)
        let appKey = ItemKey.app("com.apple.Safari")
        try core.setPin(appKey, at: 1)
        #expect(try core.pins() == [quicklinkKey, appKey])
        #expect(ItemKey.appID(from: appKey) == "com.apple.Safari")
    }

    @Test func settingsDefaultsComeFromTheDescriptors() {
        let core = FakeCore()
        core.state.withLock {
            $0.settings = [:]
            $0.descriptors = [
                SettingDescriptor(
                    key: "commands.launcher_hotkey", kind: .string, defaultValue: "\"ctrl+Space\"", doc: "Launcher"),
                SettingDescriptor(key: "ui.appearance", kind: .string, defaultValue: "\"dark\""),
                SettingDescriptor(key: "ui.window_mode", kind: .string, defaultValue: "\"compact\""),
                SettingDescriptor(key: "ui.suggestions", kind: .bool, defaultValue: "false"),
                SettingDescriptor(key: "ui.suggestion_count", kind: .integer, defaultValue: "7"),
                SettingDescriptor(key: "core.learning", kind: .bool, defaultValue: "false"),
                SettingDescriptor(key: "calculator.decimal_separator", kind: .string, defaultValue: "\",\""),
                SettingDescriptor(key: "core.developer_mode", kind: .bool, defaultValue: "true"),
            ]
        }
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        #expect(model.launcherCombo == "ctrl+Space")
        #expect(model.appearance == "dark")
        #expect(model.windowMode == "compact")
        #expect(!model.showsSuggestions)
        #expect(model.suggestionCount == 7)
        #expect(!model.isLearning)
        #expect(model.decimalSeparator == ",")
        #expect(model.isDeveloperMode)
    }

    @Test func theNoCoreHotkeyEqualsItsDescriptor() throws {
        let scratch = Scratch("default-hotkey")
        let box = SessionBox()
        let core = try realCore(scratch, box: box)
        let descriptors = try core.settingDescriptors()
        let entry = try #require(descriptors.first { $0.key == "commands.launcher_hotkey" })
        #expect(TomlList.decodeString(entry.defaultValue) == defaultLauncherCombo)
    }

    @Test func theSuggestionCapMatchesTheCore() throws {
        let scratch = Scratch("suggestion-cap")
        let box = SessionBox()
        let core = try realCore(scratch, box: box)
        try core.setSetting("ui.suggestion_count", "\(SettingsModel.maxSuggestionCount)")
        #expect(core.intSetting("ui.suggestion_count") == SettingsModel.maxSuggestionCount)
        do {
            try core.setSetting("ui.suggestion_count", "\(SettingsModel.maxSuggestionCount + 1)")
            Issue.record("expected configInvalid above the suggestion cap")
        } catch {
            #expect(error.kind == .invalidArgument)
        }
    }

    @Test func countLogThrottleLogsOncePerInterval() {
        var throttle = CountLogThrottle(startedAtNs: 0, intervalNs: 100)
        let checks = [50, 99, 100, 150, 199, 200].map { throttle.shouldLog(at: UInt64($0)) }
        #expect(checks == [false, false, true, false, false, true])
    }

    @Test func drainReturnsWhenTheQueueIsFree() {
        let queue = DispatchQueue(label: "test.drain.free")
        let start = ContinuousClock.now
        queue.drain(timeout: .now() + .seconds(2))
        #expect(ContinuousClock.now - start < .milliseconds(500))
    }

    @Test func drainReturnsAtTheDeadline() {
        let queue = DispatchQueue(label: "test.drain.busy")
        let gate = DispatchSemaphore(value: 0)
        defer { gate.signal() }
        queue.async { gate.wait() }
        let start = ContinuousClock.now
        queue.drain(timeout: .now() + .milliseconds(40))
        let elapsed = ContinuousClock.now - start
        #expect(elapsed >= .milliseconds(30) && elapsed < .seconds(2))
    }

    @Test func indexStateLinesKeepTheirText() {
        #expect(
            FilesLine.failed.text(scanned: 0) == "Couldn't scan your files. Flash will try again next time it opens.")
        #expect(FilesLine.stream.text(scanned: 0) == "Live file updates are paused")
        #expect(FilesLine.full.text(scanned: 0) == "Too many files to watch: remove a folder in Settings > Files")
        #expect(FilesLine.indexing.text(scanned: 42) == "Finding your files…")
        #expect(
            FilesLine.access.text(scanned: 0)
                == "Files: allow Full Disk Access to search Desktop, Documents and Downloads")
        #expect(FilesLine.none.text(scanned: 0) == "")
    }

    @Test func postedKeyPressIsADownUpPair() {
        let pair = PostedKey.press(keyCode: UInt16(kVK_ANSI_V), flags: .maskCommand, tap: .cgSessionEventTap)
        #expect(pair.count == 2)
        #expect(pair.map(\.keyDown) == [true, false])
        #expect(pair.allSatisfy { $0.keyCode == UInt16(kVK_ANSI_V) && $0.flags == .maskCommand })
        #expect(pair.allSatisfy { $0.tap == .cgSessionEventTap && $0.userData == OwnEventTag.userData })
    }

    @Test func statusLineFollowsTheSharedTable() throws {
        let repoRoot = URL(filePath: #filePath)
            .deletingLastPathComponent()  // FlashKitTests
            .deletingLastPathComponent()  // Tests
            .deletingLastPathComponent()  // Flash
            .deletingLastPathComponent()  // mac
            .deletingLastPathComponent()  // apps
            .deletingLastPathComponent()  // repo root
        let tableURL = repoRoot.appending(path: "tests/app-rules/status-line.json")
        let table = try JSONDecoder().decode(SharedStatusLineTable.self, from: Data(contentsOf: tableURL))

        let takenCombo = try Combo(parsing: defaultLauncherCombo)
        for entry in table.priority {
            let model = AppModel()
            model.startError = entry.startError
            if entry.hotkeyError != nil {
                model.hotkeyState = .taken(takenCombo)
            }
            model.actionError = entry.actionError
            model.openError = entry.openError
            model.commandHotkeyFailures = entry.commandHotkeyFailures ?? 0
            model.backgroundError = entry.backgroundError
            let expected =
                (entry.startError == nil && entry.hotkeyError != nil) ? model.hotkeyState.message : entry.expected
            #expect(model.statusLine == expected, "priority case \(entry.name)")
        }

        let texts = table.texts
        #expect(StatusText.versionMismatch == texts.versionMismatch)
        #expect(StatusText.appCouldNotOpen == texts.appCouldNotOpen)
        #expect(StatusText.appGone == texts.appGone)
        #expect(StatusText.noResults == texts.noResults)
        #expect(StatusText.shortcutItemGone == texts.shortcutItemGone)
        #expect(
            StatusText.coreFailed(FlashError(kind: .databaseTooNew, message: ""), dataFolder: "/d")
                == texts.databaseTooNew)
        #expect(
            StatusText.coreFailed(FlashError(kind: .io, message: ""), dataFolder: "/d")
                == texts.dataFolderNotWritableTemplate.replacingOccurrences(of: "{data_folder}", with: "/d"))
        #expect(
            StatusText.coreFailed(FlashError(kind: .invalidArgument, message: "boom"), dataFolder: "/d")
                == texts.coreFailedTemplate.replacingOccurrences(of: "{message}", with: "boom"))
        #expect(
            StatusText.backgroundError(FlashError(kind: .invalidArgument, message: "boom"))
                == texts.backgroundErrorTemplate.replacingOccurrences(of: "{message}", with: "boom"))
    }
}

private struct SharedStatusLineTable: Decodable {
    struct PriorityCase: Decodable {
        let name: String
        let startError: String?
        let hotkeyError: String?
        let actionError: String?
        let openError: String?
        let commandHotkeyFailures: Int?
        let backgroundError: String?
        let expected: String?

        enum CodingKeys: String, CodingKey {
            case name
            case startError = "start_error"
            case hotkeyError = "hotkey_error"
            case actionError = "action_error"
            case openError = "open_error"
            case commandHotkeyFailures = "command_hotkey_failures"
            case backgroundError = "background_error"
            case expected
        }
    }

    struct Texts: Decodable {
        let versionMismatch: String
        let appCouldNotOpen: String
        let appGone: String
        let noResults: String
        let shortcutItemGone: String
        let databaseTooNew: String
        let dataFolderNotWritableTemplate: String
        let coreFailedTemplate: String
        let backgroundErrorTemplate: String

        enum CodingKeys: String, CodingKey {
            case versionMismatch = "version_mismatch"
            case appCouldNotOpen = "app_could_not_open"
            case appGone = "app_gone"
            case noResults = "no_results"
            case shortcutItemGone = "shortcut_item_gone"
            case databaseTooNew = "database_too_new"
            case dataFolderNotWritableTemplate = "data_folder_not_writable_template"
            case coreFailedTemplate = "core_failed_template"
            case backgroundErrorTemplate = "background_error_template"
        }
    }

    let priority: [PriorityCase]
    let texts: Texts
}
