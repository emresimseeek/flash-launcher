import CFlash
import Foundation
import Testing

@testable import FlashCore

private let fileKind = UInt16(FLASH_RECORD_KIND_FILE.rawValue)
private let filesPlugin = UInt16(FLASH_PLUGIN_FILES)

/// A core whose `[files] roots` is a small tree of its own; no test scans a real folder.
private final class FilesFixture {
    let directory: URL
    let tree: URL
    let core: Core
    let log: EventLog

    init(_ name: String, extra: [String] = []) throws {
        directory = testDataDirectory(name)
        tree = directory.appending(path: "tree")
        for path in ["Documents/budget-2026.xlsx", "Documents/bridget-letter.md", "notes.txt"] + extra {
            try Self.touch(tree.appending(path: path))
        }
        (core, log) = try makeCore(at: directory.appending(path: "data"))
        try core.setSetting("files.roots", "[\"\(tree.path(percentEncoded: false))\"]")
    }

    static func touch(_ url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data().write(to: url)
    }

    func path(_ rel: String) -> String {
        tree.appending(path: rel).path(percentEncoded: false)
    }

    func scan() throws {
        try core.scanFiles()
        try core.flush(timeout: .seconds(60))
    }

    func files(_ query: String) async throws -> ResultBlock {
        let n = try core.search(query, scope: .files)
        return try await log.block(n)
    }

    func titles(_ query: String) async throws -> [String] {
        let block = try await files(query)
        return try (0..<block.count).map { try block.record(at: $0).title }
    }

    func changes(_ list: [FileChange], cursor: UInt64 = 0) throws {
        try core.filesChanged(list, cursor: cursor)
        try core.flush(timeout: .seconds(60))
    }

    func progress(within seconds: Int = 5, _ match: @escaping @Sendable (IndexStatus) -> Bool) async throws
        -> IndexStatus?
    {
        try await log.next(within: seconds) { event in
            if case .indexProgress(let s) = event, match(s) { return s }
            return nil
        }
    }

    /// Sends one raw batch, packed by hand, and returns (status, skipped).
    func raw(
        _ records: [CFlash.FlashFileChange], text: [UInt8], structSize: UInt32 = 48, nullBatch: Bool = false,
        nullSkipped: Bool = false
    ) -> (UInt32, UInt32) {
        var skipped: UInt32 = 99
        var error: UnsafeMutablePointer<CFlash.FlashError>?
        let status = text.withUnsafeBufferPointer { t in
            records.withUnsafeBufferPointer { r in
                var batch = FlashFileBatch(
                    struct_size: structSize, record_size: 20, records: r.baseAddress, count: r.count,
                    text: t.baseAddress, text_len: t.count, cursor: 0)
                if nullBatch { return UInt32(flash_files_changed(core.handle, nil, &skipped, &error)) }
                if nullSkipped { return UInt32(flash_files_changed(core.handle, &batch, nil, &error)) }
                return UInt32(flash_files_changed(core.handle, &batch, &skipped, &error))
            }
        }
        if let error { flash_error_free(error) }
        return (status, skipped)
    }
}

private func record(
    _ kind: UInt8, _ path: (UInt32, UInt32), _ old: (UInt32, UInt32) = (0, 0), isDir: UInt8 = 0, reserved: UInt16 = 0
)
    -> CFlash.FlashFileChange
{
    CFlash.FlashFileChange(
        kind: kind, is_dir: isDir, reserved: reserved, path: FlashTextRef(offset: path.0, len: path.1),
        old_path: FlashTextRef(offset: old.0, len: old.1))
}

private let created = UInt8(FLASH_FILE_CHANGE_KIND_CREATED.rawValue)
private let renamed = UInt8(FLASH_FILE_CHANGE_KIND_RENAMED.rawValue)
private let invalid = UInt32(FLASH_STATUS_INVALID_ARGUMENT.rawValue)

