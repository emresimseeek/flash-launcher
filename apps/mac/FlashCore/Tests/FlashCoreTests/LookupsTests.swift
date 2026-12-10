import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite(.serialized) @MainActor struct LookupsTests {
    @Test func retiredLookupExportsStaySafeNoOpsAndScopesFail() throws {
        let dir = testDataDirectory("lookups-roundtrip")
        let core = try Core(
            dataDirectory: dir,
            features: [.lookups],
            onEvent: { _ in }
        )
        #expect(Core.Features.lookups.rawValue == UInt64(FLASH_CONFIG_FLAG_LOOKUPS))

        try core.lookupAnswer(
            LookupAnswer(
                kind: .define,
                status: .ok,
                source: "serendipity",
                result: "happy chance",
                term: "serendipity"
            )
        )
        try core.clearLookups()

        #expect(throws: FlashError.self) {
            _ = try core.search("serendipity", scope: .define)
        }
        #expect(throws: FlashError.self) {
            _ = try core.search("hello", scope: .translate)
        }
    }
}
