import CFlash
import Foundation
import Testing

@testable import FlashCore

private let safari = "apps:com.apple.Safari"
private let slack = "apps:com.tinyspeck.slackmacgap"

private func kinds(_ list: [RowAction]) -> [RowActionKind] {
    list.map(\.kind)
}

private func row(of key: String, in block: ResultBlock, _ core: Core) throws -> UInt32 {
    let found = try (0..<UInt32(block.count)).first {
        try core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: $0) == key
    }
    return try #require(found)
}

@Suite struct ActionsTests {
    @Test func recordSizesMatchTheHeader() {
        #expect(MemoryLayout<FlashRowActionRecord>.size == 36)
        #expect(MemoryLayout<FlashCommandRecord>.size == 32)
        #expect(MemoryLayout<FlashRowActionRecord>.stride == 36)
        #expect(FLASH_LIST_KIND_COMMANDS.rawValue == 7)
        #expect(FLASH_LIST_KIND_ROW_ACTIONS.rawValue == 8)
    }

    @Test func secondVersionSizesMatchTheHeader() {
        #expect(MemoryLayout<FlashAppRecordV2>.size == 104 && MemoryLayout<FlashAppRecordV2>.stride == 104)
        #expect(MemoryLayout<FlashAppRecordV2>.offset(of: \.reveal_path) == 88)
        #expect(MemoryLayout<FlashRowActionRecordV2>.size == 52 && MemoryLayout<FlashRowActionRecordV2>.stride == 52)
        #expect(MemoryLayout<FlashRowActionRecordV2>.offset(of: \.title_with_app) == 36)
        #expect(MemoryLayout<FlashRowActionRecordV2>.offset(of: \.footer_with_app) == 44)
        #expect(MemoryLayout<FlashShortcutRecord>.size == 16)
        #expect(MemoryLayout<FlashShortcutRecord>.offset(of: \.combo) == 8)
        #expect(FLASH_LIST_KIND_SHORTCUTS.rawValue == 9)
        #expect(FLASH_ROW_ACTION_FLAG_DESTRUCTIVE == 2)
    }

    @Test func titlesFillTheFrontAppOnlyWithAName() {
        let paste = RowAction(
            kind: .activate, title: "Paste", footer: "Paste", namesFrontApp: true, titleWithApp: "Paste to {app}",
            footerWithApp: "Paste to {app}")
        #expect(paste.title(frontApp: "TextEdit") == "Paste to TextEdit")
        #expect(paste.footer(frontApp: "TextEdit") == "Paste to TextEdit")
        #expect(paste.title(frontApp: nil) == "Paste" && paste.footer(frontApp: nil) == "Paste")
        #expect(paste.title(frontApp: "{app} Studio") == "Paste to {app} Studio", "a name is put in once, verbatim")
        let plain = RowAction(kind: .activate, title: "Copy", footer: "Copy")
        #expect(plain.title(frontApp: "TextEdit") == "Copy", "no flag, no template")
        let older = RowAction(kind: .activate, title: "Paste", footer: "Paste", namesFrontApp: true)
        #expect(older.title(frontApp: "TextEdit") == "Paste", "a core without templates")
    }

    @Test func clipDeleteIsDestructiveAndThePasteHasTemplates() async throws {
        let (core, log, _) = try commandsCore("actions-destructive")
        try core.clipboardChanged(.text("a destructive clip"))
        try core.flush(timeout: .seconds(5))
        let clipQuery = try core.search("", scope: .clipboard)
        let clips = try await log.block(clipQuery)
        let clip = try core.rowActions(queryNo: clips.queryNo, blockNo: clips.blockNo, row: 0)
        #expect(clip.map(\.isDestructive) == [false, false, true])
        #expect(clip[0].title(frontApp: "TextEdit") == "Paste to TextEdit")
        #expect(clip[0].title(frontApp: nil) == "Paste")
        #expect(clip[1].titleWithApp.isEmpty && clip[2].titleWithApp.isEmpty)
    }

    @Test func rowActionShortcutsThroughTheRealCore() throws {
        let (core, _, _) = try commandsCore("actions-shortcuts")
        let list = try core.rowActionShortcuts()
        let combos = list.map(\.combo)
        #expect(combos == combos.sorted() && Set(combos).count == combos.count)
        #expect(list.allSatisfy { $0.shortcut.hasPrimary || $0.shortcut.hasShift || $0.shortcut.hasAlt }, "no bare key")
        for combo in ["cmd+Enter", "shift+cmd+KeyP", "shift+cmd+KeyH", "shift+cmd+KeyC", "alt+cmd+ArrowUp"] {
            #expect(combos.contains(combo), "\(combo)")
        }
        let pin = try #require(list.first { $0.combo == "shift+cmd+KeyP" })
        #expect(pin.shortcut == Shortcut(.letter("P"), hasPrimary: true, hasShift: true))
    }

