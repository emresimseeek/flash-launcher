import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// Real `Core` in a hermetic temporary `Scratch` folder with window layouts enabled;
/// never touches user data or macOS login Keychain.
@MainActor
private final class MigratorCoreFixture {
    let scratch: Scratch
    let core: Core

    init(_ name: String) throws {
        scratch = Scratch(name)
        core = try Core(
            dataDirectory: scratch.url.appending(path: "data"),
            decimalSeparator: .dot,
            features: [.windows, .windowLayouts, .snippetTemplates, .textRecords],
            randomKey: [UInt8](repeating: 0x3C, count: 32),
            hostServices: AppHostServices(secrets: MemorySecretStore())
        ) { _ in }
    }
}

private let sampleFullArchiveJSON = """
    {
      "snippets": [
        { "name": "Work Signature", "keyword": ";sig", "text": "Best regards,\\nTeam", "tags": ["work"] },
        { "name": "Standup", "keyword": ";stand", "text": "Yesterday / Today / Blockers" }
      ],
      "quicklinks": [
        { "name": "Rust Docs", "link": "https://docs.rs/{query}", "tags": ["dev"] },
        { "name": "Issue Tracker", "link": "https://issues.example.com/search?q={query}", "preferExistingTab": true }
      ],
      "aliases": {
        "commands:system.lock": ["lk"],
        "commands:clipboard.history": ["cb"]
      },
      "hotkeys": {
        "commands:system.lock": "Cmd+Shift+L",
        "commands:clipboard.history": "Ctrl+Alt+C"
      },
      "windowLayouts": [
        {
          "name": "Coding Desk",
          "others": "leave",
          "entries": [
            { "app": "com.example.Editor", "display": 0, "x": 0.0, "y": 0.0, "width": 0.5, "height": 1.0 },
            { "app": "com.example.Terminal", "display": 0, "x": 0.5, "y": 0.0, "width": 0.5, "height": 1.0 }
          ]
        }
      ]
    }
    """

private let sampleConflictArchiveJSON = """
    {
      "snippets": [
        { "name": "Work Signature", "keyword": ";sig", "text": "Updated body" }
      ],
      "quicklinks": [
        { "name": "Rust Docs", "link": "https://docs.rs/{query}" }
      ],
      "aliases": {
        "commands:system.lock": ["lk"]
      },
      "hotkeys": {
        "commands:system.lock": "Cmd+Shift+L"
      },
      "window_layouts": [
        {
          "name": "Coding Desk",
          "entries": [
            { "app": "com.new.App", "display": 0, "x": 0.0, "y": 0.0, "width": 0.5, "height": 1.0 }
          ]
        }
      ]
    }
    """

@MainActor
private func seedConflictingState(in core: Core) throws {
    _ = try core.addSnippet(name: "Work Signature", keyword: ";sig", text: "Old body")
    _ = try core.addQuicklink(name: "Rust Docs", urlTemplate: "https://old.example.com/{query}")
    try core.addAlias("lk", for: "commands:system.sleep")
    try core.setHotkey("shift+cmd+KeyL", for: "commands:system.sleep")
    let seedLayoutJSON = """
        {
          "window_layouts": [
            {
              "name": "Coding Desk",
              "entries": [
                { "app": "com.old.App", "display": 0, "x": 0.0, "y": 0.0, "width": 1.0, "height": 1.0 }
              ]
            }
          ]
        }
        """
    let seedModel = MigratorModel(core: core)
    defer { seedModel.detach() }
    seedModel.setInputContent(seedLayoutJSON, autoPreview: false)
    _ = seedModel.applyMigration()
}

