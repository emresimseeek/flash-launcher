import CFlash
import Foundation
import Synchronization
import Testing

@testable import FlashCore

@Suite(.serialized) struct BrowsersTests {
    @Test func constantsMatchHeader() {
        #expect(Core.Features.browsers.rawValue == UInt64(FLASH_CONFIG_FLAG_BROWSERS))
        #expect(Core.Features.browserTabs.rawValue == UInt64(FLASH_CONFIG_FLAG_BROWSER_TABS))
        #expect(RowActionKind.copyUrl.rawValue == FLASH_ROW_ACTION_KIND_COPY_URL.rawValue)
        #expect(SearchScope.browserHistory.rawValue == FLASH_SCOPE_BROWSER_HISTORY.rawValue)
        #expect(SearchScope.bookmarks.rawValue == FLASH_SCOPE_BOOKMARKS.rawValue)
        #expect(SearchScope.browserTabs.rawValue == FLASH_SCOPE_BROWSER_TABS.rawValue)
        #expect(BookmarkSource.safari.rawValue == FLASH_BOOKMARK_SOURCE_SAFARI.rawValue)
        #expect(BrowserTabsState.listed.rawValue == FLASH_BROWSER_TABS_STATE_LISTED.rawValue)
        #expect(BrowserTabsState.failed.rawValue == FLASH_BROWSER_TABS_STATE_FAILED.rawValue)
        #expect(BrowserTabFlags.active.rawValue == UInt32(FLASH_BROWSER_TAB_FLAG_ACTIVE))
        #expect(BrowserTabFlags.frontWindow.rawValue == UInt32(FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW))
        #expect(BrowserFlags.canReload.rawValue == UInt32(FLASH_BROWSER_FLAG_CAN_RELOAD))
        #expect(MemoryLayout<FlashBrowserTab>.stride == 88)
        #expect(MemoryLayout<FlashBrowserState>.stride == 24)
        #expect(MemoryLayout<FlashBrowserTabsFeed>.stride == 32)
    }

    @Test func bookmarksSupplyRoundTripAndRefusals() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-browsers-supply-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let core = try Core(dataDirectory: dir, features: [.browsers]) { _ in }
        try core.bookmarksSupply(source: .safari, records: [])
        try core.bookmarksSupply(
            source: .safari,
            records: [
                BookmarkRecord(
                    id: "saf-1",
                    title: "Apple Developer",
                    url: "https://developer.apple.com/",
                    folder: "Reading List"
                )
            ]
        )

        #expect(throws: FlashError.self) {
            try core.bookmarksSupply(
                source: .safari,
                records: [BookmarkRecord(id: "", title: "Bad", url: "https://example.com/", folder: "")]
            )
        }
    }

    @Test func browserTabsRoundTripAndAddressBarUrl() throws {
        let dir = testDataDirectory("swift-browser-tabs")
        let sem = DispatchSemaphore(value: 0)
        let latest = Mutex<ResultBlock?>(nil)
        let core = try Core(dataDirectory: dir, features: [.browsers, .browserTabs]) { event in
            if case .results(let block) = event {
                latest.withLock { $0 = block }
                sem.signal()
            }
        }
        try core.scopeShown(.browserTabs)
        try core.setBrowserTabs(
            tabs: [
                BrowserTabRecord(
                    app: "com.apple.Safari",
                    window: "42",
                    tab: "2",
                    title: "Apple",
                    url: "https://apple.com/",
                    flags: [.frontWindow, .active]
                )
            ],
            states: [
                BrowserStateRecord(app: "com.apple.Safari", state: .listed, flags: [])
            ]
        )

        let q = try core.search("", scope: .browserTabs)
        #expect(sem.wait(timeout: .now() + .seconds(2)) == .success)
        let block = try #require(latest.withLock { $0 })
        #expect(block.queryNo == q)
        #expect(block.count == 1)
        let row = try block.record(at: 0)
        #expect(row.kind == UInt16(FLASH_RECORD_KIND_TAB.rawValue))
        let action = try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0, pick: .primary)
        #expect(action == .browserTab("switch\ncom.apple.Safari\n42\n2\nhttps://apple.com/"))

        try core.setBrowserTabs(tabs: [], states: [])
        try core.scopeLeft(.browserTabs)

        #expect(throws: FlashError.self) {
            try core.setBrowserTabs(
                tabs: [
                    BrowserTabRecord(
                        app: "", window: "1", tab: "1", title: "Bad", url: "https://example.com/", flags: []
                    )
                ],
                states: []
            )
        }

        #expect(try core.addressBarUrl("github.com/x") == "https://github.com/x")
        do {
            _ = try core.addressBarUrl("search words")
            Issue.record("expected .notFound error")
        } catch let err {
            #expect(err.kind == .notFound)
        }
    }
}