    @Test func appAlternateRevealsTheBundleOrOpensWithoutOne() async throws {
        let (core, log, _) = try commandsCore("actions-reveal")
        let (n, found) = try await rows(core, log, "safari")
        let app = try #require(found.firstIndex { $0.title == "Safari" })
        #expect(
            try core.activate(queryNo: n.queryNo, blockNo: n.blockNo, row: UInt32(app), pick: .alternate)
                == .revealFile("/Applications/Safari.app"))
        try core.appsSync([AppRecord(stableID: "com.example.Packaged", name: "Packaged Tool", launch: "/x/P.app")])
        let (p, packaged) = try await rows(core, log, "packaged tool")
        let tool = try #require(packaged.firstIndex { $0.title == "Packaged Tool" })
        #expect(
            try core.activate(queryNo: p.queryNo, blockNo: p.blockNo, row: UInt32(tool), pick: .alternate)
                == .openApp("/x/P.app"))
        let list = try core.rowActions(queryNo: p.queryNo, blockNo: p.blockNo, row: UInt32(tool))
        #expect(kinds(list) == [.activate, .pin, .addAlias, .setHotkey, .copyName], "no reveal entry")
    }

    @Test func kindNumbersAreTheHeaders() {
        let pairs: [(RowActionKind, UInt32)] = [
            (.activate, FLASH_ROW_ACTION_KIND_ACTIVATE.rawValue), (.pin, FLASH_ROW_ACTION_KIND_PIN.rawValue),
            (.unpin, FLASH_ROW_ACTION_KIND_UNPIN.rawValue),
            (.hideSuggestion, FLASH_ROW_ACTION_KIND_HIDE_SUGGESTION.rawValue),
            (.moveUp, FLASH_ROW_ACTION_KIND_MOVE_UP.rawValue), (.moveDown, FLASH_ROW_ACTION_KIND_MOVE_DOWN.rawValue),
            (.addAlias, FLASH_ROW_ACTION_KIND_ADD_ALIAS.rawValue),
            (.setHotkey, FLASH_ROW_ACTION_KIND_SET_HOTKEY.rawValue),
            (.editQuicklink, FLASH_ROW_ACTION_KIND_EDIT_QUICKLINK.rawValue),
            (.copyName, FLASH_ROW_ACTION_KIND_COPY_NAME.rawValue),
            (.deleteClip, FLASH_ROW_ACTION_KIND_DELETE_CLIP.rawValue),
            (.dismissWhatsNew, FLASH_ROW_ACTION_KIND_DISMISS_WHATS_NEW.rawValue),
            (.quickLook, FLASH_ROW_ACTION_KIND_QUICK_LOOK.rawValue),
            (.copyPath, FLASH_ROW_ACTION_KIND_COPY_PATH.rawValue),
        ]
        for (kind, raw) in pairs {
            #expect(kind.rawValue == raw)
        }
        #expect(ShortcutKey(code: 0) == nil)
        #expect(ShortcutKey(code: 5) == .arrowLeft)
        #expect(ShortcutKey(code: 9) == .tab)
        #expect(ShortcutKey(code: 10) == .space)
        #expect(ShortcutKey(code: 11) == nil, "an unknown key gives no shortcut")
        #expect(ShortcutKey(code: 53) == .digit(5))
        #expect(ShortcutKey(code: 80) == .letter("P"))
        #expect(ShortcutKey(code: UInt32(FLASH_SHORTCUT_KEY_F1)) == .function(1))
    }

    @Test func rowActionsThroughTheRealCore() async throws {
        let (core, log, _) = try commandsCore("actions-real")
        let (n, found) = try await rows(core, log, "safari")
        let app = try #require(found.firstIndex { $0.title == "Safari" })
        let list = try core.rowActions(queryNo: n.queryNo, blockNo: n.blockNo, row: UInt32(app))
        #expect(kinds(list) == [.activate, .activate, .pin, .addAlias, .setHotkey, .copyName])
        #expect(list[0].pick == .primary && list[0].shortcut == Shortcut(.enter) && !list[0].footer.isEmpty)
        #expect(list[1].pick == .alternate && list[1].shortcut == Shortcut(.enter, hasPrimary: true))
        #expect(list[2].shortcut == Shortcut(.letter("P"), hasPrimary: true, hasShift: true) && list[2].footer.isEmpty)
        #expect(list[5].shortcut == Shortcut(.letter("C"), hasPrimary: true, hasShift: true))

        let (c, calc) = try await rows(core, log, "2+2")
        let answer = try #require(calc.firstIndex { $0.title == "4" })
        let copy = try core.rowActions(queryNo: c.queryNo, blockNo: c.blockNo, row: UInt32(answer))
        #expect(copy.map(\.pick) == [.primary, .alternate])
        #expect(kinds(copy) == [.activate, .activate])

        let link = try core.addQuicklink(name: "Docs", urlTemplate: "https://docs.example.com/{query}")
        let (q, links) = try await rows(core, log, "docs")
        let docs = try #require(links.firstIndex { $0.title == "Docs" })
        #expect(
            kinds(try core.rowActions(queryNo: q.queryNo, blockNo: q.blockNo, row: UInt32(docs)))
                == [.activate, .pin, .editQuicklink])
        #expect(link > 0)

        _ = try core.addSnippet(name: "Signature", keyword: ";sig", text: "Best wishes")
        let (s, snippets) = try await rows(core, log, "signature")
        let snippet = try #require(snippets.firstIndex { $0.title == "Signature" })
        #expect(kinds(try core.rowActions(queryNo: s.queryNo, blockNo: s.blockNo, row: UInt32(snippet))) == [.activate])

        try core.clipboardChanged(.text("an action clip"))
        try core.flush(timeout: .seconds(5))
        let clipQuery = try core.search("", scope: .clipboard)
        let clips = try await log.block(clipQuery)
        let clip = try core.rowActions(queryNo: clips.queryNo, blockNo: clips.blockNo, row: 0)
        #expect(kinds(clip) == [.activate, .activate, .deleteClip])
        #expect(clip[0].namesFrontApp && !clip[1].namesFrontApp)
        #expect(clip[2].shortcut == Shortcut(.backspace, hasPrimary: true))

        let (pick, picked) = try await rows(core, log, "slack")
        let slackRow = try #require(picked.firstIndex { $0.title == "Slack" })
        _ = try core.activate(queryNo: pick.queryNo, blockNo: pick.blockNo, row: UInt32(slackRow))
        try core.setPin(safari)
        let (home, sections) = try core.home()
        #expect(sections == HomeSections(flashRows: 0, pinned: 1, suggested: 1))
        let pinned = try core.rowActions(
            queryNo: home.queryNo, blockNo: home.blockNo, row: try row(of: safari, in: home, core))
        #expect(kinds(pinned) == [.activate, .activate, .unpin, .addAlias, .setHotkey, .copyName, .moveUp, .moveDown])
        #expect(pinned[6].shortcut == Shortcut(.arrowUp, hasPrimary: true, hasAlt: true))
        let suggested = try core.rowActions(
            queryNo: home.queryNo, blockNo: home.blockNo, row: try row(of: slack, in: home, core))
        #expect(kinds(suggested) == [.activate, .activate, .pin, .hideSuggestion, .addAlias, .setHotkey, .copyName])
    }

    @Test func commandListThroughTheRealCore() async throws {
        let (core, log, _) = try commandsCore("actions-commands")
        let (n, _) = try await rows(core, log, "safari")
        let list = try core.commandList()
        #expect(list.count == 15)
        #expect(list.first?.itemKey == "commands:system.lock")
        #expect(list.last?.itemKey == "commands:files.search")
        for entry in list {
            #expect(entry.itemKey == "commands:\(entry.iconKey)")
            #expect(!entry.title.isEmpty)
        }
        let whatsNew = try #require(list.first { $0.iconKey == "flash.whats_new" })
        #expect(whatsNew.title == "What's New in Flash")
        #expect(whatsNew.accessory == "Release notes")
        #expect(
            try core.rowItemKey(queryNo: n.queryNo, blockNo: n.blockNo, row: 0) == safari, "the block still resolves")
    }

    @Test func staleQueryIsNotFound() async throws {
        let (core, log, _) = try commandsCore("actions-stale")
        let (old, _) = try await rows(core, log, "safari")
        let (now, found) = try await rows(core, log, "slack")
        let stale = #expect(throws: FlashError.self) {
            try core.rowActions(queryNo: old.queryNo, blockNo: old.blockNo, row: 0)
        }
        #expect(stale?.kind == .notFound)
        let past = #expect(throws: FlashError.self) {
            try core.rowActions(queryNo: now.queryNo, blockNo: now.blockNo, row: UInt32(found.count))
        }
        #expect(past?.kind == .invalidArgument)
    }
}
