import CoreServices
import FlashCore

/// One FSEvents event as the callback copied it. `path` is nil when it is not valid UTF-8: such a
/// path can never be a name in the index, and repairing it would name a different file.
public struct RawFileEvent: Sendable, Equatable {
    public var path: String?
    public var flags: UInt32
    public var id: UInt64
    public var fileID: UInt64?

    public init(path: String?, flags: UInt32, id: UInt64, fileID: UInt64? = nil) {
        self.path = path
        self.flags = flags
        self.id = id
        self.fileID = fileID
    }
}

/// The event flags the mapper reads, as the stream delivers them.
public enum EventFlag {
    public static let mustScanSubDirs = UInt32(kFSEventStreamEventFlagMustScanSubDirs)
    public static let userDropped = UInt32(kFSEventStreamEventFlagUserDropped)
    public static let kernelDropped = UInt32(kFSEventStreamEventFlagKernelDropped)
    public static let eventIdsWrapped = UInt32(kFSEventStreamEventFlagEventIdsWrapped)
    public static let historyDone = UInt32(kFSEventStreamEventFlagHistoryDone)
    public static let rootChanged = UInt32(kFSEventStreamEventFlagRootChanged)
    public static let mount = UInt32(kFSEventStreamEventFlagMount)
    public static let unmount = UInt32(kFSEventStreamEventFlagUnmount)
    public static let created = UInt32(kFSEventStreamEventFlagItemCreated)
    public static let removed = UInt32(kFSEventStreamEventFlagItemRemoved)
    public static let renamed = UInt32(kFSEventStreamEventFlagItemRenamed)
    public static let isDir = UInt32(kFSEventStreamEventFlagItemIsDir)
    /// Changes to contents or metadata only: the index keeps names, so none of these matters.
    public static let contentOnly =
        UInt32(kFSEventStreamEventFlagItemModified) | UInt32(kFSEventStreamEventFlagItemInodeMetaMod)
        | UInt32(kFSEventStreamEventFlagItemFinderInfoMod) | UInt32(kFSEventStreamEventFlagItemChangeOwner)
        | UInt32(kFSEventStreamEventFlagItemXattrMod) | UInt32(kFSEventStreamEventFlagItemCloned)
        | UInt32(kFSEventStreamEventFlagItemIsHardlink) | UInt32(kFSEventStreamEventFlagItemIsLastHardlink)
    static let items = created | removed | renamed
}

/// Folder extensions the core lists as one entry and never enters (its package list): an event
/// inside one is dropped before any stat, as the core would skip it anyway.
public let packageExtensions: Set<String> = [
    "app", "bundle", "framework", "plugin", "kext", "xpc", "appex", "photoslibrary", "musiclibrary", "tvlibrary",
    "xcodeproj", "xcworkspace", "playground", "rtfd", "pages", "numbers", "key", "scptd", "pkg", "mpkg",
]

/// What the feed applies to events before they become records.
public struct FeedRules: Sendable, Equatable {
    public var spelling: RootSpelling
    /// Paths never statted or sent: the core treats them the same, and a stat below a protected
    /// folder without access is the system prompt the app must never raise.
    public var blocked: [String]
    /// `[files] skip`: folder names never entered, compared without case.
    public var skip: [String]
    public var skipsHidden: Bool

    public init(spelling: RootSpelling, blocked: [String] = [], skip: [String] = [], skipsHidden: Bool = true) {
        self.spelling = spelling
        self.blocked = blocked
        self.skip = skip.map { $0.lowercased() }
        self.skipsHidden = skipsHidden
    }

    func skips(_ name: String) -> Bool {
        (skipsHidden && name.hasPrefix(".")) || skip.contains(name.lowercased())
    }

    func isBlocked(_ path: String) -> Bool {
        blocked.contains { isAtOrBelow(path, $0) }
    }
}

