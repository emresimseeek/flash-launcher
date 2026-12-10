import CFlash
import Foundation
import Synchronization
import Testing

@testable import FlashCore

@Suite(.serialized) struct NavigationTests {
    @Test func openWindowsFeedAndSearchRoundTrip() throws {
        let dir = testDataDirectory("swift-open-windows")
        let sem = DispatchSemaphore(value: 0)
        let latest = Mutex<ResultBlock?>(nil)
        let core = try Core(dataDirectory: dir, features: [.openWindows]) { event in
            if case .results(let block) = event {
                latest.withLock { $0 = block }
                sem.signal()
            }
        }
        #expect(Core.Features.openWindows.rawValue == UInt64(FLASH_CONFIG_FLAG_OPEN_WINDOWS))
        #expect(MemoryLayout<FlashOpenWindowRecord>.stride == 72)

        try core.setOpenWindows([
            OpenWindowRecord(
                token: "w1",
                title: "Budget 2026",
                appName: "Numbers",
                iconKey: "com.apple.iWork.Numbers",
                flags: [.canMinimize, .canClose, .canFullScreen, .canHideApp]
            )
        ])
        let qno = try core.search("", scope: .openWindows)
        #expect(sem.wait(timeout: .now() + .seconds(2)) == .success)
        let block = try #require(latest.withLock { $0 })
        #expect(block.queryNo == qno)
        #expect(block.count == 1)
        let row = try block.record(at: 0)
        #expect(row.kind == UInt16(FLASH_RECORD_KIND_WINDOW.rawValue))
        #expect(row.title == "Budget 2026")
        #expect(row.subtitle == "Numbers")
        #expect(row.iconKey == "com.apple.iWork.Numbers")

        let actions = try core.rowActions(queryNo: qno, blockNo: block.blockNo, row: 0)
        let kinds = actions.map(\.kind)
        #expect(kinds.contains(.minimizeWindow))
        #expect(kinds.contains(.fullScreenWindow))
        #expect(kinds.contains(.closeWindow))
        #expect(kinds.contains(.hideApp))

        let action = try core.activate(queryNo: qno, blockNo: block.blockNo, row: 0)
        #expect(action == .focusWindow("w1"))

        try core.setOpenWindows([])
    }

    @Test func menuItemsFeedAndSearchRoundTrip() throws {
        let dir = testDataDirectory("swift-menu-items")
        let sem = DispatchSemaphore(value: 0)
        let latest = Mutex<ResultBlock?>(nil)
        let core = try Core(dataDirectory: dir, features: [.menuItems]) { event in
            if case .results(let block) = event {
                latest.withLock { $0 = block }
                sem.signal()
            }
        }
        #expect(Core.Features.menuItems.rawValue == UInt64(FLASH_CONFIG_FLAG_MENU_ITEMS))
        #expect(MemoryLayout<FlashMenuItemRecord>.stride == 56)

        try core.setMenuItems(
            iconKey: "com.apple.TextEdit",
            [
                MenuItemRecord(token: "m0", title: "Edit", flags: [.submenu]),
                MenuItemRecord(token: "m1", title: "Find", parent: 0, flags: [.submenu]),
                MenuItemRecord(token: "m2", title: "Find\u{2026}", shortcut: "\u{2318}F", parent: 1, flags: [.checked]),
            ]
        )
        let qno = try core.search("edit find", scope: .menuItems)
        #expect(sem.wait(timeout: .now() + .seconds(2)) == .success)
        let block = try #require(latest.withLock { $0 })
        #expect(block.queryNo == qno)
        #expect(block.count == 1)
        let row = try block.record(at: 0)
        #expect(row.kind == UInt16(FLASH_RECORD_KIND_MENU_ITEM.rawValue))
        #expect(row.title == "Find\u{2026}")
        #expect(row.subtitle == "Edit \u{203a} Find")
        #expect(row.accessory == "\u{2713} \u{2318}F")
        #expect(row.iconKey == "com.apple.TextEdit")

        let action = try core.activate(queryNo: qno, blockNo: block.blockNo, row: 0)
        #expect(action == .pressMenuItem("m2"))

        try core.setMenuItems(iconKey: "", [])
    }
}
