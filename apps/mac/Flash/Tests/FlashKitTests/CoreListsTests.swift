import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// A real core driven through a `SearchSession` to single rows, for the lists it gives them.
@MainActor
private final class CoreRows {
    let core: Core
    let session: SearchSession
    let box = SessionBox()
    let scratch: Scratch

    init(_ name: String) throws {
        scratch = Scratch(name)
        // With the fallback rows, as the app starts its core.
        core = try realCore(scratch, box: box, fallbacks: true)
        session = SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
        box.session = session
        try core.appsSync(try appsSmall())
    }

    /// The list of the row titled `title` among the results of `text`.
    func search(_ text: String, title: String) async throws -> [RowAction] {
        session.textChanged(text)
        let found = await eventually {
            guard let block = self.session.block, block.queryNo == self.session.latestQueryNo else { return false }
            return (0..<block.count).contains { block.row(at: $0)?.title == title }
        }
        #expect(found, "no row titled \(title) for \(text)")
        let block = try #require(session.block)
        let row = try #require((0..<block.count).first { block.row(at: $0)?.title == title })
        return try core.rowActions(queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32(row))
    }

    /// Activates the row titled `title` among the results of `text`, which counts as a use.
    func use(_ text: String, title: String) async throws {
        _ = try await search(text, title: title)
        let block = try #require(session.block)
        let row = try #require((0..<block.count).first { block.row(at: $0)?.title == title })
        _ = try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32(row))
    }

    /// The empty window's lists by item key.
    func home(whatsNew: Bool = false) throws -> [String: [RowAction]] {
        session.clear()
        session.homeRequest = { HomeRequest(showsWhatsNew: whatsNew) }
        session.refreshHome()
        let block = try #require(session.block)
        var lists: [String: [RowAction]] = [:]
        for row in 0..<UInt32(block.count) {
            let key = try core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: row)
            lists[key] = try core.rowActions(queryNo: block.queryNo, blockNo: block.blockNo, row: row)
        }
        return lists
    }

    /// The list of the newest clip in the clipboard scope.
    func clip(_ text: String) async throws -> [RowAction] {
        session.clear()
        try core.clipboardChanged(.text(text), sourceApp: nil)
        try core.flush(timeout: .seconds(10))
        session.enter(.clipboard)
        let found = await eventually { (self.session.block?.count ?? 0) > 0 && self.session.scope == .clipboard }
        #expect(found)
        let block = try #require(session.block)
        defer { session.leaveScope() }
        return try core.rowActions(queryNo: block.queryNo, blockNo: block.blockNo, row: 0)
    }
}

