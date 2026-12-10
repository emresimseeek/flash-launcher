import FlashCore
import Foundation
import Testing

@Suite("Store bridge")
struct StoreBridgeTests {
    @Test("storeDetail returns typed lines for native entries when store feature is enabled")
    func storeDetailNativeEntry() throws {
        let dir = FileManager.default.temporaryDirectory.appending(path: "flash-store-test-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let core = try Core(
            dataDirectory: dir,
            features: [.store, .integrations, .lookups],
            onEvent: { _ in }
        )
        let lines = try core.storeDetail(itemKey: "store:native.projects")
        #expect(!lines.isEmpty)
        #expect(lines[0].kind == .title)
        #expect(lines[0].text == "Editor Projects")
        #expect(lines[1].kind == .byline)
        #expect(lines[1].text == "Built into Flash")
    }

    @Test("storeDetail rejects calls when store feature bit is off")
    func storeDetailWithoutFlagThrows() throws {
        let dir = FileManager.default.temporaryDirectory.appending(path: "flash-store-noflag-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let core = try Core(dataDirectory: dir, features: [], onEvent: { _ in })
        #expect(throws: FlashError.self) {
            _ = try core.storeDetail(itemKey: "store:native.projects")
        }
    }
}
