import CFlash
import Foundation
import Testing

@testable import FlashCore

/// A core whose root blocks end with the fallback rows.
private func fallbacksCore(_ name: String) throws -> (Core, EventLog) {
    let log = EventLog()
    let core = try Core(dataDirectory: testDataDirectory(name), decimalSeparator: .dot, fallbacks: true) { event in
        log.record(event)
    }
    try core.appsSync(commandApps)
    return (core, log)
}

@Suite struct FallbacksTests {
    @Test func theNewStructsHaveTheirBridgeSizes() {
        #expect(MemoryLayout<FlashConfig>.size == 120)
        #expect(MemoryLayout<CFlash.FlashHomeRequest>.size == 16)
        #expect(MemoryLayout<CFlash.FlashHomeSections>.size == 36)
        #expect(MemoryLayout<CFlash.FlashBlockSections>.size == 20)
        #expect(MemoryLayout<FlashFallbackRecord>.size == 24)
        #expect(FLASH_PLUGIN_FALLBACKS == 8)
        #expect(FLASH_ACTION_KIND_SEARCH_LIST.rawValue == 13)
        #expect(FLASH_LIST_KIND_FALLBACKS.rawValue == 11)
        #expect(FLASH_CONFIG_FLAG_FALLBACKS == 1)
        #expect(FLASH_CONFIG_FLAG_SEED_WEB_SEARCHES == 2)
        #expect(FLASH_FALLBACK_EDIT_MOVE.rawValue == 0)
        #expect(FLASH_FALLBACK_EDIT_REMOVE.rawValue == 1)
        #expect(FLASH_FALLBACK_EDIT_ADD.rawValue == 2)
    }

    @Test func aRootBlockEndsWithTheFallbackSection() async throws {
        let (core, log) = try fallbacksCore("fallbacks-section")
        let (block, rows) = try await rows(core, log, "zq")
        #expect(rows.map(\.title) == ["Search Files", "Clipboard History"])
        #expect(rows.allSatisfy { $0.plugin == UInt16(FLASH_PLUGIN_FALLBACKS) })
        let parts = try core.blockSections(queryNo: block.queryNo, blockNo: block.blockNo)
        #expect(parts == BlockSections(results: 0, files: 0, fallbacks: 2))
        #expect(
            try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0)
                == .searchList(list: "files", text: "zq"))
        #expect(
            try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 1)
                == .searchList(list: "clipboard", text: "zq"))
    }

    @Test func aSupersededBlockHasNoSections() async throws {
        let (core, log) = try fallbacksCore("fallbacks-superseded")
        let (old, _) = try await rows(core, log, "zq")
        _ = try await rows(core, log, "zqx")
        let gone = #expect(throws: FlashError.self) {
            _ = try core.blockSections(queryNo: old.queryNo, blockNo: old.blockNo)
        }
        #expect(gone?.kind == .notFound)
    }

    @Test func anEmptyWindowBlockHasNoSearchSections() throws {
        let (core, _) = try fallbacksCore("fallbacks-home-sections")
        let (home, _) = try core.home()
        let refused = #expect(throws: FlashError.self) {
            _ = try core.blockSections(queryNo: home.queryNo, blockNo: home.blockNo)
        }
        #expect(refused?.kind == .invalidArgument)
    }

    @Test func editsMoveRemoveAndAddBackAnEntry() throws {
        let (core, _, _) = try commandsCore("fallbacks-edit")
        let id = try core.addQuicklink(name: "Web", urlTemplate: "https://web.test/?q={query}")
        let web = "quicklinks:\(id)"
        func shown() throws -> [String] { try core.fallbackList().filter { !$0.hidden }.map(\.itemKey) }
        try core.editFallback(web, .move(to: 0))
        #expect(try core.setting("fallbacks.order") == "[\"\(web)\"]")
        #expect(try shown() == [web, "commands:files.search", "commands:clipboard.history"])
        try core.editFallback("commands:files.search", .remove)
        #expect(try core.setting("fallbacks.hidden") == "[\"commands:files.search\"]")
        #expect(try shown() == [web, "commands:clipboard.history"])
        try core.editFallback("commands:files.search", .add)
        try core.editFallback(web, .move(to: .max))
        #expect(try core.setting("fallbacks.order") == "[]")
        #expect(try shown() == ["commands:files.search", "commands:clipboard.history", web])
        let unknown = #expect(throws: FlashError.self) { try core.editFallback("quicklinks:999", .add) }
        #expect(unknown?.kind == .notFound)
        let malformed = #expect(throws: FlashError.self) { try core.editFallback("apps:x", .remove) }
        #expect(malformed?.kind == .invalidArgument)
    }

    @Test func theFallbackListShowsEveryReturnedEdit() throws {
        let (core, _, _) = try commandsCore("fallbacks-list")
        let id = try core.addQuicklink(name: "Web", urlTemplate: "https://web.test/?q={query}")
        let list = try core.fallbackList()
        #expect(list.map(\.itemKey) == ["commands:files.search", "commands:clipboard.history", "quicklinks:\(id)"])
        #expect(list.last?.kind == UInt16(FLASH_RECORD_KIND_QUICKLINK.rawValue))
        #expect(list.allSatisfy { !$0.hidden })
        try core.setSetting("fallbacks.hidden", "[\"commands:files.search\"]")
        let after = try core.fallbackList()
        #expect(
            after.last
                == FallbackEntry(
                    itemKey: "commands:files.search", title: "Search Files",
                    kind: UInt16(FLASH_RECORD_KIND_COMMAND.rawValue), hidden: true))
    }

    @Test func theHomeCommandsNeedFillRows() throws {
        let (core, _, _) = try commandsCore("fallbacks-fill")
        #expect(try core.home().1 == HomeSections(flashRows: 1, pinned: 0, suggested: 0))
        let (block, sections) = try core.home(HomeRequest(fillRows: 8))
        #expect(sections == HomeSections(flashRows: 1, pinned: 0, suggested: 0, commands: 7))
        #expect(block.count == 8)
    }

    @Test func aSearchListSplitsAtTheFirstLineFeed() {
        #expect(
            FlashAction.searchList(arg: "files\nline one\nline two")
                == .searchList(list: "files", text: "line one\nline two"))
        #expect(FlashAction.searchList(arg: "clipboard\n") == .searchList(list: "clipboard", text: ""))
        #expect(FlashAction.searchList(arg: "files") == .searchList(list: "files", text: ""))
    }
}
