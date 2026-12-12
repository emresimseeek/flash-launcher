import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

private let testPluginID = "kenny/uuid"
private let testPlugin = InstalledPlugin(
    state: .ready, id: testPluginID, name: "UUID Generator", keyword: "uuid", description: "Generate UUIDs")

@MainActor
private func pluginRows(_ titles: [String]) -> [ResultRow] {
    titles.map {
        ResultRow(title: $0, subtitle: "sub", iconKey: testPluginID, kind: ResultRow.pluginItemKind)
    }
}

/// A launcher over a fake core wired with an executor and pasteboard for plugin scope tests.
@MainActor
private struct PluginFixture {
    let core = FakeCore()
    let performer = FakePerformer()
    let runner = FakeRunner()
    let paster = FakePaster()
    let pasteboard = FakePasteboard()
    let scheduler = ManualScheduler()
    let log = RecordingLogSink()
    let session: SearchSession
    let controller: LauncherController
    let executor: ActionExecutor

    init(plugins: [InstalledPlugin] = [testPlugin]) {
        core.pluginCalls.withLock { $0.installed = plugins }
        session = SearchSession(core: core, performer: performer, scheduler: scheduler, log: log)
        controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler, notificationCenter: NotificationCenter())
        )
        executor = ActionExecutor(
            performer: performer, runner: runner, paster: paster, pasteboard: pasteboard, log: log)
        controller.executor = executor
        controller.core = core
        controller.updatePlugins(plugins)
    }

    func enter(carrying text: String = "") {
        controller.show()
        controller.enterPluginScope(testPluginID, carrying: text)
    }

    func deliver(_ rows: [ResultRow], blockNo: UInt64, keys: [String]? = nil) {
        if let keys {
            core.state.withLock { $0.keysByBlock[blockNo] = keys }
        }
        session.deliver(FakeBlock(queryNo: session.latestQueryNo, blockNo: blockNo, rows: rows))
    }

    func command(_ selector: Selector) -> Bool {
        controller.control(controller.content.field, textView: NSTextView(), doCommandBy: selector)
    }
}

@Suite
@MainActor
struct PluginScopeTests {
    @Test func openPluginEntersScopeWithTextAndPlaceholderAndLeavesOnEscAndBackspace() {
        let f = PluginFixture()
        f.controller.show()
        f.controller.session(f.session, perform: .openPlugin(plugin: testPluginID, text: "v4"), row: nil)

        #expect(f.controller.isShown)
        #expect(f.session.scope == .plugin(testPluginID))
        #expect(f.controller.content.field.stringValue == "v4")
        #expect(f.controller.content.field.placeholderAttributedString?.string == "Search UUID Generator")
        let searches = f.core.pluginCalls.withLock { $0.searches }
        #expect(searches.last?.plugin == testPluginID)
        #expect(searches.last?.text == "v4")

        // First Esc clears typed text, second Esc leaves the plugin scope.
        #expect(f.command(#selector(NSResponder.cancelOperation(_:))))
        #expect(f.session.scope == .plugin(testPluginID))
        #expect(f.controller.content.field.stringValue == "")
        #expect(f.command(#selector(NSResponder.cancelOperation(_:))))
        #expect(f.session.scope == .root)
        #expect(f.controller.content.field.placeholderAttributedString?.string == PanelContentView.rootPlaceholder)

        // Backspace on an empty field also leaves the plugin scope.
        f.controller.enterPluginScope(testPluginID)
        #expect(f.session.scope == .plugin(testPluginID))
        #expect(f.command(#selector(NSResponder.deleteBackward(_:))))
        #expect(f.session.scope == .root)
    }