/// Counts of one callback, for the once-a-minute log line (counts only, never paths).
public struct FeedCounts: Sendable, Equatable {
    public var events = 0
    public var created = 0
    public var removed = 0
    public var renamed = 0
    public var rescanDir = 0
    public var rescanAll = 0
    public var droppedContent = 0
    public var droppedSkip = 0
    public var droppedPackage = 0
    public var droppedBlocked = 0
    public var droppedOutside = 0
    public var lostUser = 0
    public var lostKernel = 0

    public init() {}

    mutating func add(_ other: FeedCounts) {
        events += other.events
        created += other.created
        removed += other.removed
        renamed += other.renamed
        rescanDir += other.rescanDir
        rescanAll += other.rescanAll
        droppedContent += other.droppedContent
        droppedSkip += other.droppedSkip
        droppedPackage += other.droppedPackage
        droppedBlocked += other.droppedBlocked
        droppedOutside += other.droppedOutside
        lostUser += other.lostUser
        lostKernel += other.lostKernel
    }

    var sent: Int { created + removed + renamed + rescanDir + rescanAll }

    var line: String {
        "files events in=\(events) sent=\(sent) created=\(created) removed=\(removed) renamed=\(renamed) rescan_dir=\(rescanDir) rescan_all=\(rescanAll) dropped_content=\(droppedContent) dropped_skip=\(droppedSkip) dropped_package=\(droppedPackage) dropped_blocked=\(droppedBlocked) dropped_outside=\(droppedOutside) lost_user=\(lostUser) lost_kernel=\(lostKernel)"
    }
}

/// One callback's records and what the feed must do besides sending them.
public struct MappedEvents: Sendable {
    public var changes: [FileChange] = []
    /// The largest event id of the callback (a RootChanged event carries 0 and never counts).
    public var cursor: UInt64 = 0
    public var counts = FeedCounts()
    public var isHistoryDone = false
    /// The ids wrapped: stored ids no longer mean anything.
    public var needsResumeClear = false
    /// A root moved or vanished: the stream must be built again.
    public var needsStreamRebuild = false
    /// A volume came or went under a root: the blocked list must be computed again.
    public var needsBlockedRefresh = false
    /// Roots (in their configured spelling) that moved, came back or lost their volume: each is
    /// owed one look once the mount points are read again, instead of a full rescan.
    public var owedRoots: [String] = []
}

/// Turns one callback's events into change records. Pure apart from the stat and the volume
/// check it is given, so every row of the mapping is a unit test.
public enum FileEventMapper {
    /// `volumeAllowed` says whether a volume mounted at a path may be walked (local, and reachable
    /// without a prompt).
    public static func map(
        _ events: [RawFileEvent], rules: FeedRules, stat: DiskStat, volumeAllowed: (String) -> Bool
    ) -> MappedEvents {
        var out = MappedEvents()
        var sawKernelDrop = false
        var sawUserDrop = false
        var index = 0
        while index < events.count {
            let event = events[index]
            index += 1
            consume(event, into: &out)
            if streamFlagChange(
                event, rules: rules, sawKernelDrop: &sawKernelDrop, sawUserDrop: &sawUserDrop, out: &out)
            {
                continue
            }
            mapPathEvent(
                events: events, index: &index, event: event, rules: rules, stat: stat, volumeAllowed: volumeAllowed,
                out: &out)
        }
        // Count at most one drop per callback (a drop arrives once per watched root), and let a
        // kernel drop win over a user drop because kernel drops may miss events from history.
        if sawKernelDrop {
            out.counts.lostKernel = 1
        } else if sawUserDrop {
            out.counts.lostUser = 1
        }
        return out
    }

    private static func recordRescanAll(into out: inout MappedEvents) {
        if out.counts.rescanAll == 0 {
            out.changes.append(FileChange(kind: .rescanAll))
            out.counts.rescanAll = 1
        }
    }

    private static func consume(_ event: RawFileEvent, into out: inout MappedEvents) {
        out.counts.events += 1
        if event.id != 0 { out.cursor = max(out.cursor, event.id) }
    }

