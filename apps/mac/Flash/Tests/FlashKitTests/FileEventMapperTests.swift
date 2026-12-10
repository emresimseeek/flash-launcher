import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// One record as plain data, since the wrapper's record is not Equatable.
struct Rec: Equatable, CustomStringConvertible {
    var kind: FileChangeKind
    var isDir: Bool
    var path: String
    var old: String

    init(_ kind: FileChangeKind, _ path: String = "", old: String = "", dir: Bool = false) {
        self.kind = kind
        self.isDir = dir
        self.path = path
        self.old = old
    }

    init(_ change: FileChange) {
        self.init(change.kind, change.path, old: change.oldPath, dir: change.isDirectory)
    }

    var description: String { "\(kind) \(path) \(old) dir=\(isDir)" }
}

private let root = "/var/folders/x/T/flash-tree"
private let real = "/private/var/folders/x/T/flash-tree"
private let spelling = RootSpelling(roots: [root]) { $0 == root ? real : $0 }
private let rules = FeedRules(
    spelling: spelling, blocked: [root + "/Secret"], skip: ["node_modules"], skipsHidden: true)

private func map(_ events: [RawFileEvent], _ stat: FakeDiskStat = FakeDiskStat(), allowed: Bool = true)
    -> MappedEvents
{
    FileEventMapper.map(events, rules: rules, stat: stat, volumeAllowed: { _ in allowed })
}

private func recs(_ m: MappedEvents) -> [Rec] { m.changes.map(Rec.init) }

private func ev(_ path: String?, _ flags: UInt32, id: UInt64 = 10, fileID: UInt64? = nil) -> RawFileEvent {
    RawFileEvent(path: path, flags: flags, id: id, fileID: fileID)
}

