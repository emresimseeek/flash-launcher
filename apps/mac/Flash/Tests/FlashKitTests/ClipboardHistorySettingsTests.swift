import AppKit
import FlashCore
import Testing

@testable import FlashKit

@MainActor
@Suite struct ClipboardHistorySettingsTests {
    @Test func defaultsWhenTheSectionIsMissing() {
        let model = ClipboardSettingsModel(core: FakeCore())
        #expect(model.retentionDays == 90)
        #expect(!model.encryptAtRest)
        #expect(model.appTagRules.isEmpty)
    }

    @Test func reloadReadsTheSection() {
        let core = FakeCore()
        core.state.withLock {
            $0.settings["clipboard_history.retention_days"] = "30"
            $0.settings["clipboard_history.encrypt_at_rest"] = "true"
            $0.settings["clipboard_history.app_tags"] =
                "{ \"com.example.Editor\" = \"code, dev\", \"com.example.Term\" = \"shell\" }"
        }
        let model = ClipboardSettingsModel(core: core)
        #expect(model.retentionDays == 30)
        #expect(model.encryptAtRest)
        #expect(
            model.appTagRules == [
                AppTagRule(bundleID: "com.example.Editor", tags: "code, dev"),
                AppTagRule(bundleID: "com.example.Term", tags: "shell"),
            ])
    }

    @Test func retentionWritesOnlyListedChoices() {
        let core = FakeCore()
        let model = ClipboardSettingsModel(core: core)
        model.setRetentionDays(7)
        #expect(model.retentionDays == 7)
        #expect(core.state.withLock { $0.settings["clipboard_history.retention_days"] } == "7")
        model.setRetentionDays(0)
        #expect(core.state.withLock { $0.settings["clipboard_history.retention_days"] } == "0")

        let writes = core.state.withLock { $0.setSettings.count }
        model.setRetentionDays(14)
        #expect(core.state.withLock { $0.setSettings.count } == writes)
        #expect(model.retentionDays == 0)
        #expect(model.error != nil && model.errorArea == .history)
        #expect(ClipboardSettingsModel.retentionChoices.map(\.days) == [1, 7, 30, 90, 180, 365, 0])
    }

    @Test func encryptionWritesABoolAndKeepsTheOldStateWhenRefused() {
        let core = FakeCore()
        let model = ClipboardSettingsModel(core: core)
        core.state.withLock { $0.failNextWrite = FlashError(kind: .internal, message: "keychain refused") }
        model.setEncryptAtRest(true)
        #expect(!model.encryptAtRest)
        #expect(model.error == "keychain refused")
        #expect(model.errorArea == .encryption)

        model.setEncryptAtRest(true)
        #expect(model.encryptAtRest)
        #expect(model.error == nil)
        #expect(core.state.withLock { $0.settings["clipboard_history.encrypt_at_rest"] } == "true")
        model.setEncryptAtRest(false)
        #expect(core.state.withLock { $0.settings["clipboard_history.encrypt_at_rest"] } == "false")
    }

    @Test func appTagRulesAddNormalizeReplaceAndRemove() {
        let core = FakeCore()
        let model = ClipboardSettingsModel(core: core)
        model.appTagBundleInput = " com.example.Editor "
        model.appTagTagsInput = "code,  dev,,Code"
        model.addAppTagRule()
        #expect(model.appTagRules == [AppTagRule(bundleID: "com.example.Editor", tags: "code, dev")])
        #expect(model.appTagBundleInput.isEmpty && model.appTagTagsInput.isEmpty)
        let written = core.state.withLock { $0.settings["clipboard_history.app_tags"] } ?? ""
        #expect(TomlMap.decode(written) == ["com.example.Editor": "code, dev"])

        // Another casing of the same id replaces the rule instead of adding a second one.
        model.appTagBundleInput = "COM.example.editor"
        model.appTagTagsInput = "work"
        model.addAppTagRule()
        #expect(model.appTagRules == [AppTagRule(bundleID: "COM.example.editor", tags: "work")])

        model.removeAppTagRule("COM.example.editor")
        #expect(model.appTagRules.isEmpty)
        #expect(core.state.withLock { $0.settings["clipboard_history.app_tags"] } == "{}")
    }

    @Test func appTagRuleNeedsAnIdAndATag() {
        let core = FakeCore()
        let model = ClipboardSettingsModel(core: core)
        model.appTagBundleInput = "com.example.App"
        model.appTagTagsInput = " , "
        model.addAppTagRule()
        #expect(model.errorArea == .appTags && model.error != nil)
        model.appTagBundleInput = ""
        model.appTagTagsInput = "dev"
        model.addAppTagRule()
        #expect(model.errorArea == .appTags)
        #expect(core.state.withLock { $0.setSettings.isEmpty })
        // The typed text stays so the user can fix it.
        #expect(model.appTagTagsInput == "dev")
    }

    @Test func pickerFillsTheBundleField() {
        let model = ClipboardSettingsModel(core: FakeCore())
        model.pickApp = { "com.example.Picked" }
        model.pickAppForTags()
        #expect(model.appTagBundleInput == "com.example.Picked")
    }

    @Test func handEditOfTheSectionRefreshesThePage() {
        let core = FakeCore()
        let settings = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        #expect(settings.clipboard.retentionDays == 90)
        core.state.withLock {
            $0.settings["clipboard_history.retention_days"] = "365"
            $0.settings["clipboard_history.app_tags"] = "{ \"com.example.A\" = \"a\" }"
        }
        settings.reload(section: "clipboard_history")
        #expect(settings.clipboard.retentionDays == 365)
        #expect(settings.clipboard.appTagRules.map(\.bundleID) == ["com.example.A"])
    }
}

