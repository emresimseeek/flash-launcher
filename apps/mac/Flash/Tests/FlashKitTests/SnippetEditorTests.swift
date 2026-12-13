import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// An editor whose writes run inline.
@MainActor
func inlineEditor(_ core: FakeCore) -> SnippetEditorModel {
    SnippetEditorModel(
        core: core,
        runWrite: { work, done in
            work()
            done()
        })
}

@MainActor
@Suite struct SnippetEditorTests {
    @Test func snippetEditorValidatesLikeTheCore() {
        #expect(SnippetRules.nameError("  ") != nil)
        #expect(SnippetRules.nameError(String(repeating: "n", count: 257)) != nil)
        #expect(SnippetRules.nameError("Mail") == nil)
        #expect(SnippetRules.keywordError("a") != nil)
        #expect(SnippetRules.keywordError(String(repeating: "k", count: 65)) != nil)
        #expect(SnippetRules.keywordError("tk tk") != nil)
        #expect(SnippetRules.keywordError("tk\u{1}") != nil)
        #expect(SnippetRules.keywordError("te\u{301}") != nil, "a combining mark")
        #expect(SnippetRules.keywordError("tké") == nil, "a precomposed letter is fine")
        #expect(SnippetRules.keywordError("@@mail") == nil)
        #expect(SnippetRules.textError("") != nil)
        #expect(SnippetRules.textError(String(repeating: "x", count: 65_537)) != nil)
        #expect(SnippetRules.textError("a\u{7}b") != nil)
        #expect(SnippetRules.textError("line\none\ttab\r") == nil)
        let editor = inlineEditor(FakeCore())
        editor.startNew()
        #expect(!editor.canSave)
        editor.name = "Mail"
        editor.keyword = "@@mail"
        editor.text = "me@example.com"
        #expect(editor.canSave)
    }

    @Test func coreRefusalShowsUnderTheKeyword() {
        let core = FakeCore()
        core.state.withLock { $0.snippetRefusal = FlashError(kind: .invalidArgument, message: "keyword conflicts") }
        let editor = inlineEditor(core)
        editor.startNew()
        editor.name = "Second"
        editor.keyword = "tkt"
        editor.text = "x"
        editor.save()
        #expect(editor.keywordError == "keyword conflicts")
        #expect(editor.isEditing && editor.keyword == "tkt", "the edit stays")
        #expect(editor.snippets.isEmpty)
        editor.keyword = "tkx"
        editor.keywordChanged()
        #expect(editor.keywordError == nil)
    }

    @Test func saveRefreshesTheListAndReEvaluatesTheWatcher() {
        let core = FakeCore()
        let editor = inlineEditor(core)
        var saved: [[Snippet]] = []
        editor.onSaved = { saved.append($0) }
        editor.startNew()
        editor.name = "Typed"
        editor.keyword = "tktk"
        editor.text = "flash-ui-test-typed"
        editor.save()
        #expect(editor.snippets.map(\.keyword) == ["tktk"])
        #expect(saved.count == 1)
        #expect(editor.editingID == editor.snippets.first?.id)
        editor.text = "changed"
        editor.save()
        #expect(core.state.withLock { $0.calls }.contains("updateSnippet"))
        #expect(editor.snippets.first?.text == "changed")
    }

    @Test func deleteAsksThenRemoves() {
        let core = FakeCore()
        core.state.withLock { $0.snippetEntries = [Snippet(id: 7, name: "Mail", keyword: "@@mail", text: "x")] }
        let editor = inlineEditor(core)
        editor.replace(core.state.withLock { $0.snippetEntries })
        editor.select(7)
        editor.requestDelete()
        #expect(editor.pendingDelete?.id == 7)
        #expect(editor.deleteQuestion == "Delete “Mail”? Its alias and hotkey are removed too.")
        #expect(!core.state.withLock { $0.calls }.contains("removeSnippet"), "nothing goes before the answer")
        editor.confirmDelete()
        #expect(core.state.withLock { $0.calls }.contains("removeSnippet"))
        #expect(editor.snippets.isEmpty)
        #expect(!editor.isEditing)
    }

