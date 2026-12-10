import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct Pack16BTests {
    @Test func constantsMatchHeader() {
        #expect(Core.Features.pack16B.rawValue == 0)
        #expect(Core.Features.pack16B.flags2 == UInt64(FLASH_CONFIG_FLAG2_PACK16_B))
        #expect(Core.Features.pack16B.flags2 == 1024)
        #expect(SearchScope.fileBuffer.rawValue == FLASH_SCOPE_FILE_BUFFER.rawValue)
        #expect(SearchScope.fileBuffer.rawValue == 56)
        #expect(SearchScope.batchRename.rawValue == FLASH_SCOPE_BATCH_RENAME.rawValue)
        #expect(SearchScope.batchRename.rawValue == 57)
        #expect(FLASH_PLUGIN_FILE_BUFFER == 68)
        #expect(FLASH_PLUGIN_BATCH_RENAME == 69)
    }

    @Test func fileBufferBatchRenameAndFlagGatingRoundtrip() async throws {
        let dir = testDataDirectory("pack16b-roundtrip")
        let workDir = dir.appendingPathComponent("work", isDirectory: true)
        try FileManager.default.createDirectory(at: workDir, withIntermediateDirectories: true)
        let f1 = workDir.appendingPathComponent("alpha.txt")
        let f2 = workDir.appendingPathComponent("beta.txt")
        try Data("a".utf8).write(to: f1)
        try Data("b".utf8).write(to: f2)

        let events = EventLog()
        let core = try Core(dataDirectory: dir, features: [.fileSelection, .pack16B]) { events.record($0) }

        // Seed selection and add all to File Buffer via Pick.action4.
        try core.setFileSelection([
            FileSelectionRecord(path: f1.path),
            FileSelectionRecord(path: f2.path),
        ])
        let qSel = try core.search("", scope: .fileSelection)
        let bSel = try await events.block(qSel)
        try #require(bSel.count >= 1)
        let addRes = try core.activate(queryNo: qSel, blockNo: bSel.blockNo, row: 0, pick: .action4)
        #expect(addRes == .showMessage("Added 2 to File Buffer (2 total)"))

        // File Buffer lists bulk actions + both items.
        let qBuf = try core.search("", scope: .fileBuffer)
        let bBuf = try await events.block(qBuf)
        try #require(bBuf.count >= 8)
        #expect(try bBuf.record(at: 1).title == "Copy 2 Paths")

        // Batch Rename template preview + apply + undo.
        let qRen = try core.search("{name}_{n:02}.{ext}", scope: .batchRename)
        let bRen = try await events.block(qRen)
        try #require(bRen.count == 3)
        #expect(try bRen.record(at: 0).title == "Apply Batch Rename (2 files)")
        let applied = try core.activate(queryNo: qRen, blockNo: bRen.blockNo, row: 0, pick: .primary)
        #expect(applied == .showMessage("Renamed 2 files"))
        #expect(FileManager.default.fileExists(atPath: workDir.appendingPathComponent("alpha_01.txt").path))
        #expect(FileManager.default.fileExists(atPath: workDir.appendingPathComponent("beta_02.txt").path))

        let qUndo = try core.search("undo", scope: .batchRename)
        let bUndo = try await events.block(qUndo)
        try #require(bUndo.count == 1)
        let undone = try core.activate(queryNo: qUndo, blockNo: bUndo.blockNo, row: 0, pick: .primary)
        #expect(undone == .showMessage("Undid last batch rename (2 files)"))
        #expect(FileManager.default.fileExists(atPath: f1.path))
        #expect(FileManager.default.fileExists(atPath: f2.path))

        // Feature flag off refuses both scopes.
        let offDir = testDataDirectory("pack16b-off")
        let offEvents = EventLog()
        let offCore = try Core(dataDirectory: offDir, features: []) { offEvents.record($0) }
        for scope in [SearchScope.fileBuffer, .batchRename] {
            do {
                _ = try offCore.search("", scope: scope)
                Issue.record("expected invalidArgument when pack16B feature bit is off for \(scope)")
            } catch {
                #expect(error.kind == .invalidArgument)
            }
        }
    }
}
