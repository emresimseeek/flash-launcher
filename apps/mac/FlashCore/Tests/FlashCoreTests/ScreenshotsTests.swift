import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct ScreenshotsTests {
    private static let pngPrefix = Data([
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
        0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    ])
    private static let heicPrefix = Data("0000ftypheic0000".utf8)

    @Test func constantsMatchHeader() {
        #expect(Core.Features.screenshots.rawValue == UInt64(FLASH_CONFIG_FLAG_SCREENSHOTS))
        #expect(Core.Features.screenshots.rawValue == (UInt64(1) << 58))
        #expect(SearchScope.screenshots.rawValue == FLASH_SCOPE_SCREENSHOTS.rawValue)
        #expect(SearchScope.screenshots.rawValue == 39)
        #expect(FLASH_RECORD_KIND_SCREENSHOT.rawValue == 42)
        #expect(FLASH_PLUGIN_SCREENSHOTS == 50)
        #expect(FLASH_ACTION_KIND_PASTE_IMAGE.rawValue == 61)
        #expect(FLASH_ACTION_KIND_LATEST_SCREENSHOT.rawValue == 62)
    }

    @Test func setScreenshotsSearchActivateAndLatestRoundTrip() async throws {
        let dir = testDataDirectory("screenshots-roundtrip")
        let olderURL = dir.appendingPathComponent("older.png")
        let newerURL = dir.appendingPathComponent("newer.heic")
        try Self.pngPrefix.write(to: olderURL)
        try Self.heicPrefix.write(to: newerURL)

        let events = EventLog()
        let core = try Core(dataDirectory: dir, features: [.screenshots]) { events.record($0) }

        try core.setScreenshots([
            ScreenshotRecord(createdMs: 100, sizeBytes: 16, path: olderURL.path),
            ScreenshotRecord(createdMs: 200, sizeBytes: 16, path: newerURL.path),
        ])
        try await events.stale()

        let queryNo = try core.search("", scope: .screenshots)
        let block = try await events.block(queryNo)
        #expect(block.count == 2)
        let first = try block.record(at: 0)
        #expect(first.kind == UInt16(FLASH_RECORD_KIND_SCREENSHOT.rawValue))
        #expect(first.title == "newer")

        let paste = try core.activate(queryNo: queryNo, blockNo: block.blockNo, row: 0, pick: .primary)
        #expect(paste == .pasteImage(kind: "heic", path: newerURL.path))
        let copy = try core.activate(queryNo: queryNo, blockNo: block.blockNo, row: 1, pick: .alternate)
        #expect(copy == .copyImage(kind: "png", path: olderURL.path))

        let latestPaste = try core.screenshotsLatest(
            [ScreenshotRecord(createdMs: 300, sizeBytes: 16, path: olderURL.path)],
            arg: "paste"
        )
        #expect(latestPaste == .pasteImage(kind: "png", path: olderURL.path))

        try core.setScreenshots([])
        #expect(throws: FlashError.self) {
            try core.setScreenshots([ScreenshotRecord(createdMs: -1, sizeBytes: 16, path: olderURL.path)])
        }
        #expect(throws: FlashError.self) {
            try core.screenshotsLatest([], arg: "paste")
        }
    }
}
