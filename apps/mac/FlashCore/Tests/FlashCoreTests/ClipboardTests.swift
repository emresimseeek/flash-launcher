import CFlash
import Foundation
import Testing

@testable import FlashCore

private let clipKind = UInt16(FLASH_RECORD_KIND_CLIP.rawValue)
private let commandKind = UInt16(FLASH_RECORD_KIND_COMMAND.rawValue)
private let clipboardPlugin = UInt16(FLASH_PLUGIN_CLIPBOARD)
/// A 1x1 PNG.
private let onePixel = Data(
    base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==")!

/// A core on a fake clock that moves one second per copy, so every copy has its own last use.
private final class ClipFixture {
    let core: Core
    let log: EventLog
    let directory: URL
    private var now: Int64 = 1_764_000_000_000

    init(_ name: String) throws {
        directory = testDataDirectory(name)
        (core, log) = try makeCore(at: directory)
        try core.testSetClock(unixMs: now)
    }

    @discardableResult
    func tick() throws -> Int64 {
        now += 1000
        try core.testSetClock(unixMs: now)
        return now
    }

    func copy(_ content: ClipContent, sourceApp: String? = nil) throws {
        try tick()
        try core.clipboardChanged(content, sourceApp: sourceApp)
    }

    func copy(_ text: String) throws {
        try copy(.text(text))
    }

    /// The one block of the empty clipboard query.
    func browse() async throws -> ResultBlock {
        let n = try core.search("", scope: .clipboard)
        return try await log.block(n)
    }

    /// Both blocks of a clipboard query.
    func twoBlocks(_ query: String) async throws -> (UInt64, ResultBlock, ResultBlock) {
        let n = try core.search(query, scope: .clipboard)
        let first = try await log.block(n)
        let second = try await log.block(n)
        return (n, first, second)
    }

    /// True when another block of `queryNo` arrives within a second.
    func anotherBlock(_ queryNo: UInt64) async throws -> Bool {
        let block = try await log.next(within: 1) { event -> ResultBlock? in
            if case .results(let block) = event, block.queryNo == queryNo { return block }
            return nil
        }
        return block != nil
    }

    /// The pasteClip id of row `row` of `block`.
    func id(_ queryNo: UInt64, _ block: ResultBlock, row: UInt32) throws -> String {
        let action = try core.activate(queryNo: queryNo, blockNo: block.blockNo, row: row)
        guard case .pasteClip(let id) = action else {
            throw FlashError(kind: .internal, message: "not a pasteClip action: \(action)")
        }
        return id
    }
}

@Suite struct ClipboardTests {
    @Test func copyClipDecodes() async throws {
        let f = try ClipFixture("clip-copy-decodes")
        try f.copy("alpha")
        let n = try f.core.search("", scope: .clipboard)
        let block = try await f.log.block(n)
        let pasted = try f.id(n, block, row: 0)
        let copied = try f.core.activate(queryNo: n, blockNo: block.blockNo, row: 0, pick: .alternate)
        #expect(copied == .copyClip(pasted))
    }

    @Test func browseShowsTheNewestFirstInOneBlock() async throws {
        let f = try ClipFixture("clip-browse")
        for text in ["alpha", "beta", "gamma"] { try f.copy(text) }
        let n = try f.core.search("", scope: .clipboard)
        let block = try await f.log.block(n)
        #expect(try titles(block) == ["gamma", "beta", "alpha"])
        for row in 0..<block.count {
            let record = try block.record(at: row)
            #expect(record.kind == clipKind)
            #expect(record.plugin == clipboardPlugin)
        }
        #expect(try await !f.anotherBlock(n), "browse is one block")
    }

    @Test func aRepeatCopyIsOneItemWithOneId() async throws {
        let f = try ClipFixture("clip-dedup")
        try f.copy("a1")
        try f.copy("b1")
        try f.copy("a1")
        let n = try f.core.search("", scope: .clipboard)
        let block = try await f.log.block(n)
        #expect(try titles(block) == ["a1", "b1"])
        let first = try f.id(n, block, row: 0)
        try f.tick()
        let (m, again, _) = try await f.twoBlocks("a1")
        #expect(try titles(again).first == "a1")
        #expect(try f.id(m, again, row: 0) == first)
    }

    @Test func turkishFoldingFindsClipsInRamAndOnDisk() async throws {
        let f = try ClipFixture("clip-turkish")
        for text in ["Şeker listesi", "Çağrı merkezi", "ılık su"] { try f.copy(text) }
        for (query, title) in [("seker", "Şeker listesi"), ("cagri", "Çağrı merkezi"), ("ilik", "ılık su")] {
            let (_, first, _) = try await f.twoBlocks(query)
            #expect(try titles(first).first == title, "\(query)")
        }
        try f.core.testSetClipMirrorCap(1)
        try f.core.flush(timeout: .seconds(5))
        for (query, title) in [("seker", "Şeker listesi"), ("cagri", "Çağrı merkezi")] {
            let (_, first, second) = try await f.twoBlocks(query)
            #expect(try !titles(first).contains(title), "\(query) is no longer in RAM")
            #expect(try titles(second).first == title, "\(query) comes from the FTS block")
        }
        let (_, first, _) = try await f.twoBlocks("ilik")
        #expect(try titles(first).first == "ılık su", "the newest stays in RAM")
    }

    @Test func eachBlockOfATwoPhaseQueryPastesWhatItShowed() async throws {
        let f = try ClipFixture("clip-two-blocks")
        try f.copy("alpha old")
        try f.copy("axlxpxhxa new")
        try f.core.testSetClipMirrorCap(1)
        try f.core.flush(timeout: .seconds(5))
        let (n, first, second) = try await f.twoBlocks("alpha")
        #expect(try titles(first) == ["axlxpxhxa new"])
        #expect(try titles(second) == ["alpha old", "axlxpxhxa new"])
        #expect(second.blockNo == first.blockNo + 1)
        let fast = try f.id(n, first, row: 0)
        let slow = try f.id(n, second, row: 0)
        #expect(fast != slow)
        #expect(try f.id(n, second, row: 1) == fast)
        let zero = #expect(throws: FlashError.self) { try f.core.activate(queryNo: n, blockNo: 0, row: 0) }
        #expect(zero?.kind == .notFound)
        _ = try await f.browse()
        let old = #expect(throws: FlashError.self) {
            try f.core.activate(queryNo: n, blockNo: first.blockNo, row: 0)
        }
        #expect(old?.kind == .notFound, "an older query's block no longer resolves")
    }

    @Test func clipReadsEveryFormat() async throws {
        let f = try ClipFixture("clip-get")
        let html = Data("<b>rich</b>".utf8)
        let rtf = Data("{\\rtf1 rich}".utf8)
        try f.copy(.text("rich text", html: html, rtf: rtf))
        try f.copy(.image(png: onePixel))
        try f.copy(.files(["/tmp/a.txt", "/tmp/b.txt"]))
        let browse = try await f.browse()
        // The image title carries the size from its PNG header.
        #expect(try titles(browse) == ["a.txt and 1 more", "Image 1\u{d7}1", "rich text"])
        let n = browse.queryNo
        let files = try f.core.clip(id: try f.id(n, browse, row: 0))
        #expect(files.kind == .files)
        #expect(files.filePaths == ["/tmp/a.txt", "/tmp/b.txt"])
        let image = try f.core.clip(id: try f.id(n, browse, row: 1))
        #expect(image.kind == .image)
        #expect(try Data(contentsOf: URL(filePath: try #require(image.imagePath))) == onePixel)
        let rich = try f.core.clip(id: try f.id(n, browse, row: 2))
        #expect(rich.text == "rich text")
        #expect(try Data(contentsOf: URL(filePath: try #require(rich.htmlPath))) == html)
        #expect(try Data(contentsOf: URL(filePath: try #require(rich.rtfPath))) == rtf)
        #expect(rich.copiedAt <= rich.lastUsedAt)
    }

    @Test func deleteClipRemovesItemAndFile() async throws {
        let f = try ClipFixture("clip-delete")
        try f.copy(.image(png: onePixel))
        let browse = try await f.browse()
        let id = try f.id(browse.queryNo, browse, row: 0)
        let path = try #require(try f.core.clip(id: id).imagePath)
        try f.core.deleteClip(id: id)
        let gone = #expect(throws: FlashError.self) { try f.core.clip(id: id) }
        #expect(gone?.kind == .notFound)
        #expect(!FileManager.default.fileExists(atPath: path))
    }

    @Test func clearClipsRemovesBeforeDateAndAll() async throws {
        let f = try ClipFixture("clip-clear")
        try f.copy("first")
        try f.copy("second")
        let latest = try await f.browse()
        let t2 = try f.core.clip(id: try f.id(latest.queryNo, latest, row: 0)).lastUsedAt
        #expect(try f.core.clearClips(.lastUsedBefore(t2)) == 1)
        #expect(try titles(try await f.browse()) == ["second"])
        #expect(try f.core.clearClips(.all) == 1)
        #expect(try await f.browse().count == 0)
    }

    @Test func ignoredAppsHugeTextsAndBadImagesAreNotKept() async throws {
        let f = try ClipFixture("clip-privacy")
        try f.copy("kept")
        try f.core.setSetting("clipboard.ignored_apps", "[\"com.example.secret\"]")
        try f.copy(.text("a password"), sourceApp: "com.example.secret")
        try f.copy(.text(String(repeating: "x", count: 11 * 1024 * 1024)))
        #expect(try titles(try await f.browse()) == ["kept"])
        let bad = #expect(throws: FlashError.self) {
            try f.core.clipboardChanged(.image(png: Data("GIF89a".utf8)))
        }
        #expect(bad?.kind == .invalidArgument)
    }

    @Test func rootShowsClipboardHistoryAndNoClips() async throws {
        let f = try ClipFixture("clip-root")
        try f.copy("alpha clip")
        let n = try f.core.search("clipboard")
        let block = try await f.log.block(n)
        let first = try block.record(at: 0)
        #expect(first.title == "Clipboard History")
        #expect(first.kind == commandKind)
        #expect(try f.core.activate(queryNo: n, blockNo: block.blockNo, row: 0) == .showList("clipboard"))
        let m = try f.core.search("alpha")
        let root = try await f.log.block(m)
        for row in 0..<root.count {
            #expect(try root.record(at: row).plugin != clipboardPlugin)
        }
        #expect(try await !f.anotherBlock(m), "root keeps one block")
    }
}
