import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct ProgramsTests {
    @Test @MainActor func appleShortcutsRefreshSearchAndRunThroughFakeHook() async throws {
        let dir = Scratch("programs-fake")
        let log = EventLog()
        let core = try Core(
            dataDirectory: dir.url,
            features: [.appleShortcuts],
            onEvent: { log.record($0) }
        )

        let uuid1 = "11111111-1111-1111-1111-111111111111"
        let uuid2 = "22222222-2222-2222-2222-222222222222"
        let fixture = Data("Fixture One (\(uuid1))\nFixture Two (\(uuid2))\n".utf8)
        try core.testSetAppleShortcutsFake(fixture)
        try core.refreshAppleShortcuts()
        try await log.stale()

        let queryNo = try core.search("fixture one")
        let block = try await log.block(queryNo)
        #expect(block.count == 1)
        let row = try block.record(at: 0)
        #expect(row.title == "Fixture One")
        #expect(row.kind == UInt16(FLASH_RECORD_KIND_APPLE_SHORTCUT.rawValue))

        let action = try core.activate(queryNo: queryNo, blockNo: block.blockNo, row: 0)
        #expect(action == .runProgram("apple_shortcuts:\(uuid1)"))

        let runID = try core.runProgram("apple_shortcuts:\(uuid1)")
        let done = try #require(
            await log.next { event -> ProgramDone? in
                if case .programDone(let d) = event, d.runID == runID { return d }
                return nil
            })
        #expect(done.outcome == .exited)
        #expect(done.exitCode == 0)
        #expect(done.plugin == UInt32(FLASH_PLUGIN_APPLE_SHORTCUTS))

        try core.cancelProgram("apple_shortcuts:\(uuid1)")
    }
}