@Suite struct FilesTests {
    @Test func aScanFindsBdgtInTheFilesScope() async throws {
        let f = try FilesFixture("files-scan")
        try f.scan()
        let status = try f.core.indexStatus()
        #expect(status.state == .ready)
        #expect(status.entries == 4)
        #expect(status.skipped == 0)
        let block = try await f.files("bdgt")
        let top = try block.record(at: 0)
        #expect(top.title == "budget-2026.xlsx")
        #expect(top.kind == fileKind)
        #expect(top.subtitle == f.path("Documents"))
        let action = try f.core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0)
        #expect(action == .openFile(f.path("Documents/budget-2026.xlsx")))
    }

    @Test func rootGetsFilesFromThreeCharsCappedAtFive() async throws {
        let f = try FilesFixture("files-root", extra: (0..<8).map { "many/budget-\($0).xlsx" })
        try f.scan()
        // A contiguous match: root file rows need one, the fuzzy "bdgt" stays in the files scope.
        let n = try f.core.search("budget")
        _ = try await f.log.block(n)
        let second = try await f.log.block(n)
        #expect(second.queryNo == n)
        let plugins = try (0..<second.count).map { try second.record(at: $0).plugin }
        #expect(plugins.contains(filesPlugin))
        #expect(plugins.filter { $0 == filesPlugin }.count <= 5)
        let short = try f.core.search("bu")
        let one = try await f.log.block(short)
        #expect(try (0..<one.count).allSatisfy { try one.record(at: $0).plugin != filesPlugin })
        let barrier = try f.core.search("zq")
        var sawSecond = false
        while true {
            let next = try #require(
                try await f.log.next { event -> ResultBlock? in
                    if case .results(let b) = event { return b }
                    return nil
                })
            if next.queryNo == short { sawSecond = true }
            if next.queryNo == barrier { break }
        }
        #expect(!sawSecond, "a 2-char root query answers in one block")
    }

    @Test func changesApplyInOrder() async throws {
        let f = try FilesFixture("files-changes")
        try f.scan()
        try FilesFixture.touch(f.tree.appending(path: "Documents/kiwi.txt"))
        try f.changes([FileChange(kind: .created, path: f.path("Documents/kiwi.txt"))])
        #expect(try await f.titles("kiwi") == ["kiwi.txt"])
        try FileManager.default.removeItem(atPath: f.path("Documents/kiwi.txt"))
        try f.changes([FileChange(kind: .removed, path: f.path("Documents/kiwi.txt"))])
        #expect(try await f.titles("kiwi").isEmpty)
        try FileManager.default.moveItem(atPath: f.path("notes.txt"), toPath: f.path("mango.txt"))
        try f.changes([FileChange(kind: .renamed, path: f.path("mango.txt"), oldPath: f.path("notes.txt"))])
        #expect(try await f.titles("mango") == ["mango.txt"])
        try FileManager.default.moveItem(atPath: f.path("Documents"), toPath: f.path("Papers"))
        try f.changes([
            FileChange(kind: .renamed, isDirectory: true, path: f.path("Papers"), oldPath: f.path("Documents"))
        ])
        let block = try await f.files("bdgt")
        #expect(try block.record(at: 0).subtitle == f.path("Papers"))
    }

    @Test func aPathThatIsNotUtf8IsSkippedAndCounted() async throws {
        let f = try FilesFixture("files-utf8")
        try f.scan()
        try FilesFixture.touch(f.tree.appending(path: "plum.txt"))
        var text = Array(f.path("bad").utf8) + [0xFF] + Array(".txt".utf8)
        let bad = (UInt32(0), UInt32(text.count))
        let good = (UInt32(text.count), UInt32(f.path("plum.txt").utf8.count))
        text += Array(f.path("plum.txt").utf8)
        let (status, skipped) = f.raw([record(created, bad), record(created, good)], text: text)
        #expect(status == 0)
        #expect(skipped == 1)
        try f.core.flush(timeout: .seconds(60))
        #expect(try await f.titles("plum") == ["plum.txt"])
    }

    @Test func malformedBatchesAreRefusedWhole() async throws {
        let f = try FilesFixture("files-errors")
        try f.scan()
        try FilesFixture.touch(f.tree.appending(path: "quince.txt"))
        let good = Array(f.path("quince.txt").utf8)
        let g = (UInt32(0), UInt32(good.count))
        let rel = Array("relative/x.txt".utf8)
        let r = (UInt32(good.count), UInt32(rel.count))
        let text = good + rel
        let cases: [(String, [CFlash.FlashFileChange], UInt32)] = [
            ("struct_size 40", [record(created, g)], 40),
            ("kind 0", [record(created, g), record(0, g)], 48),
            ("kind 6", [record(created, g), record(6, g)], 48),
            ("is_dir 2", [record(created, g), record(created, g, isDir: 2)], 48),
            ("reserved 1", [record(created, g), record(created, g, reserved: 1)], 48),
            ("ref past text_len", [record(created, g), record(created, (0, 9999))], 48),
            ("renamed without old_path", [record(created, g), record(renamed, g)], 48),
            ("relative path", [record(created, g), record(created, r)], 48),
        ]
        for (label, records, size) in cases {
            let (status, skipped) = f.raw(records, text: text, structSize: size)
            #expect(status == invalid, "\(label)")
            #expect(skipped == 0, "\(label)")
        }
        #expect(f.raw([record(created, g)], text: text, nullBatch: true).0 == invalid)
        #expect(f.raw([record(created, g)], text: text, nullSkipped: true).0 == invalid)
        try f.core.flush(timeout: .seconds(60))
        #expect(try await f.titles("quince").isEmpty, "nothing was applied")
    }

    @Test func theCursorAndTheIndexPersist() async throws {
        let data: URL
        let entries: UInt64
        do {
            let f = try FilesFixture("files-persist")
            try f.scan()
            try f.changes([FileChange(kind: .removed, path: f.path("never.txt"))], cursor: 77)
            #expect(try f.core.indexStatus().cursor == 77)
            entries = try f.core.indexStatus().entries
            data = f.directory.appending(path: "data")
        }
        // A new core on the same folder, after the first one was freed with its fixture.
        let (core, log) = try makeCore(at: data)
        let ready = try await log.next { event -> IndexStatus? in
            if case .indexProgress(let s) = event, s.state == .ready { return s }
            return nil
        }
        #expect(ready?.cursor == 77)
        #expect(ready?.entries == entries)
        let n = try core.search("bdgt", scope: .files)
        let block = try await log.block(n)
        #expect(try block.record(at: 0).title == "budget-2026.xlsx")
    }

    @Test func progressArrivesInOrderAndIsCopied() async throws {
        let f = try FilesFixture("files-progress", extra: (0..<200).map { "bulk/d\($0 % 20)/f\($0).txt" })
        _ = try await f.progress { $0.state == .empty }
        try f.scan()
        var states: [IndexStatus] = []
        while let s = try await f.progress(within: 1, { _ in true }) {
            states.append(s)
            if s.state == .ready { break }
        }
        #expect(states.last?.state == .ready)
        #expect(!states.contains { $0.state == .loading })
        let scanning = states.filter { $0.state == .scanning }.map(\.scanned)
        #expect(scanning == scanning.sorted(), "scanned never decreases")
        // Flush ensures the callback has fully returned before inspecting the copied status.
        try f.core.flush(timeout: .seconds(5))
        #expect(states.last?.entries == 225)
    }

    @Test func aChangedSkipListMarksTheIndexStale() async throws {
        let f = try FilesFixture("files-stale")
        try f.scan()
        try f.core.setSetting("files.skip", "[\"Documents\"]")
        #expect(try await f.log.settingsChanged() == "files")
        let stale = try await f.progress { $0.isStale }
        #expect(stale != nil)
        try f.scan()
        #expect(try f.core.indexStatus().isStale == false)
        #expect(try await f.titles("bdgt").contains("budget-2026.xlsx") == false)
    }

    @Test func blockedPathsRoundTripAndRefuseRelative() async throws {
        #expect(MemoryLayout<FlashPathList>.size == 40)
        #expect(MemoryLayout<FlashPathList>.size == Int(FLASH_PATH_LIST_V1_SIZE))
        let f = try FilesFixture("files-blocked")
        try f.core.setBlockedPaths([f.path("Documents")])
        try f.scan()
        #expect(try await f.titles("bdgt").contains("budget-2026.xlsx") == false)
        #expect(try await f.titles("documents") == ["Documents"])
        let refused = #expect(throws: FlashCore.FlashError.self) {
            try f.core.setBlockedPaths(["relative/Documents"])
        }
        #expect(refused?.kind == .invalidArgument)
        // The refused call changed nothing; emptying the list makes the index stale.
        try f.core.setBlockedPaths([])
        #expect(try f.core.indexStatus().isStale)
        try f.scan()
        #expect(try await f.titles("bdgt").contains("budget-2026.xlsx"))
    }

    @Test func indexPriorityRefusesUnknown() async throws {
        let f = try FilesFixture("files-priority")
        try f.core.setIndexPriority(.low)
        try f.scan()
        #expect(try f.core.indexStatus().entries == 4)
        try f.core.setIndexPriority(.normal)
        var err: UnsafeMutablePointer<CFlash.FlashError>?
        let status = UInt32(flash_index_set_priority(f.core.handle, 2, &err))
        #expect(status == invalid)
        if let err { flash_error_free(err) }
    }

    @Test func indexRootsListEveryRootWithItsState() async throws {
        let f = try FilesFixture("files-roots", extra: ["Secret/a.txt"])
        let missing = f.directory.appending(path: "missing").path(percentEncoded: false)
        let secret = f.path("Secret")
        try f.core.setSetting("files.roots", "[\"\(f.path("Documents"))\", \"\(missing)\", \"\(secret)\"]")
        try f.core.setBlockedPaths([secret])
        #expect(
            try f.core.indexRoots() == [
                IndexRoot(path: f.path("Documents"), state: .unread),
                IndexRoot(path: missing, state: .unread),
                IndexRoot(path: secret, state: .blocked),
            ])
        try f.scan()
        #expect(try f.core.indexRoots().map(\.state) == [.read, .missing, .blocked])
        #expect(try f.core.indexStatus().isUnreachable == false)
    }

    @Test func statusReadsUnreachable() {
        var raw = FlashIndexStatus()
        raw.state = FLASH_INDEX_STATE_READY.rawValue
        raw.flags = UInt32(FLASH_INDEX_FLAG_UNREACHABLE)
        let status = IndexStatus(copying: raw)
        #expect(status.isUnreachable)
        #expect(!status.isStale && !status.wasDiscarded && !status.isTruncated)
        raw.flags = UInt32(FLASH_INDEX_FLAG_TRUNCATED)
        #expect(!IndexStatus(copying: raw).isUnreachable)
        #expect(IndexRootState(raw: 99) == .unread, "a state a newer core adds reads unread")
        #expect(MemoryLayout<FlashIndexRootRecord>.size == 16)
    }
}