    // The flags that stand for the whole stream come first: their path may be "/" or a root
    // that moved, which the path rules below would drop as outside.
    private static func streamFlagChange(
        _ event: RawFileEvent, rules: FeedRules, sawKernelDrop: inout Bool, sawUserDrop: inout Bool,
        out: inout MappedEvents
    ) -> Bool {
        let flags = event.flags
        if flags & EventFlag.historyDone != 0 {
            out.isHistoryDone = true
            return true
        }
        if flags & EventFlag.eventIdsWrapped != 0 {
            out.needsResumeClear = true
            recordRescanAll(into: &out)
            return true
        }
        if flags & EventFlag.mustScanSubDirs != 0,
            flags & (EventFlag.userDropped | EventFlag.kernelDropped) != 0
        {
            if flags & EventFlag.kernelDropped != 0 {
                sawKernelDrop = true
            } else if flags & EventFlag.userDropped != 0 {
                sawUserDrop = true
            }
            recordRescanAll(into: &out)
            return true
        }
        if flags & EventFlag.rootChanged != 0 {
            out.needsStreamRebuild = true
            // The path is the root that changed, so that root alone is looked at again; any
            // other path keeps the full rescan.
            if let raw = event.path, let root = rootAt(raw, rules: rules) {
                owe(root, in: &out)
            } else {
                recordRescanAll(into: &out)
            }
            return true
        }
        return false
    }

    private static func mapPathEvent(
        events: [RawFileEvent], index: inout Int, event: RawFileEvent, rules: FeedRules, stat: DiskStat,
        volumeAllowed: (String) -> Bool, out: inout MappedEvents
    ) {
        guard let raw = event.path else {
            out.counts.droppedOutside += 1
            return
        }
        let flags = event.flags
        let items = flags & EventFlag.items
        let wholeFolder =
            flags & EventFlag.mustScanSubDirs != 0
            || (items == 0 && flags & EventFlag.contentOnly == 0
                && flags & (EventFlag.mount | EventFlag.unmount) == 0)
        // A coalesced parent of a root lies outside every root and still stands for all of it.
        if wholeFolder, rules.spelling.isAtOrAboveRoot(raw) {
            recordRescanAll(into: &out)
            return
        }
        guard let path = rules.spelling.rewrite(raw), let root = rules.spelling.root(of: path) else {
            out.counts.droppedOutside += 1
            return
        }
        if let drop = prefilter(path, root: root, flags: flags, rules: rules) {
            switch drop {
            case .blocked: out.counts.droppedBlocked += 1
            case .skip: out.counts.droppedSkip += 1
            case .package: out.counts.droppedPackage += 1
            }
            return
        }
        // A root's own volume came or went: the hub looks at the root after the mount points
        // are read, so the blocked list reaches the core before anything reads it.
        if flags & (EventFlag.mount | EventFlag.unmount) != 0, folderKey(trimmedPath(path)) == folderKey(root) {
            out.needsBlockedRefresh = true
            out.needsStreamRebuild = true
            owe(root, in: &out)
            return
        }
        if flags & EventFlag.mount != 0 {
            out.needsBlockedRefresh = true
            if volumeAllowed(path) {
                append(FileChange(kind: .rescanDirectory, isDirectory: true, path: path), to: &out)
            }
            return
        }
        if flags & EventFlag.unmount != 0 {
            out.needsBlockedRefresh = true
            // The path is where the volume was; what is there now decides.
            if stat.lstat(path) != nil {
                append(FileChange(kind: .rescanDirectory, isDirectory: true, path: path), to: &out)
            } else {
                append(FileChange(kind: .removed, isDirectory: true, path: path), to: &out)
            }
            return
        }
        if wholeFolder {
            append(folderChange(path, flags: flags, stat: stat), to: &out)
            return
        }
        if items == 0 {
            out.counts.droppedContent += 1
            return
        }
        if flags & EventFlag.renamed != 0, index < events.count,
            let renamed = pairedRename(event, path: path, next: events[index], rules: rules, stat: stat)
        {
            consume(events[index], into: &out)
            index += 1
            append(renamed, to: &out)
            return
        }
        append(itemChange(path, flags: flags, stat: stat), to: &out)
    }

