import CFlash
import FlashCore
import FlashTestSupport
import Foundation
import Testing

@Suite("DevTools")
struct DevToolsTests {
    private static let testKey: [UInt8] = [
        0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87,
        0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f,
        0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88,
        0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
    ]

    @Test func flashConfigLayoutMatchesABI() {
        #expect(MemoryLayout<FlashConfig>.size == 120)
        #expect(MemoryLayout<FlashConfig>.offset(of: \.random_key) == 72)
        #expect(MemoryLayout<FlashConfig>.offset(of: \.flags2) == 112)
    }

    @Test func devToolsRequiresNonZeroKey() throws {
        let dir = heldDirectory("swift-devtools-key-req")
        #expect(throws: FlashError.self) {
            _ = try Core(dataDirectory: dir, features: [.devTools], onEvent: { _ in })
        }
        #expect(throws: FlashError.self) {
            _ = try Core(
                dataDirectory: dir, features: [.devTools],
                randomKey: Array(repeating: 0, count: 32), onEvent: { _ in })
        }
        let core = try Core(
            dataDirectory: dir, features: [.devTools], randomKey: Self.testKey, onEvent: { _ in })
        _ = core
    }

    @Test func colorPickedFormatsHex() throws {
        let dir = heldDirectory("swift-devtools-pick")
        let core = try Core(dataDirectory: dir, features: [.colorPicker], onEvent: { _ in })
        #expect(try core.colorPicked(rgba: 0x3B82_F6FF) == .copyText("#3b82f6"))
        #expect(try core.colorPicked(rgba: 0x3B82_F680) == .copyText("#3b82f680"))
    }
}
