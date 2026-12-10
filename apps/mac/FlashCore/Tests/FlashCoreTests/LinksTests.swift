import CFlash
import FlashCore
import FlashTestSupport
import Foundation
import Testing

@Suite("Links wrapper")
struct LinksWrapperTests {
    @Test func linkRecordSizeAndLayoutMatchABI() {
        #expect(MemoryLayout<FlashLinkRecord>.size == 24)
        #expect(MemoryLayout<FlashLinkRecord>.alignment == 4)
        #expect(Core.Features.linkEntries.rawValue == UInt64(FLASH_CONFIG_FLAG_LINK_ENTRIES))
        #expect(RowActionKind.copyLink.rawValue == 39)
    }

    @Test func parseLinkFormatAndItemBlockActivate() throws {
        let dir = Scratch("links")
        let core = try Core(
            dataDirectory: dir.url,
            features: [.linkEntries],
            onEvent: { _ in }
        )

        let link = try core.link(for: "commands:system.lock")
        #expect(link == "flash://item/commands%3Asystem.lock")

        let parsed = try core.parseLink(link)
        #expect(parsed == FlashLink(kind: .item, scope: .root, text: "", itemKey: "commands:system.lock"))

        let search = try core.parseLink("flash://search?text=budget&scope=files")
        #expect(search == FlashLink(kind: .search, scope: .files, text: "budget", itemKey: ""))

        let block = try core.linkItemBlock(itemKey: "commands:system.lock")
        #expect(block.count == 1)
        let actions = try core.rowActions(queryNo: block.queryNo, blockNo: block.blockNo, row: 0)
        #expect(actions.contains { $0.kind == RowActionKind.copyLink })

        let action = try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0, pick: .primary)
        #expect(action == .system("lock"))
    }
}