@Suite struct FileEventMapperTests {
    @Test func mapsEachFlagRowOfTheTable() {
        let stat = FakeDiskStat([root + "/a.txt": file, root + "/dir": folder])
        // Created and present → Created; removed and gone → Removed; a folder rescan → RescanDir.
        #expect(recs(map([ev(root + "/a.txt", EventFlag.created)], stat)) == [Rec(.created, root + "/a.txt")])
        #expect(recs(map([ev(root + "/gone.txt", EventFlag.removed)], stat)) == [Rec(.removed, root + "/gone.txt")])
        #expect(
            recs(map([ev(root + "/dir", EventFlag.mustScanSubDirs)], stat))
                == [Rec(.rescanDirectory, root + "/dir", dir: true)])
        #expect(recs(map([ev(root + "/x", EventFlag.historyDone)], stat)) == [])
        #expect(map([ev(root + "/x", EventFlag.historyDone)], stat).isHistoryDone)
        // Mount of a local volume → RescanDir; of a blocked one → nothing.
        #expect(recs(map([ev(root + "/vol", EventFlag.mount)], stat)).first?.kind == .rescanDirectory)
        #expect(recs(map([ev(root + "/vol", EventFlag.mount)], stat, allowed: false)) == [])
    }

    @Test func createdAndRemovedTogetherFollowTheDisk() {
        let stat = FakeDiskStat([root + "/here.txt": file])
        let both = EventFlag.created | EventFlag.removed
        #expect(recs(map([ev(root + "/here.txt", both)], stat)) == [Rec(.created, root + "/here.txt")])
        #expect(recs(map([ev(root + "/gone.txt", both)], stat)) == [Rec(.removed, root + "/gone.txt")])
    }

    @Test func contentOnlyEventsAreDropped() {
        let m = map([ev(root + "/a.txt", EventFlag.contentOnly)])
        #expect(m.changes.isEmpty)
        #expect(m.counts.droppedContent == 1)
    }

    @Test func mustScanAtARootIsRescanAll() {
        #expect(recs(map([ev(root, EventFlag.mustScanSubDirs)])) == [Rec(.rescanAll)])
        #expect(recs(map([ev(real, EventFlag.mustScanSubDirs)])) == [Rec(.rescanAll)])
    }

    @Test func mustScanAboveARootIsRescanAll() {
        #expect(recs(map([ev("/private/var/folders/x", EventFlag.mustScanSubDirs)])) == [Rec(.rescanAll)])
    }

    @Test func flaglessAtOrAboveARootIsRescanAll() {
        #expect(recs(map([ev(root, 0)])) == [Rec(.rescanAll)])
        #expect(recs(map([ev("/private/var", 0)])) == [Rec(.rescanAll)])
        let stat = FakeDiskStat([root + "/dir": folder])
        #expect(recs(map([ev(root + "/dir", 0)], stat)) == [Rec(.rescanDirectory, root + "/dir", dir: true)])
    }

    @Test func droppedFlagsAreRescanAll() {
        let flags = EventFlag.mustScanSubDirs | EventFlag.userDropped
        #expect(recs(map([ev("/", flags), ev(root + "/a", flags)])) == [Rec(.rescanAll)], "one per callback")
    }

    @Test func kernelAndUserDropsAreCountedApart() {
        let userDrop = EventFlag.mustScanSubDirs | EventFlag.userDropped
        let kernelDrop = EventFlag.mustScanSubDirs | EventFlag.kernelDropped
        let first = map([ev("/", userDrop)])
        let second = map([ev("/", kernelDrop)])
        let third = map([ev("/", userDrop), ev(root + "/a", kernelDrop)])
        #expect(recs(first) == [Rec(.rescanAll)])
        #expect(recs(second) == [Rec(.rescanAll)])
        #expect(recs(third) == [Rec(.rescanAll)])
        #expect(first.counts.lostUser == 1)
        #expect(first.counts.lostKernel == 0)
        #expect(second.counts.lostUser == 0)
        #expect(second.counts.lostKernel == 1)
        #expect(third.counts.lostUser == 0)
        #expect(third.counts.lostKernel == 1)
        var minute = FeedCounts()
        minute.add(first.counts)
        minute.add(second.counts)
        minute.add(third.counts)
        #expect(minute.line.hasSuffix(" lost_user=1 lost_kernel=2"))
    }

    @Test func oneDropOverTwoRootsCountsOnce() {
        let rootA = "/var/folders/x/T/flash-root-a"
        let rootB = "/var/folders/x/T/flash-root-b"
        let twoRootRules = FeedRules(spelling: RootSpelling(roots: [rootA, rootB]) { $0 })
        let flags = EventFlag.mustScanSubDirs | EventFlag.kernelDropped
        let mapped = FileEventMapper.map(
            [ev(rootA, flags, id: 1), ev(rootB, flags, id: 2)], rules: twoRootRules, stat: FakeDiskStat(),
            volumeAllowed: { _ in true })
        #expect(recs(mapped) == [Rec(.rescanAll)])
        #expect(mapped.counts.lostKernel == 1)
        #expect(mapped.counts.lostUser == 0)
    }

    @Test func eventIdsWrappedClearsResume() {
        let m = map([ev(root, EventFlag.eventIdsWrapped)])
        #expect(m.needsResumeClear)
        #expect(recs(m) == [Rec(.rescanAll)])
    }

    @Test func specialFlagsBeforePathRules() {
        for path in ["/", "/somewhere/else"] {
            #expect(map([ev(path, EventFlag.historyDone)]).isHistoryDone)
            #expect(recs(map([ev(path, EventFlag.eventIdsWrapped)])) == [Rec(.rescanAll)])
            #expect(recs(map([ev(path, EventFlag.mustScanSubDirs | EventFlag.kernelDropped)])) == [Rec(.rescanAll)])
            let moved = map([ev(path, EventFlag.rootChanged, id: 0)])
            #expect(moved.needsStreamRebuild)
            #expect(recs(moved) == [Rec(.rescanAll)])
            #expect(moved.cursor == 0, "a root change carries id 0 and never counts")
        }
    }

    @Test func rootChangedRebuildsTheStream() {
        #expect(map([ev(root, EventFlag.rootChanged, id: 0)]).needsStreamRebuild)
    }

    @Test func renamePairsBySameFileID() {
        let stat = FakeDiskStat([root + "/new.txt": file])
        let m = map(
            [
                ev(root + "/old.txt", EventFlag.renamed, id: 1, fileID: 7),
                ev(root + "/new.txt", EventFlag.renamed, id: 2, fileID: 7),
            ], stat)
        #expect(recs(m) == [Rec(.renamed, root + "/new.txt", old: root + "/old.txt")])
        #expect(m.cursor == 2)
    }

    @Test func renameWithoutFileIDIsRemovedPlusCreated() {
        let stat = FakeDiskStat([root + "/new.txt": file])
        let m = map(
            [
                ev(root + "/old.txt", EventFlag.renamed, id: 1), ev(root + "/new.txt", EventFlag.renamed, id: 2),
            ], stat)
        #expect(recs(m) == [Rec(.removed, root + "/old.txt"), Rec(.created, root + "/new.txt")])
    }

    @Test func renameAcrossCallbacksIsNotPaired() {
        let stat = FakeDiskStat([root + "/new.txt": file])
        let first = map([ev(root + "/old.txt", EventFlag.renamed, id: 1, fileID: 7)], stat)
        let second = map([ev(root + "/new.txt", EventFlag.renamed, id: 2, fileID: 7)], stat)
        #expect(recs(first) == [Rec(.removed, root + "/old.txt")])
        #expect(recs(second) == [Rec(.created, root + "/new.txt")])
    }

    @Test func privateVarSpellingIsRewritten() {
        let stat = FakeDiskStat([root + "/a.txt": file])
        #expect(recs(map([ev(real + "/a.txt", EventFlag.created)], stat)) == [Rec(.created, root + "/a.txt")])
        #expect(stat.asked.withLock { $0 } == [root + "/a.txt"], "the stat uses the configured spelling")
    }

    @Test func pathOutsideRootsIsDropped() {
        let m = map([ev("/Users/someone/a.txt", EventFlag.created), ev(nil, EventFlag.created)])
        #expect(m.changes.isEmpty)
        #expect(m.counts.droppedOutside == 2)
    }

    @Test func blockedPathIsDroppedBeforeAnyStat() {
        let stat = FakeDiskStat(forbidden: [root + "/Secret"])
        let m = map(
            [
                ev(root + "/Secret/a.txt", EventFlag.created), ev(root + "/Secret", EventFlag.mustScanSubDirs),
                ev(real + "/Secret/b", EventFlag.removed),
            ], stat)
        #expect(m.changes.isEmpty)
        #expect(m.counts.droppedBlocked == 3)
    }

    @Test func skipNameAndHiddenFoldersArePrefiltered() {
        let stat = FakeDiskStat(forbidden: [root + "/node_modules", root + "/.git"])
        let m = map(
            [
                ev(root + "/node_modules/a.js", EventFlag.created), ev(root + "/.git/HEAD", EventFlag.created),
                ev(root + "/NODE_MODULES", EventFlag.created | EventFlag.isDir),
            ], stat)
        #expect(m.changes.isEmpty)
        #expect(m.counts.droppedSkip == 3)
    }

    @Test func hiddenFileIsNotPrefiltered() {
        let stat = FakeDiskStat([root + "/.env": file])
        #expect(recs(map([ev(root + "/.env", EventFlag.created)], stat)) == [Rec(.created, root + "/.env")])
    }

    @Test func eventsInsidePackagesArePrefiltered() {
        let stat = FakeDiskStat([root + "/Deck.key": folder], forbidden: [root + "/Deck.key/Data"])
        let m = map([ev(root + "/Deck.key/Data/x.png", EventFlag.created)], stat)
        #expect(m.changes.isEmpty)
        #expect(m.counts.droppedPackage == 1)
        // The package itself is a leaf: a change at it maps, and a folder rescan of it is a Created.
        #expect(
            recs(map([ev(root + "/Deck.key", EventFlag.mustScanSubDirs)], stat)) == [
                Rec(.created, root + "/Deck.key", dir: true)
            ])
    }

    @Test func mountLocalRescansNonLocalIgnored() {
        #expect(recs(map([ev(root + "/vol", EventFlag.mount)])).map(\.kind) == [.rescanDirectory])
        let blocked = map([ev(root + "/vol", EventFlag.mount)], allowed: false)
        #expect(blocked.changes.isEmpty)
        #expect(blocked.needsBlockedRefresh)
    }

    @Test func blockedMountEventsSendNothing() {
        let stat = FakeDiskStat(forbidden: [root + "/Secret"])
        #expect(map([ev(root + "/Secret/vol", EventFlag.mount)], stat).changes.isEmpty)
        #expect(map([ev(root + "/Secret/vol", EventFlag.unmount)], stat).changes.isEmpty)
    }

    @Test func unmountFollowsTheDisk() {
        let stat = FakeDiskStat([root + "/mnt": folder])
        #expect(
            recs(map([ev(root + "/mnt", EventFlag.unmount)], stat)) == [
                Rec(.rescanDirectory, root + "/mnt", dir: true)
            ])
        #expect(recs(map([ev(root + "/gone", EventFlag.unmount)], stat)) == [Rec(.removed, root + "/gone", dir: true)])
    }

    @Test func cursorIsTheLargestIdOfTheCallback() {
        let stat = FakeDiskStat([root + "/a": file])
        let m = map(
            [
                ev(root + "/a", EventFlag.created, id: 9), ev(root + "/a", EventFlag.created, id: 4),
                ev(root, EventFlag.rootChanged, id: 0),
            ], stat)
        #expect(m.cursor == 9)
    }
}

@Suite struct RootSpellingTests {
    @Test func expandsLikeTheCore() {
        let home = "/Users/me"
        #expect(RootSpelling.expand(["~", "/Applications"], home: home) == ["/Users/me", "/Applications"])
        #expect(RootSpelling.expand(["~/Projects/"], home: home) == ["/Users/me/Projects"])
        #expect(RootSpelling.expand(["/Data/"], home: home) == ["/Data"])
        #expect(RootSpelling.expand(["/"], home: home) == ["/"])
    }

    @Test func nestedAndDuplicateRootsDropped() {
        let home = "/Users/me"
        #expect(RootSpelling.expand(["~", "~/Projects", "/users/ME"], home: home) == ["/Users/me"])
        #expect(RootSpelling.expand(["/A/b", "/a"], home: home) == ["/a"])
    }

    @Test func rewriteMapsTheRealSpelling() {
        #expect(spelling.rewrite(real + "/x/y") == root + "/x/y")
        #expect(spelling.rewrite(root + "/x") == root + "/x")
        #expect(spelling.rewrite("/elsewhere") == nil)
        #expect(spelling.isAtOrAboveRoot("/private/var"))
        #expect(!spelling.isAtOrAboveRoot(root + "/x"))
    }
}