@MainActor
@Suite(.serialized) struct MigratorM8Tests {
    @Test("migrator.open command symbol, macOS SF Symbol validity, namespace fallback, and emerald tone")
    func commandSymbolAndPalette() {
        #expect(CommandSymbols.ownSymbol(forIconKey: "migrator.open") == "arrow.down.doc")
        #expect(
            NSImage(systemSymbolName: "arrow.down.doc", accessibilityDescription: nil) != nil,
            "Missing macOS SF Symbol arrow.down.doc")
        #expect(CommandSymbols.symbol(forIconKey: "migrator.future_command") == "arrow.down.doc")
        let row = ResultRow(
            title: "Migrate from Another Launcher", iconKey: "migrator.open", kind: ResultRow.commandKind)
        #expect(FlashIconTone.forResultRow(row) == .emerald)
    }

    @Test("Formats op loads all supported neutral formats and 16 MiB cap from real core")
    func formatsFromRealCore() throws {
        let fx = try MigratorCoreFixture("m8-formats")
        let model = MigratorModel(core: fx.core)
        defer { model.detach() }

        #expect(model.maxFileBytes == 16_777_216)
        let ids = Set(model.formats.map(\.id))
        for expected in [
            "auto", "launcher_archive", "alfred_snippets", "quicklinks_json", "snippets_csv", "flash_export",
        ] {
            #expect(ids.contains(expected), "Missing migrator format \(expected)")
        }
        #expect(model.formatPickerOptions.count == model.formats.count)
    }

    @Test("Full 5-category preview, category filtering, and atomic apply against real core")
    func fullFiveCategoryPreviewAndApply() throws {
        let fx = try MigratorCoreFixture("m8-full-apply")
        let model = MigratorModel(core: fx.core)
        defer { model.detach() }

        var dataChangedCount = 0
        model.onDataChanged = { dataChangedCount += 1 }

        // Write archive to disk in hermetic Scratch folder to test file-path preview/apply too.
        let fileURL = fx.scratch.url.appending(path: "launcher-export.json")
        try Data(sampleFullArchiveJSON.utf8).write(to: fileURL)

        model.setInputFile(path: fileURL.path(percentEncoded: false), autoPreview: true, openSheet: true)
        #expect(model.showingPreviewSheet == true)
        let preview = try #require(model.preview)
        #expect(preview.ok == true)
        #expect(preview.detectedFormat == "launcher_archive")
        #expect(preview.needsPassphrase == false)
        #expect(preview.counts.snippets == 2)
        #expect(preview.counts.quicklinks == 2)
        #expect(preview.counts.aliases == 2)
        #expect(preview.counts.hotkeys == 2)
        #expect(preview.counts.windowLayouts == 1)
        #expect(preview.actionableCounts.importNew == 9)
        #expect(preview.sampleItems.count == 9)
        #expect(model.canApplyPreview == true)

        // Toggle off window layouts and hotkeys, verify live preview drops those counts.
        model.setInclude(hotkeys: false, windowLayouts: false)
        let filtered = try #require(model.preview)
        #expect(filtered.counts.snippets == 2)
        #expect(filtered.counts.quicklinks == 2)
        #expect(filtered.counts.aliases == 2)
        #expect(filtered.counts.hotkeys == 0)
        #expect(filtered.counts.windowLayouts == 0)

        // Re-enable all 5 categories and apply.
        model.setInclude(hotkeys: true, windowLayouts: true)
        model.passphraseInput = "unused-transient-secret"
        let applied = try #require(model.applyMigration())
        #expect(applied.ok == true)
        #expect(applied.imported.snippets == 2)
        #expect(applied.imported.quicklinks == 2)
        #expect(applied.imported.aliases == 2)
        #expect(applied.imported.hotkeys == 2)
        #expect(applied.imported.windowLayouts == 1)
        #expect(model.passphraseInput.isEmpty)
        #expect(model.showingPreviewSheet == false)
        #expect(model.preview == nil)
        #expect(model.statusMessage?.contains("Imported 9 items") == true)
        #expect(dataChangedCount == 1)

        // Verify live Core state now contains all 5 imported categories.
        #expect(try fx.core.snippetList().count == 2)
        #expect(try fx.core.quicklinks().count == 2)
        #expect(try fx.core.aliases().contains(where: { $0.alias == "lk" && $0.itemKey == "commands:system.lock" }))
        #expect(try fx.core.hotkeys().contains(where: { $0.itemKey == "commands:system.lock" }))
        #expect(try fx.core.windowLayouts().contains(where: { $0.name == "Coding Desk" }))
    }

    @Test("Conflict policies skip, overwrite, and keep_both resolve collisions across all 5 categories")
    func conflictPoliciesEndToEnd() throws {
        // 1. skip
        do {
            let fx = try MigratorCoreFixture("m8-conflict-skip")
            try seedConflictingState(in: fx.core)
            let model = MigratorModel(core: fx.core)
            defer { model.detach() }

            model.conflictPolicy = .skip
            model.setInputContent(sampleConflictArchiveJSON, autoPreview: true)
            let preview = try #require(model.preview)
            #expect(preview.conflicts.count == 5)
            #expect(preview.conflicts.allSatisfy { $0.resolution == "skip" })
            #expect(preview.actionableCounts.skip == 5)
            #expect(model.canApplyPreview == false)

            let applied = try #require(model.applyMigration())
            #expect(applied.skipped.total == 5)
            #expect(applied.imported.total == 0)
            #expect(applied.overwritten.total == 0)
            let snippets = try fx.core.snippetList()
            #expect(snippets.first(where: { $0.keyword == ";sig" })?.text == "Old body")
        }

        // 2. overwrite
        do {
            let fx = try MigratorCoreFixture("m8-conflict-overwrite")
            try seedConflictingState(in: fx.core)
            let model = MigratorModel(core: fx.core)
            defer { model.detach() }

            model.conflictPolicy = .overwrite
            model.setInputContent(sampleConflictArchiveJSON, autoPreview: true)
            let preview = try #require(model.preview)
            #expect(preview.conflicts.count == 5)
            #expect(preview.conflicts.allSatisfy { $0.resolution == "overwrite" })
            #expect(preview.actionableCounts.overwrite == 5)
            #expect(model.canApplyPreview == true)

            let applied = try #require(model.applyMigration())
            #expect(applied.overwritten.total == 5)
            let snippets = try fx.core.snippetList()
            #expect(snippets.first(where: { $0.keyword == ";sig" })?.text == "Updated body")
            let links = try fx.core.quicklinks()
            #expect(links.first(where: { $0.name == "Rust Docs" })?.urlTemplate == "https://docs.rs/{query}")
            let aliases = try fx.core.aliases()
            #expect(aliases.contains(where: { $0.alias == "lk" && $0.itemKey == "commands:system.lock" }))
            let layouts = try fx.core.windowLayouts()
            #expect(layouts.first(where: { $0.name == "Coding Desk" })?.entries.first?.app == "com.new.App")
        }

        // 3. keep_both
        do {
            let fx = try MigratorCoreFixture("m8-conflict-keep-both")
            try seedConflictingState(in: fx.core)
            let model = MigratorModel(core: fx.core)
            defer { model.detach() }

            model.conflictPolicy = .keepBoth
            model.setInputContent(sampleConflictArchiveJSON, autoPreview: true)
            let preview = try #require(model.preview)
            #expect(preview.conflicts.count == 5)
            #expect(preview.conflicts.filter { $0.resolution == "keep_both" }.count == 4)
            #expect(preview.conflicts.first(where: { $0.kind == "hotkey" })?.resolution == "skip")
            #expect(preview.actionableCounts.keepBoth == 4)
            #expect(preview.actionableCounts.skip == 1)
            #expect(model.canApplyPreview == true)

            let applied = try #require(model.applyMigration())
            #expect(applied.imported.snippets == 1)
            #expect(applied.imported.quicklinks == 1)
            #expect(applied.imported.aliases == 1)
            #expect(applied.imported.windowLayouts == 1)
            #expect(applied.skipped.hotkeys == 1)
            #expect(try fx.core.snippetList().count == 2)
            #expect(try fx.core.quicklinks().count == 2)
            #expect(try fx.core.aliases().count == 2)
            #expect(try fx.core.windowLayouts().count == 2)
        }
    }

    @Test("Malformed input surfaces warnings or error cleanly without mutating Core")
    func malformedInputWarningsAndErrors() throws {
        let fx = try MigratorCoreFixture("m8-malformed")
        let model = MigratorModel(core: fx.core)
        defer { model.detach() }

        // Partially malformed archive: one valid snippet plus invalid quicklink/hotkey/layout -> warnings.
        let partialJSON = """
            {
              "snippets": [
                { "name": "Valid Note", "keyword": ";ok", "text": "Hello" },
                { "name": "", "keyword": "", "text": "" }
              ],
              "quicklinks": [
                { "name": "Broken Link", "link": "javascript:alert(1)" }
              ],
              "hotkeys": {
                "commands:system.lock": "not-a-real-hotkey!!!"
              }
            }
            """
        model.setInputContent(partialJSON, autoPreview: true)
        let preview = try #require(model.preview)
        #expect(preview.counts.snippets == 1)
        #expect(!preview.warnings.isEmpty)
        #expect(preview.actionableCounts.invalid >= 1)

        // Completely unparseable JSON produces a clean errorMessage.
        model.setInputContent("{not valid json", autoPreview: true)
        #expect(model.preview == nil)
        #expect(model.errorMessage != nil)
    }

    @Test("AppDelegate migrator_open routes to Settings Import & Export page cleanly")
    func appDelegateMigratorOpenRouting() {
        let scratch = Scratch("m8-app-routing")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments += ["--timing-file", scratch.sub("timing"), "--system-runner", "record"]
        let app = AppDelegate(services: harness.services)
        app.start()
        defer { app.shutdown() }

        app.runFlashCommand("migrator_open")
        #expect(app.settingsModel?.page == SettingsPage.importExport)
    }

    @Test("FakeCore scripts migratorCommandJSON for isolated UI model unit tests")
    func fakeCoreMigratorScripting() throws {
        let fake = FakeCore()
        fake.state.withLock {
            $0.migratorReplies["formats"] = """
                {"ok":true,"max_file_bytes":16777216,"conflict_policies":["skip","overwrite","keep_both"],\
                "categories":["snippets","quicklinks","aliases","hotkeys","window_layouts"],\
                "formats":[{"id":"auto","label":"Auto-Detect Format","extensions":["json"],"supports":["snippets"]}]}
                """
            $0.migratorReplies["preview"] = """
                {"ok":true,"detected_format":"launcher_archive","detected_label":"External Launcher JSON Archive",\
                "conflict_policy":"skip","needs_passphrase":true,\
                "counts":{"snippets":0,"quicklinks":0,"aliases":0,"hotkeys":0,"window_layouts":0},\
                "actionable_counts":{"import_new":0,"overwrite":0,"skip":0,"keep_both":0,"invalid":0},\
                "conflicts":[],"warnings":[],"sample_items":[]}
                """
        }

        let model = MigratorModel(core: fake)
        defer { model.detach() }
        #expect(model.formats.count == 1)
        #expect(fake.migratorCommands(op: "formats").count == 1)

        model.setInputContent("encrypted-stub", autoPreview: true)
        let preview = try #require(model.preview)
        #expect(preview.needsPassphrase == true)
        #expect(model.canApplyPreview == false)
        #expect(fake.migratorCommands(op: "preview").count == 1)

        model.passphraseInput = "secret-pass"
        model.cancelPreview()
        #expect(model.passphraseInput.isEmpty)
    }
}