    @Test func disabledSnippetShowsTheClashCaption() {
        let model = SettingsModel(core: FakeCore(), loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        model.snippetsLoaded([
            Snippet(id: 1, name: "a", keyword: "tk", text: "x"),
            Snippet(id: 2, name: "b", keyword: "tkx", text: "y", isDisabled: true),
        ])
        #expect(model.snippetEditor.snippets.filter(\.isDisabled).map(\.id) == [2])
        model.snippetStatus = .noSnippets
        #expect(model.snippetStatusCaption == "No snippets yet")
        model.snippetStatus = .off
        #expect(model.snippetStatusCaption == "Off: snippets stay searchable and pasteable from Flash")
    }

    @Test func thresholdWritesTheSetting() {
        let core = FakeCore()
        let editor = inlineEditor(core)
        editor.setThreshold(250)
        #expect(core.state.withLock { $0.setSettings.last.map { "\($0.0)=\($0.1)" } } == "snippets.paste_threshold=250")
        core.state.withLock {
            $0.failNextWrite = FlashError(kind: .invalidArgument, message: "must be between 1 and 65537")
        }
        editor.setThreshold(0)
        #expect(editor.thresholdError == "must be between 1 and 65537")
        #expect(editor.threshold == 250)
    }

    @Test func tenThousandSnippetsBuildFast() {
        let list = (0..<10_000).map {
            Snippet(id: Int64($0), name: "Snippet \($0)", keyword: "kw\($0)", text: "text \($0)")
        }
        let editor = inlineEditor(FakeCore())
        let started = uptimeNanoseconds()
        editor.replace(list)
        editor.search = "Snippet 99"
        let found = editor.filtered.count
        let elapsed = uptimeNanoseconds() - started
        #expect(found == 111)
        #expect(elapsed <= 50_000_000, "built in \(elapsed / 1_000_000) ms")
    }

    @Test func searchFiltersInTheAppOnly() {
        let core = FakeCore()
        let editor = inlineEditor(core)
        editor.replace([
            Snippet(id: 1, name: "Mail", keyword: "@@mail", text: "x"),
            Snippet(id: 2, name: "Phone", keyword: "@@tel", text: "y"),
        ])
        editor.search = "tel"
        #expect(editor.filtered.map(\.id) == [2])
        #expect(core.searches.isEmpty, "the search never reaches the core")
    }

    @Test func sidebarSymbolsExist() {
        for page in SettingsPage.allCases {
            #expect(NSImage(systemSymbolName: page.symbol, accessibilityDescription: nil) != nil, "\(page.symbol)")
        }
        #expect(
            SettingsPage.allCases.map(\.rawValue) == [
                "General", "Account", "Search", "Commands", "Timers", "Calendar", "Widgets", "Dictation", "AI",
                "MCP Hub",
                "Browser Extension",
                "Theme Studio",
                "Window Management",
                "Quicklinks",
                "Fallbacks",
                "Clipboard",
                "Snippets", "Files", "Integrations", "Plugins", "Import & Export", "App Actions",
                "Advanced",
            ])
    }
}

@MainActor
@Suite struct ClipboardSettingsTests {
    @Test func ignoredAppsAddFromPickerAndEscape() {
        let core = FakeCore()
        core.state.withLock { $0.settings["clipboard.ignored_apps"] = "[\"com.apple.Passwords\"]" }
        let model = ClipboardSettingsModel(core: core, appName: { $0 == "com.apple.Passwords" ? "Passwords" : nil })
        #expect(model.ignored == [IgnoredApp(bundleID: "com.apple.Passwords", name: "Passwords")])
        model.pickApp = { "com.example.\"quoted\"" }
        model.addFromPicker()
        let written = core.state.withLock { $0.setSettings.last?.1 }
        #expect(written == "[\"com.apple.Passwords\", \"com.example.\\\"quoted\\\"\"]")
        #expect(TomlList.decode(written ?? "") == ["com.apple.Passwords", "com.example.\"quoted\""])
    }

    @Test func ignoredAppsRefuseEmptyAndOverlongIDs() {
        let core = FakeCore()
        let model = ClipboardSettingsModel(core: core)
        model.add("")
        #expect(model.error == "That app has no usable bundle id")
        model.add(String(repeating: "x", count: 4097))
        #expect(model.error == "That app has no usable bundle id")
    }

    @Test func ignoredAppsReloadFromSettings() {
        let core = FakeCore()
        let model = ClipboardSettingsModel(core: core)
        core.state.withLock { $0.settings["clipboard.ignored_apps"] = "[\"com.apple.Passwords\", \"b\"]" }
        model.reload()
        #expect(model.ignored.map(\.bundleID) == ["com.apple.Passwords", "b"])
    }

    @Test func ignoredAppsRemoveWritesUpdatedList() {
        let core = FakeCore()
        core.state.withLock { $0.settings["clipboard.ignored_apps"] = "[\"com.apple.Passwords\", \"b\"]" }
        let model = ClipboardSettingsModel(core: core)
        model.remove("com.apple.Passwords")
        #expect(core.state.withLock { $0.setSettings.last?.1 } == "[\"b\"]")
    }

    @Test func clearHistoryAsksThenClears() {
        let core = FakeCore()
        let model = ClipboardSettingsModel(core: core)
        model.isAskingToClear = true
        #expect(core.state.withLock { $0.clearedClips } == 0)
        model.confirmClear()
        #expect(core.state.withLock { $0.clearedClips } == 1)
        #expect(model.clearedText == "Deleted 3 clips")
    }

    @Test func clearHistoryDropsTheLatestClipOnlyWhenItWent() {
        let core = FakeCore()
        let model = ClipboardSettingsModel(core: core)
        var removals: [ClipHistoryRemoval] = []
        model.onClipHistoryRemoved = { removals.append($0) }
        core.state.withLock { $0.failNextWrite = FlashError(kind: .internal, message: "store") }
        model.confirmClear()
        #expect(removals.isEmpty, "a failed Clear keeps the latest clip")
        model.confirmClear()
        #expect(removals == [.many])
    }

    @Test func handEditRefreshesTheClipboardPage() {
        let core = FakeCore()
        let settings = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        #expect(settings.clipboard.ignored.isEmpty)
        core.state.withLock { $0.settings["clipboard.ignored_apps"] = "[\"com.hand.edit\"]" }
        settings.reload(section: "clipboard")
        #expect(settings.clipboard.ignored.map(\.bundleID) == ["com.hand.edit"])
    }

    @Test func pageStatusFollowsTheAccessState() {
        let model = ClipboardSettingsModel(core: FakeCore())
        model.state = .countsOnly
        #expect(model.statusText == "Paused: macOS asks before Flash may read the clipboard" && model.offersPane)
        model.state = .stopped
        #expect(model.offersPane)
        model.state = .relaunchNeeded
        #expect(model.statusText == "Quit and reopen Flash to turn clipboard history on")
        model.state = .recording
        #expect(model.statusText == "On" && !model.offersPane)
    }
}
