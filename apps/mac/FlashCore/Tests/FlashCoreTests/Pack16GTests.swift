import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct Pack16GTests {
    @Test func constantsMatchHeader() {
        #expect(Core.Features.pack16G.rawValue == 0)
        #expect(Core.Features.pack16G.flags2 == UInt64(FLASH_CONFIG_FLAG2_PACK16_G))
        #expect(Core.Features.pack16G.flags2 == 32768)
        #expect(SearchScope.imageTools.rawValue == FLASH_SCOPE_IMAGE_TOOLS.rawValue)
        #expect(SearchScope.imageTools.rawValue == 65)
        #expect(FLASH_PLUGIN_IMAGE_TOOLS == 77)
    }

    @Test func imageToolsScopeAndFlagGatingRoundtrip() async throws {
        let dir = testDataDirectory("pack16g-roundtrip")
        let imgURL = dir.appendingPathComponent("sample.png")
        try Data("png".utf8).write(to: imgURL)

        let events = EventLog()
        let core = try Core(dataDirectory: dir, features: [.fileSelection, .pack16G]) { events.record($0) }

        try core.setFileSelection([FileSelectionRecord(path: imgURL.path)])
        let q = try core.search("resize 800x600", scope: .imageTools)
        let block = try await events.block(q)
        try #require(block.count == 1)
        #expect(try block.record(at: 0).title == "Resize to 800x600")

        let action = try core.activate(queryNo: q, blockNo: block.blockNo, row: 0, pick: .primary)
        if case .runProgram(let payload) = action {
            #expect(payload.hasPrefix("image_tools:"))
            #expect(payload.contains("sample_800x600.png"))
        } else {
            Issue.record("expected runProgram for image tools row, got \(action)")
        }

        // Feature flag off refuses the scope.
        let offDir = testDataDirectory("pack16g-off")
        let offEvents = EventLog()
        let offCore = try Core(dataDirectory: offDir, features: []) { offEvents.record($0) }
        do {
            _ = try offCore.search("", scope: .imageTools)
            Issue.record("expected invalidArgument when pack16G feature bit is off")
        } catch {
            #expect(error.kind == .invalidArgument)
        }
    }
}