    @Test func emptyTextStaleRerunsPluginSearchNeverHome() {
        let f = PluginFixture()
        f.enter()
        let beforeHome = f.core.state.withLock { $0.homeCalls }
        let beforeCount = f.core.pluginCalls.withLock { $0.searches.count }
        f.deliver(pluginRows(["New UUID"]), blockNo: 10, keys: ["pluginrows:kenny/uuid#u1"])

        f.session.resultsStale(visible: true)

        #expect(f.core.state.withLock { $0.homeCalls } == beforeHome)
        let searches = f.core.pluginCalls.withLock { $0.searches }
        #expect(searches.count == beforeCount + 1)
        #expect(searches.last?.plugin == testPluginID)
        #expect(searches.last?.text == "")
    }

    @Test func setQueryReplacesFieldAndKeepsPanel() {
        let f = PluginFixture()
        f.enter()
        f.deliver(pluginRows(["Row 1"]), blockNo: 1)

        f.controller.session(f.session, perform: .setQuery("ulid"), row: nil)

        #expect(f.controller.isShown)
        #expect(f.session.scope == .plugin(testPluginID))
        #expect(f.controller.content.field.stringValue == "ulid")
        #expect(f.core.pluginCalls.withLock { $0.searches.last?.text } == "ulid")
    }

    @Test func pendingKeepsPanelAndDoesNothingElse() {
        let f = PluginFixture()
        f.enter()
        f.deliver(pluginRows(["Row 1"]), blockNo: 1)

        f.controller.session(f.session, perform: .pending, row: nil)

        #expect(f.controller.isShown)
        #expect(f.pasteboard.copies.isEmpty)
        #expect(f.performer.urls.isEmpty)
    }

    @Test func pluginActionPerformsOnlyWhenShownAndInScope() {
        let f = PluginFixture()
        // Hidden panel: dropped.
        f.controller.performPluginAction(.copyText("hidden"), from: testPluginID)
        #expect(f.pasteboard.copies.isEmpty)

        // Shown in root scope: dropped.
        f.controller.show()
        f.controller.performPluginAction(.copyText("root"), from: testPluginID)
        #expect(f.pasteboard.copies.isEmpty)

        // Shown in another plugin's scope: dropped.
        f.controller.enterPluginScope("other/plugin")
        f.controller.performPluginAction(.copyText("other"), from: testPluginID)
        #expect(f.pasteboard.copies.isEmpty)

        // Shown in the matching plugin's scope: setQuery and copyText keep panel open with toast.
        f.controller.enterPluginScope(testPluginID)
        f.controller.performPluginAction(.setQuery("next"), from: testPluginID)
        #expect(f.controller.isShown)
        #expect(f.controller.content.field.stringValue == "next")

        f.controller.performPluginAction(.copyText("copied-val"), from: testPluginID)
        #expect(f.controller.isShown)
        #expect(f.pasteboard.copies == ["copied-val"])
        #expect(f.controller.richUI.lastToast?.title == "Copied to clipboard")

        f.controller.performPluginAction(.pasteText("pasted"), from: testPluginID)
        #expect(!f.controller.isShown)
    }

    @Test func statusLineShownForNonReadyStatesIncludingLoading() {
        let cases: [(PluginState, String)] = [
            (.loading, "Loading…"),
            (.off, "Turned off"),
            (.crashed, "Stopped after repeated crashes"),
            (.invalid, "This extension's settings file has a problem"),
            (.noNode, "Needs Node.js 24.12 or newer"),
            (.oldNode, "Needs Node.js 24.12 or newer"),
            (.needsNewerFlash, "Needs a newer version of Flash"),
            (.noBuildForOS, "Not built for macOS"),
            (.duplicate, "Another plugin has the same id"),
        ]
        for (state, expected) in cases {
            let plugin = InstalledPlugin(state: state, id: testPluginID, name: "UUID Generator")
            #expect(LauncherController.pluginStatusText(for: plugin) == expected)
        }
        #expect(LauncherController.pluginStatusText(for: testPlugin) == nil)
        let changed = InstalledPlugin(
            state: .changed, id: testPluginID, name: "UUID Generator", detail: "Changed since it was installed")
        #expect(LauncherController.pluginStatusText(for: changed) == nil)
        #expect(LauncherController.pluginStatusText(for: nil) == "This plugin is no longer installed")

        // When not ready, the scope shows the message and blocks Enter.
        let loading = InstalledPlugin(state: .loading, id: testPluginID, name: "UUID Generator", detail: "Loading…")
        let f = PluginFixture(plugins: [loading])
        f.enter()
        #expect(f.controller.content.content == .message)
        #expect(f.controller.content.message.stringValue == "Loading…")
        #expect(f.session.rowsCovered)
        f.session.activate()
        #expect(f.core.state.withLock { $0.activations.isEmpty })

        // Becoming ready clears the status line.
        f.controller.updatePlugins([testPlugin])
        #expect(f.session.pluginStatus == nil)
        #expect(!f.session.rowsCovered)
    }