/// The real core's list for every scripted row state, by the name of its `Scripted` list.
@MainActor
func realCoreLists(_ name: String) async throws -> [(String, [RowAction])] {
    let rows = try CoreRows(name)
    let tree = rows.scratch.url.appending(path: "tree")
    try FileManager.default.createDirectory(at: tree, withIntermediateDirectories: true)
    try Data().write(to: tree.appending(path: "quarterly-notes.txt"))
    try FileManager.default.createDirectory(
        at: tree.appending(path: "quarterly-folder"), withIntermediateDirectories: true)
    try rows.core.setSetting("files.roots", "[\"\(tree.path(percentEncoded: false))\"]")
    try rows.core.scanFiles()
    try rows.core.flush(timeout: .seconds(60))
    let link = try rows.core.addQuicklink(name: "Docs", urlTemplate: "https://docs.example.com/{query}")
    _ = try rows.core.addSnippet(name: "Signature", keyword: ";sig", text: "Best wishes")

    var lists: [(String, [RowAction])] = []
    let cold = try rows.home()
    lists.append(("settingsColdStart", try #require(cold["commands:flash.settings"])))
    let notes = try rows.home(whatsNew: true)
    lists.append(("whatsNewAtTop", try #require(notes["commands:flash.whats_new"])))
    lists.append(("appSearch", try await rows.search("safari", title: "Safari")))
    try rows.core.appsChanged(
        added: [AppRecord(stableID: "com.example.Packaged", name: "Packaged Tool", launch: "/x/Packaged.app")],
        removed: [])
    lists.append(("appWithoutFile", try await rows.search("packaged tool", title: "Packaged Tool")))
    lists.append(("commandSearch", try await rows.search("lock screen", title: "Lock Screen")))
    lists.append(("calc", try await rows.search("2+2", title: "4")))
    lists.append(("quicklinkSearch", try await rows.search("docs", title: "Docs")))
    lists.append(("snippet", try await rows.search("signature", title: "Signature")))
    lists.append(("file", try await rows.search("quarterly-notes", title: "quarterly-notes.txt")))
    lists.append(("folder", try await rows.search("quarterly-folder", title: "quarterly-folder")))
    lists.append(("clip", try await rows.clip("an action clip")))
    // A query nothing matches lists only the fallback rows.
    lists.append(("fallbackFiles", try await rows.search("zzqx", title: "Search Files")))
    lists.append(("fallbackClipboard", try await rows.search("zzqx", title: "Clipboard History")))
    try await rows.use("slack", title: "Slack")
    try await rows.use("flash settings", title: "Flash Settings")
    for key in ["apps:com.apple.Safari", "commands:system.lock", "quicklinks:\(link)"] {
        try rows.core.setPin(key)
    }
    let home = try rows.home()
    lists.append(("appPinned", try #require(home["apps:com.apple.Safari"])))
    lists.append(("commandPinned", try #require(home["commands:system.lock"])))
    lists.append(("quicklinkPinned", try #require(home["quicklinks:\(link)"])))
    lists.append(("appSuggested", try #require(home["apps:com.tinyspeck.slackmacgap"])))
    lists.append(("settingsSuggested", try #require(home["commands:flash.settings"])))
    rows.session.clear()
    return lists
}

@MainActor
@Suite struct CoreListsTests {
    // Each list the fake core answers with is the real core's answer for the same row state, so the
    // logic tests never drift from the core's table.
    @Test func scriptedListsMatchTheCore() async throws {
        let scripted: [String: [RowAction]] = [
            "settingsColdStart": Scripted.settingsColdStart, "whatsNewAtTop": Scripted.whatsNewAtTop,
            "appSearch": Scripted.appSearch, "appWithoutFile": Scripted.appWithoutFile,
            "commandSearch": Scripted.commandSearch, "calc": Scripted.calc,
            "quicklinkSearch": Scripted.quicklinkSearch, "snippet": Scripted.snippet, "file": Scripted.file,
            "folder": Scripted.folder,
            "clip": Scripted.clip, "appPinned": Scripted.appPinned, "commandPinned": Scripted.commandPinned,
            "quicklinkPinned": Scripted.quicklinkPinned, "appSuggested": Scripted.appSuggested,
            "settingsSuggested": Scripted.settingsSuggested,
            "fallbackFiles": Scripted.fallback("Search Files"),
            "fallbackClipboard": Scripted.fallback("Open Clipboard History"),
        ]
        let real = try await realCoreLists("scripted-lists")
        #expect(Set(real.map(\.0)) == Set(scripted.keys), "every scripted list is checked")
        for (name, list) in real {
            #expect(list == scripted[name], "\(name)")
        }
    }

    /// The rows the real core puts in the empty window and in root results draw their own symbol,
    /// never the generic ⌘: a key the app has no entry for shows up here by name.
    @Test func everyRootCommandRowHasItsOwnSymbol() async throws {
        let rows = try CoreRows("root-command-symbols")
        var seen: Set<String> = []
        func check(_ block: any RowBlock, _ context: String) {
            for index in 0..<block.count {
                guard let row = block.row(at: index), row.kind == ResultRow.commandKind else { continue }
                seen.insert(row.iconKey)
                #expect(
                    CommandSymbols.ownSymbol(forIconKey: row.iconKey) != nil,
                    "\(context): \(row.title) sends \(row.iconKey), which has no symbol")
            }
        }
        rows.session.clear()
        rows.session.homeRequest = {
            HomeRequest(showsWhatsNew: true, fillRows: UInt32(PanelMetrics.maxVisibleRows), includeRecent: true)
        }
        rows.session.refreshHome()
        check(try #require(rows.session.block), "home")
        for query in ["search snippets", "search quicklinks", "store", "what's new", "clipboard", "paste", "qr"] {
            rows.session.textChanged(query)
            let found = await eventually {
                guard let block = rows.session.block else { return false }
                return block.queryNo == rows.session.latestQueryNo && block.count > 0
            }
            #expect(found, "no rows for \(query)")
            check(try #require(rows.session.block), query)
        }
        for key in ["flash.whats_new", "flash.settings", "clipboard.history"] {
            #expect(seen.contains(key), "\(key) is not a key the core sends; seen: \(seen.sorted())")
        }
    }

    @Test func commandListMatchesTheCore() async throws {
        let scratch = Scratch("command-list-core")
        let box = SessionBox()
        let core = try realCore(scratch, box: box)
        let list = try core.commandList()
        #expect(list == Scripted.commands, "the fake's command list is the core's")
        // Every listed command has a symbol of its own that this macOS can draw.
        for entry in list {
            let symbol = CommandSymbols.symbol(forIconKey: entry.iconKey)
            #expect(CommandSymbols.ownSymbol(forIconKey: entry.iconKey) != nil, "\(entry.iconKey) has no symbol")
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil, "\(symbol)")
        }
        let allScratch = Scratch("command-list-core-all")
        let allCore = try Core(
            dataDirectory: allScratch.url,
            features: [
                .mediaCommands, .appCommands, .hiddenFilesCommand, .darkModeCommand, .processes, .audioDevices, .timers,
                .selectedText,
                .devTools, .colorPicker, .openWindows, .menuItems, .integrations, .shell, .onePassword,
                .bitwarden, .monitor, .ipAddresses, .bluetooth, .wifi,
                .fileSelection, .frontTab, .nowPlaying, .browsers, .browserTabs, .webPanel, .screenshots, .capture,
                .contacts, .calendar, .reminders, .appNotes, .appNoteCreate, .emoji, .smallWins, .notes, .pack16A,
                .pack16B, .pack16C, .pack16D, .pack16E, .pack16F, .pack16G, .pack36A, .pack36B, .pack36C, .pack30A,
                .pack36D,
                .pack36E, .pack30B, .pack36F, .pack30C, .pack30D, .hostTools,
            ],
            randomKey: Array(repeating: 0x42, count: 32)
        ) { _ in }
        try allCore.setSetting("projects.enabled", "true")
        try allCore.setSetting("obsidian.enabled", "true")
        try allCore.setSetting("browsers.enabled", "true")
        try allCore.setSetting("onepassword.enabled", "true")
        try allCore.setSetting("bitwarden.enabled", "true")
        try allCore.setSetting("contacts.enabled", "true")
        try allCore.setSetting("calendar.enabled", "true")
        try allCore.setSetting("reminders.enabled", "true")
        try allCore.setSetting("app_notes.enabled", "true")
        try allCore.appsSync([
            AppRecord(
                stableID: "com.microsoft.VSCode", name: "Visual Studio Code", altNames: [],
                launch: "/Applications/Visual Studio Code.app", iconKey: "", modifiedMs: 0,
                revealPath: "/Applications/Visual Studio Code.app"),
            AppRecord(
                stableID: "md.obsidian", name: "Obsidian", altNames: [],
                launch: "/Applications/Obsidian.app", iconKey: "", modifiedMs: 0,
                revealPath: "/Applications/Obsidian.app"),
        ])
        let allList = try allCore.commandList()
        let coreKeys = Set(allList.map(\.iconKey))
        let mapped = Set(CommandSymbols.byIconKey.keys)
        #expect(mapped == coreKeys, "no symbol for a gone command: \(mapped.symmetricDifference(coreKeys).sorted())")
        for (key, symbol) in CommandSymbols.byRowIconKey {
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil, "\(key) -> \(symbol)")
        }
        // The settings window lists them in the core's order, under the core's titles.
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        #expect(model.commandRows.prefix(list.count).map(\.key) == list.map(\.itemKey))
        #expect(model.commandRows.prefix(list.count).map(\.title) == list.map(\.title))
        #expect(model.title(of: "commands:flash.whats_new") == "What's New in Flash")
        // Each title finds its own command first when typed.
        let session = SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
        session.isExpanded = false
        box.session = session
        for entry in list {
            session.textChanged(entry.title)
            let found = await eventually { session.block?.row(at: 0)?.iconKey == entry.iconKey }
            #expect(found, "\(entry.title) does not find \(entry.iconKey) first")
        }
        session.clear()
    }
}