@MainActor
@Suite struct ClipTagFilterTests {
    @Test func tagsComeFromRuleValuesPlusJSON() {
        let tags = ClipTagFilter.tags(fromAppTags: ["a": "code, Dev", "b": "dev ,shell", "c": " , "])
        #expect(tags == ["code", "Dev", "json", "shell"])
        #expect(ClipTagFilter.tags(fromAppTags: [:]) == ["json"])
    }

    @Test func popUpListsTagsAfterTheKindsAndReportsThePick() {
        let content = PanelContentView()
        let kinds = ClipKindFilter.allCases.count
        content.setClipTags(["code", "json"])
        // A separator, then one entry per tag.
        #expect(content.kindFilter.numberOfItems == kinds + 3)
        var picked: [String] = []
        var pickedKinds: [ClipKinds] = []
        content.onClipTagChange = { picked.append($0) }
        content.onKindFilterChange = { pickedKinds.append($0) }
        content.kindFilter.selectItem(at: kinds + 2)
        #expect(content.pickedClipTag == "json")
        _ = content.kindFilter.target?.perform(content.kindFilter.action, with: content.kindFilter)
        #expect(picked == ["json"])
        content.kindFilter.selectItem(at: ClipKindFilter.image.rawValue)
        _ = content.kindFilter.target?.perform(content.kindFilter.action, with: content.kindFilter)
        #expect(pickedKinds == [.image])
        #expect(picked == ["json"])

        content.setClipTags([])
        #expect(content.kindFilter.numberOfItems == kinds)
    }

    @Test func clipboardSearchCarriesTheTagAndLeavingClearsIt() {
        let fixture = ControllerFixture()
        fixture.core.state.withLock { $0.settings["clipboard_history.app_tags"] = "{ \"com.example.A\" = \"work\" }" }
        fixture.controller.core = fixture.core
        fixture.controller.show()
        fixture.controller.enter(.clipboard)
        // Entering the scope fills the pop-up: kinds, a separator, then json and work.
        #expect(fixture.controller.content.kindFilter.numberOfItems == ClipKindFilter.allCases.count + 3)

        fixture.session.setClipFilter(kinds: [], tag: "work")
        #expect(fixture.session.tagFilter == "work")
        #expect(fixture.core.state.withLock { $0.clipboardTagFilters.last } == "work")
        fixture.session.setClipFilter(kinds: .text, tag: "")
        #expect(fixture.core.state.withLock { $0.clipboardTagFilters.last } == "")
        #expect(fixture.core.state.withLock { $0.clipboardKindFilters.last } == .text)
        fixture.session.setTagFilter("json")
        #expect(fixture.core.state.withLock { $0.clipboardTagFilters.last } == "json")
        // The text filter stays: tags narrow within the chosen kind.
        #expect(fixture.core.state.withLock { $0.clipboardKindFilters.last } == .text)

        fixture.controller.leaveScope()
        #expect(fixture.session.tagFilter.isEmpty)
    }
}

@MainActor
@Suite struct InlineAccessoryLayoutTests {
    @Test func aLongAccessoryLeavesTheTitleItsShare() {
        let width: CGFloat = 600
        let row = ResultRowView(frame: NSRect(x: 0, y: 0, width: width, height: PanelMetrics.rowHeight))
        let cell = ResultCellView(frame: row.bounds)
        let output = String(repeating: "live output ", count: 40)
        cell.show(
            ResultRow(title: "Uptime", accessory: output, kind: ResultRow.scriptKind), image: nil, folderText: "")
        row.addSubview(cell)
        cell.layout()
        #expect(cell.kind.stringValue == output)
        #expect(cell.kind.frame.width < width * (1 - RowLayout.titleShare))
        #expect(cell.title.frame.width > 0)
        #expect(cell.kind.lineBreakMode == .byTruncatingTail)
    }
}

@MainActor
@Suite struct CopyFormattedJSONActionTests {
    @Test func theFifthPickReachesTheCoreFromTheActionList() {
        let f = ControllerFixture()
        f.controller.show()
        f.controller.enterClipboardScope()
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, rows: clipRows(["{\"a\":1}"])))
        let format = RowAction(kind: .activate, pick: .action5, title: "Copy Formatted JSON")
        f.core.state.withLock { $0.answers = [.success(.copyText("{\n  \"a\": 1\n}"))] }
        f.controller.runAction(format)
        #expect(f.core.state.withLock { $0.picks } == [.action5])
    }
}

@MainActor
@Suite struct ClipTagReentryTests {
    @Test func reenteringTheScopeKeepsThePickedTagShown() {
        let fixture = ControllerFixture()
        fixture.controller.core = fixture.core
        fixture.controller.show()
        fixture.controller.enter(.clipboard)
        fixture.session.setTagFilter("json")
        fixture.controller.enter(.clipboard)
        #expect(fixture.session.tagFilter == "json")
        #expect(fixture.controller.content.pickedClipTag == "json")
    }

    @Test func aChangedAccessoryIsMeasuredAgain() {
        let row = ResultRowView(frame: NSRect(x: 0, y: 0, width: 600, height: PanelMetrics.rowHeight))
        let cell = ResultCellView(frame: row.bounds)
        row.addSubview(cell)
        cell.show(ResultRow(title: "Uptime", accessory: "1d", kind: ResultRow.scriptKind), image: nil, folderText: "")
        cell.layout()
        let short = cell.kind.frame.width
        cell.show(
            ResultRow(title: "Uptime", accessory: "12 days, 4 hours", kind: ResultRow.scriptKind), image: nil,
            folderText: "")
        cell.layout()
        #expect(cell.kind.stringValue == "12 days, 4 hours")
        #expect(cell.kind.frame.width > short)
    }
}
