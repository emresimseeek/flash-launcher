import CFlash
import FlashCore
import Foundation
import Testing

@Suite
struct WrapperTypesTests {
    @Test
    func blockHeaderAndRecordSizesMatchTheHeader() {
        #expect(MemoryLayout<FlashResultHeader>.size == 32)
        #expect(MemoryLayout<FlashResultRecord>.size == 52)
        #expect(MemoryLayout<FlashListHeader>.size == 24)
    }

    @Test
    func coreLimitsMatchTheHeader() {
        #expect(CoreLimits.appMaxStringBytes == 4096)
        #expect(CoreLimits.appMaxAltNames == 32)
        #expect(CoreLimits.clipMaxTextBytes == 10 * 1024 * 1024)
        #expect(CoreLimits.clipMaxPngBytes == 50 * 1024 * 1024)
        #expect(CoreLimits.clipMaxRichBytes == 10 * 1024 * 1024)
        #expect(CoreLimits.clipMaxPaths == 4096)
        #expect(CoreLimits.clipMaxIdBytes == 4096)
        #expect(CoreLimits.fileBatchMaxChanges == 65_536)
        #expect(CoreLimits.fileBatchMaxTextBytes == 64 * 1024 * 1024)
        #expect(CoreLimits.indexUnreachableKeepDays == 30)
    }

    @Test
    func appRecordsCompareEveryField() {
        let base = AppRecord(
            stableID: "com.example.app", name: "App", altNames: ["Alias"], launch: "/Applications/App.app",
            iconKey: "icon", modifiedMs: 42, revealPath: "/Applications/App.app")
        #expect(base == base)

        var diffID = base
        diffID.stableID = "com.example.other"
        #expect(diffID != base)

        var diffName = base
        diffName.name = "Other"
        #expect(diffName != base)

        var diffAlt = base
        diffAlt.altNames = ["Other"]
        #expect(diffAlt != base)

        var diffLaunch = base
        diffLaunch.launch = "/Applications/Other.app"
        #expect(diffLaunch != base)

        var diffIcon = base
        diffIcon.iconKey = "other"
        #expect(diffIcon != base)

        var diffModified = base
        diffModified.modifiedMs = 99
        #expect(diffModified != base)

        var diffReveal = base
        diffReveal.revealPath = "/Applications/Other.app"
        #expect(diffReveal != base)
    }

    @Test
    func aSnippetBuiltThroughItsInitMatchesTheCore() throws {
        let scratch = Scratch("snippet-init")
        let core = try Core(dataDirectory: scratch.url) { _ in }
        let id = try core.addSnippet(name: "Greeting", keyword: ";hi", text: "Hello there")
        let listed = try core.snippets()
        let built = Snippet(id: id, name: "Greeting", keyword: ";hi", text: "Hello there", isDisabled: false)
        #expect(listed == [built])
    }

    @Test
    func indexStatusCarriesTheRawStateAndFlags() throws {
        let scratch = Scratch("index-raw")
        let core = try Core(dataDirectory: scratch.url) { _ in }
        try core.flush(timeout: .seconds(5))
        let status = try core.indexStatus()
        #expect(status.rawState == FLASH_INDEX_STATE_EMPTY.rawValue)
        #expect(status.rawFlags == 0)

        let manual = IndexStatus(
            state: .ready, isStale: true, wasDiscarded: true, isTruncated: true, isUnreachable: true)
        #expect(manual.rawState == FLASH_INDEX_STATE_READY.rawValue)
        let expectedFlags =
            UInt32(FLASH_INDEX_FLAG_STALE)
            | UInt32(FLASH_INDEX_FLAG_DISCARDED)
            | UInt32(FLASH_INDEX_FLAG_TRUNCATED)
            | UInt32(FLASH_INDEX_FLAG_UNREACHABLE)
        #expect(manual.rawFlags == expectedFlags)
    }
}