    @Test func actionListRunsPicksThreeThroughEight() {
        let f = PluginFixture()
        f.enter()
        let key = "pluginrows:kenny/uuid#r1"
        let picks: [Pick] = [.primary, .alternate, .action3, .action4, .action5, .action6, .action7, .action8]
        let actions = picks.enumerated().map { idx, pick in
            RowAction(kind: .activate, pick: pick, title: "Act \(idx + 1)", footer: "")
        }
        f.core.state.withLock {
            $0.rowActions[key] = actions
            $0.answers = Array(repeating: .success(.pending), count: 6)
        }
        f.deliver(pluginRows(["Row 1"]), blockNo: 2, keys: [key])
        f.controller.openActions()
        #expect(f.controller.actionsAreOpen)

        for pick in picks.dropFirst(2) {
            f.controller.runAction(RowAction(kind: .activate, pick: pick, title: "Act", footer: ""))
        }
        let recorded = f.core.state.withLock { $0.picks }
        #expect(recorded == [.action3, .action4, .action5, .action6, .action7, .action8])
    }

    @Test func kindLabelsAndPluginIconCacheAndFallback() throws {
        #expect(kindLabel(for: ResultRow.pluginKind) == "Plugin")
        #expect(kindLabel(for: ResultRow.pluginItemKind) == "")
        #expect(kindLabel(for: ResultRow.scriptKind) == "Script Command")
        #expect(
            CommandSymbols.symbol(for: ResultRow(title: "P", iconKey: testPluginID, kind: ResultRow.pluginKind))
                == CommandSymbols.pluginSymbol)
        #expect(
            CommandSymbols.symbol(for: ResultRow(title: "R", iconKey: testPluginID, kind: ResultRow.pluginItemKind))
                == CommandSymbols.pluginSymbol)
        #expect(
            CommandSymbols.symbol(for: ResultRow(title: "S", iconKey: "scripts/hello", kind: ResultRow.scriptKind))
                == CommandSymbols.scriptSymbol)

        let dir = FileManager.default.temporaryDirectory.appending(path: "flash-plugin-icon-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let pngURL = dir.appending(path: "icon.png")
        let rep = try #require(
            NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: 16, pixelsHigh: 16, bitsPerSample: 8, samplesPerPixel: 4,
                hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        let data = try #require(rep.representation(using: .png, properties: [:]))
        try data.write(to: pngURL)

        let cache = IconCache(folder: dir.appending(path: "cache"))
        let withIcon = InstalledPlugin(
            state: .ready, id: testPluginID, name: "UUID", iconPath: pngURL.path(percentEncoded: false))
        cache.updatePlugins([withIcon])

        let appearance = NSAppearance(named: .aqua) ?? NSAppearance.currentDrawing()
        let row = ResultRow(title: "UUID", iconKey: testPluginID, kind: ResultRow.pluginItemKind)
        let first = try #require(cache.icon(for: row, appearance: appearance))
        let second = try #require(cache.icon(for: row, appearance: appearance))
        #expect(first === second)

        // Missing icon returns nil so the launcher falls back to CommandSymbols.
        let missing = ResultRow(title: "Other", iconKey: "other/none", kind: ResultRow.pluginKind)
        #expect(cache.icon(for: missing, appearance: appearance) == nil)
    }

    @Test func developerModeGatesLocalPluginsMenuItem() {
        let model = AppModel()
        #expect(!model.menuItems.contains { if case .localPlugins = $0 { true } else { false } })

        model.developerMode = true
        model.installedPlugins = [testPlugin]
        #expect(model.menuItems.contains(.localPlugins([testPlugin])))

        let dup = InstalledPlugin(state: .duplicate, id: testPluginID, name: "UUID Copy")
        let loading = InstalledPlugin(state: .loading, id: "", name: "", folder: "/tmp/p")
        let removable = MenuContent.removablePlugins([testPlugin, dup, loading])
        #expect(removable == [testPlugin])
    }

    @Test func installPluginRunsOffMainThreadAndReportsErrorOnMain() async throws {
        let core = FakeCore()
        core.pluginCalls.withLock { $0.installError = FlashError(kind: .invalidArgument, message: "bad manifest") }
        let dir = FileManager.default.temporaryDirectory.appending(path: "flash-app-plugin-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        var services = AppServices.live()
        services.arguments = []
        services.defaultPaths = DataPaths(dataFolder: dir.appending(path: "data"), cache: dir.appending(path: "cache"))
        services.makeCore = { _, _ in core }
        services.presenter = { FakePresenter() }
        services.registrar = FakeRegistrar()
        services.log = RecordingLogSink()
        services.initializeLog = { _ in true }
        services.abiVersion = { expectedABIVersion }
        services.processes = { [] }
        services.makeStore = { _ in MemoryStore() }
        services.makeLoginItem = { _ in FakeLoginItem() }
        services.terminate = {}

        let delegate = AppDelegate(services: services)
        delegate.start()
        defer { delegate.shutdown() }

        let pluginFolder = dir.appending(path: "my-plugin")
        let reported: String = await withCheckedContinuation { continuation in
            delegate.installPlugin(from: pluginFolder) { message in
                #expect(Thread.isMainThread)
                continuation.resume(returning: message)
            }
        }
        #expect(reported == "bad manifest")
        let installs = core.pluginCalls.withLock { $0.installs }
        #expect(installs.count == 1)
        #expect(installs[0].folder == pluginFolder)
        #expect(!installs[0].onMainThread)

        let scriptFolder = dir.appending(path: "my-scripts")
        let scriptReported: String = await withCheckedContinuation { continuation in
            delegate.installScripts(from: scriptFolder) { message in
                #expect(Thread.isMainThread)
                continuation.resume(returning: message)
            }
        }
        #expect(scriptReported == "bad manifest")
        let scriptInstalls = core.pluginCalls.withLock { $0.scriptInstalls }
        #expect(scriptInstalls.count == 1)
        #expect(scriptInstalls[0].folder == scriptFolder)
        #expect(!scriptInstalls[0].onMainThread)
    }

    @Test func showMessageDisplaysInAnyScopeWhileShownAndDropsWhenHidden() {
        let f = PluginFixture()
        f.controller.show()
        f.controller.content.field.stringValue = "hello"
        f.session.textChanged("hello")

        f.controller.performPluginAction(.showMessage("flash-script-ok"), from: "scripts/hello")
        #expect(f.controller.content.content == .message)
        #expect(f.controller.content.message.stringValue == "flash-script-ok")

        f.controller.hide(.escape)
        f.controller.performPluginAction(.showMessage("too-late"), from: "scripts/hello")
        #expect(f.log.lines.contains { $0.contains("plugin action dropped") })
    }

    // MARK: late rows and the selection

    @Test func lateRowsReorderedMovesSelectionToHeldItemKey() {
        let f = PluginFixture()
        f.enter()
        f.deliver(
            pluginRows(["Alpha", "Beta", "Gamma"]), blockNo: 10,
            keys: ["pluginrows:kenny/uuid#a", "pluginrows:kenny/uuid#b", "pluginrows:kenny/uuid#c"])
        f.session.moveSelection(by: 1)  // Beta (index 1)
        #expect(f.session.selection == 1)

        f.core.state.withLock { $0.rowKeyCalls = 0 }
        f.session.resultsStale(visible: true)
        #expect(f.core.state.withLock { $0.rowKeyCalls } == 1)

        // Beta moves to index 2.
        f.deliver(
            pluginRows(["Gamma", "Alpha", "Beta"]), blockNo: 11,
            keys: ["pluginrows:kenny/uuid#c", "pluginrows:kenny/uuid#a", "pluginrows:kenny/uuid#b"])

        #expect(f.session.selection == 2)
        // Old index (1) checked first, then 0, then 2 -> 3 calls (at most 1 per row).
        #expect(f.core.state.withLock { $0.rowKeyCalls } == 4)
    }

    @Test func lateRowsWithoutHeldKeyClamps() {
        let f = PluginFixture()
        f.enter()
        f.deliver(
            pluginRows(["A", "B", "C"]), blockNo: 10,
            keys: ["pluginrows:kenny/uuid#a", "pluginrows:kenny/uuid#b", "pluginrows:kenny/uuid#c"])
        f.session.moveSelection(by: 2)  // C (index 2)
        f.session.resultsStale(visible: true)

        // C is gone; only 2 rows remain -> clamps to 1.
        f.deliver(
            pluginRows(["X", "Y"]), blockNo: 11,
            keys: ["pluginrows:kenny/uuid#x", "pluginrows:kenny/uuid#y"])

        #expect(f.session.selection == 1)
    }

    @Test func moveDuringPendingRerunUpdatesKeyAndUnresolvedDropClamps() {
        let f = PluginFixture()
        f.enter()
        f.deliver(
            pluginRows(["A", "B", "C"]), blockNo: 10,
            keys: ["pluginrows:kenny/uuid#a", "pluginrows:kenny/uuid#b", "pluginrows:kenny/uuid#c"])
        f.session.resultsStale(visible: true)  // holds A

        // Move to C while block 10 still resolves -> now holds C.
        f.session.moveSelection(by: 2)
        f.deliver(
            pluginRows(["C", "A", "B"]), blockNo: 11,
            keys: ["pluginrows:kenny/uuid#c", "pluginrows:kenny/uuid#a", "pluginrows:kenny/uuid#b"])
        #expect(f.session.selection == 0)

        // Now block 11 stops resolving before the move -> key drops, clamp applies.
        f.session.resultsStale(visible: true)  // holds C (index 0)
        _ = f.core.state.withLock { $0.unresolvedBlocks.insert(11) }
        f.session.moveSelection(by: 2)  // index 2; rowItemKey fails -> drops key
        f.deliver(
            pluginRows(["B", "C"]), blockNo: 12,
            keys: ["pluginrows:kenny/uuid#b", "pluginrows:kenny/uuid#c"])
        #expect(f.session.selection == 1)
    }

    @Test func secondStaleBeforeFirstRerunKeepsFirstKey() {
        let f = PluginFixture()
        f.enter()
        f.deliver(
            pluginRows(["A", "B"]), blockNo: 10,
            keys: ["pluginrows:kenny/uuid#a", "pluginrows:kenny/uuid#b"])
        f.session.moveSelection(by: 1)  // B

        f.core.state.withLock { $0.rowKeyCalls = 0 }
        f.session.resultsStale(visible: true)  // captures B
        f.session.resultsStale(visible: true)  // keeps B without calling rowItemKey again
        #expect(f.core.state.withLock { $0.rowKeyCalls } == 1)

        f.deliver(
            pluginRows(["B", "A"]), blockNo: 11,
            keys: ["pluginrows:kenny/uuid#b", "pluginrows:kenny/uuid#a"])
        #expect(f.session.selection == 0)
    }

    @Test func activationNotFoundRetryRunsHeldEnterOnSameItem() {
        let f = PluginFixture()
        f.enter()
        f.deliver(
            pluginRows(["A", "B"]), blockNo: 10,
            keys: ["pluginrows:kenny/uuid#a", "pluginrows:kenny/uuid#b"])
        f.session.moveSelection(by: 1)  // B (index 1)

        f.core.state.withLock {
            $0.answers = [.failure(FlashError(kind: .notFound, message: "stale")), .success(.pending)]
        }
        f.session.activate()
        #expect(f.session.hasPendingEnter)

        // Next activate succeeds; B moved to index 0 in the re-run block.
        f.deliver(
            pluginRows(["B", "A"]), blockNo: 11,
            keys: ["pluginrows:kenny/uuid#b", "pluginrows:kenny/uuid#a"])

        #expect(f.session.selection == 0)
        let last = f.core.state.withLock { $0.activations.last }
        #expect(last?.blockNo == 11)
        #expect(last?.row == 0)
    }

    @Test func typingDropsHeldKeyAndMakesNoRowKeyCalls() {
        let f = PluginFixture()
        f.enter()
        f.deliver(
            pluginRows(["A", "B"]), blockNo: 10,
            keys: ["pluginrows:kenny/uuid#a", "pluginrows:kenny/uuid#b"])
        f.session.moveSelection(by: 1)
        f.session.resultsStale(visible: true)

        f.core.state.withLock { $0.rowKeyCalls = 0 }
        f.session.textChanged("x")
        f.deliver(
            pluginRows(["A", "B"]), blockNo: 11,
            keys: ["pluginrows:kenny/uuid#a", "pluginrows:kenny/uuid#b"])

        #expect(f.session.selection == 0)
        #expect(f.core.state.withLock { $0.rowKeyCalls } == 0)
    }

    @Test func rootAndClipboardRerunsStillClamp() {
        let f = PluginFixture()
        f.controller.show()
        f.session.textChanged("a")
        f.deliver(
            [ResultRow(title: "A", iconKey: "a"), ResultRow(title: "B", iconKey: "b")], blockNo: 1,
            keys: ["apps:a", "apps:b"])
        f.session.moveSelection(by: 1)
        f.core.state.withLock { $0.rowKeyCalls = 0 }
        f.session.resultsStale(visible: true)
        f.deliver(
            [ResultRow(title: "B", iconKey: "b"), ResultRow(title: "A", iconKey: "a")], blockNo: 2,
            keys: ["apps:b", "apps:a"])
        #expect(f.session.selection == 1)
        #expect(f.core.state.withLock { $0.rowKeyCalls } == 0)

        f.controller.enterClipboardScope()
        f.deliver(
            [ResultRow(title: "C1", iconKey: "c1"), ResultRow(title: "C2", iconKey: "c2")], blockNo: 3,
            keys: ["clipboard:1", "clipboard:2"])
        f.session.moveSelection(by: 1)
        f.session.resultsStale(visible: true)
        f.deliver(
            [ResultRow(title: "C2", iconKey: "c2"), ResultRow(title: "C1", iconKey: "c1")], blockNo: 4,
            keys: ["clipboard:2", "clipboard:1"])
        #expect(f.session.selection == 1)
        #expect(f.core.state.withLock { $0.rowKeyCalls } == 0)
    }

    @Test func multiCommandScopeResolvesBasePluginStatusNameAndFollowUpAction() {
        let palettePlugin = InstalledPlugin(
            state: .ready, id: "flash/color-palette", name: "Color Palette Studio", detail: "")
        let f = PluginFixture(plugins: [palettePlugin])
        f.controller.enterPluginScope("flash/color-palette#palette-scale")

        #expect(LauncherController.basePluginId("flash/color-palette#palette-scale") == "flash/color-palette")
        #expect(f.session.scope == .plugin("flash/color-palette#palette-scale"))
        #expect(f.session.pluginStatus == nil)
        #expect(!f.session.rowsCovered)
        #expect(f.controller.content.field.placeholderAttributedString?.string == "Search Color Palette Studio")

        // Follow-up actions arriving with the base plugin id still match the active command scope.
        f.controller.performPluginAction(.setQuery("#635845"), from: "flash/color-palette")
        #expect(f.controller.content.field.stringValue == "#635845")
    }
}