    enum Drop { case blocked, skip, package }

    // The configured root `raw` names exactly, in whichever spelling the stream reported it.
    static func rootAt(_ raw: String, rules: FeedRules) -> String? {
        guard let path = rules.spelling.rewrite(raw), let root = rules.spelling.root(of: path),
            folderKey(trimmedPath(path)) == folderKey(root)
        else { return nil }
        return root
    }

    static func owe(_ root: String, in out: inout MappedEvents) {
        if !out.owedRoots.contains(where: { folderKey($0) == folderKey(root) }) {
            out.owedRoots.append(root)
        }
    }

    /// The core's own skip rules, applied before any stat so an event the core would skip costs
    /// neither a stat nor a bridge call. The core still checks every record itself.
    static func prefilter(_ path: String, root: String, flags: UInt32, rules: FeedRules) -> Drop? {
        if rules.isBlocked(path) { return .blocked }
        let rest = path.dropFirst(trimmedPath(root).count)
        let parts = rest.split(separator: "/", omittingEmptySubsequences: true)
        guard let last = parts.last else { return nil }
        for folder in parts.dropLast() {
            if rules.skips(String(folder)) { return .skip }
            if isPackageName(String(folder)) {
                return .package
            }
        }
        if flags & EventFlag.isDir != 0, rules.skips(String(last)) { return .skip }
        return nil
    }

    // A folder whose contents may have changed in any way: what is on disk now decides.
    static func folderChange(_ path: String, flags: UInt32, stat: DiskStat) -> FileChange {
        guard let entry = stat.lstat(path) else {
            return FileChange(kind: .removed, isDirectory: flags & EventFlag.isDir != 0, path: path)
        }
        if entry.isDirectory, !entry.isLink, !isPackageName(path) {
            return FileChange(kind: .rescanDirectory, isDirectory: true, path: path)
        }
        return FileChange(kind: .created, isDirectory: entry.isDirectory && !entry.isLink, path: path)
    }

    // The flags are hints and coalesced events often carry Created and Removed together, so the
    // disk decides: present is Created, missing is Removed. The core then never adds a missing path.
    static func itemChange(_ path: String, flags: UInt32, stat: DiskStat) -> FileChange {
        guard let entry = stat.lstat(path) else {
            return FileChange(kind: .removed, isDirectory: flags & EventFlag.isDir != 0, path: path)
        }
        return FileChange(kind: .created, isDirectory: entry.isDirectory && !entry.isLink, path: path)
    }

    // Two adjacent renamed events of one callback with the same file id, the first gone and the
    // second present, are one move; anything else maps by the disk and only loses the move of the
    // item's rank, never the file.
    static func pairedRename(
        _ first: RawFileEvent, path: String, next: RawFileEvent, rules: FeedRules, stat: DiskStat
    ) -> FileChange? {
        guard next.flags & EventFlag.renamed != 0, let id = first.fileID, id == next.fileID,
            let rawNew = next.path, let newPath = rules.spelling.rewrite(rawNew),
            let newRoot = rules.spelling.root(of: newPath),
            prefilter(newPath, root: newRoot, flags: next.flags, rules: rules) == nil,
            stat.lstat(path) == nil, let entry = stat.lstat(newPath)
        else { return nil }
        return FileChange(
            kind: .renamed, isDirectory: entry.isDirectory && !entry.isLink, path: newPath, oldPath: path)
    }

    static func isPackageName(_ path: String) -> Bool {
        guard let name = path.split(separator: "/").last, let dot = name.lastIndex(of: ".") else { return false }
        return packageExtensions.contains(name[name.index(after: dot)...].lowercased())
    }

    static func append(_ change: FileChange, to out: inout MappedEvents) {
        switch change.kind {
        case .created: out.counts.created += 1
        case .removed: out.counts.removed += 1
        case .renamed: out.counts.renamed += 1
        case .rescanDirectory: out.counts.rescanDir += 1
        case .rescanAll: out.counts.rescanAll += 1
        }
        out.changes.append(change)
    }
}
