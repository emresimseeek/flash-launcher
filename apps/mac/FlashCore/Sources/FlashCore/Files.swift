import CFlash
import Foundation

/// What one change from the OS says; same numbers as `FlashFileChangeKind`.
public enum FileChangeKind: Sendable {
    case created
    case removed
    case renamed
    /// The folder's contents may have changed in any way; the core walks it again.
    case rescanDirectory
    /// Events were lost; the core scans every root again.
    case rescanAll

    var native: UInt8 {
        switch self {
        case .created: UInt8(FLASH_FILE_CHANGE_KIND_CREATED.rawValue)
        case .removed: UInt8(FLASH_FILE_CHANGE_KIND_REMOVED.rawValue)
        case .renamed: UInt8(FLASH_FILE_CHANGE_KIND_RENAMED.rawValue)
        case .rescanDirectory: UInt8(FLASH_FILE_CHANGE_KIND_RESCAN_DIR.rawValue)
        case .rescanAll: UInt8(FLASH_FILE_CHANGE_KIND_RESCAN_ALL.rawValue)
        }
    }
}

/// One file change as FSEvents reported it. Paths are absolute; `oldPath` is set for `.renamed`
/// only, and both are empty for `.rescanAll`.
public struct FileChange: Sendable {
    public let kind: FileChangeKind
    public let isDirectory: Bool
    public let path: String
    public let oldPath: String

    public init(kind: FileChangeKind, isDirectory: Bool = false, path: String = "", oldPath: String = "") {
        self.kind = kind
        self.isDirectory = isDirectory
        self.path = path
        self.oldPath = oldPath
    }
}

/// Where the file index is; same numbers as `FlashIndexState`.
public enum IndexState: Sendable {
    case loading
    /// No index yet, or a damaged one was deleted: call `scanFiles()`.
    case empty
    /// A scan runs; searches use the previous index meanwhile.
    case scanning
    case ready

    var native: UInt32 {
        switch self {
        case .loading: FLASH_INDEX_STATE_LOADING.rawValue
        case .empty: FLASH_INDEX_STATE_EMPTY.rawValue
        case .scanning: FLASH_INDEX_STATE_SCANNING.rawValue
        case .ready: FLASH_INDEX_STATE_READY.rawValue
        }
    }
}

/// The file index's state and counts, copied out of the core.
public struct IndexStatus: Sendable, Equatable {
    public let state: IndexState
    /// The core's raw `FLASH_INDEX_STATE_*` number.
    public let rawState: UInt32
    /// The core's raw `FLASH_INDEX_FLAG_*` bitmask.
    public let rawFlags: UInt32
    /// The OS position of the last applied batch (0 = none); resume the FSEvents stream there.
    public let cursor: UInt64
    /// Live files and folders.
    public let entries: UInt64
    /// Entries the running scan has recorded; 0 when no scan runs.
    public let scanned: UInt64
    /// Names and changes skipped since the core started.
    public let skipped: UInt64
    /// The index was built with other `[files]` settings: scan again.
    public let isStale: Bool
    /// A damaged index, or one in another format, was deleted at start.
    public let wasDiscarded: Bool
    /// The last scan stopped at the entry cap.
    public let isTruncated: Bool
    /// A root cannot be reached (its volume is absent): its entries are kept and hidden, and
    /// `indexRoots()` says which.
    public let isUnreachable: Bool

    /// A status made by hand, for app tests whose core is a fake.
    public init(
        state: IndexState, cursor: UInt64 = 0, entries: UInt64 = 0, scanned: UInt64 = 0, skipped: UInt64 = 0,
        isStale: Bool = false, wasDiscarded: Bool = false, isTruncated: Bool = false, isUnreachable: Bool = false
    ) {
        self.state = state
        self.rawState = state.native
        var flags: UInt32 = 0
        if isStale { flags |= UInt32(FLASH_INDEX_FLAG_STALE) }
        if wasDiscarded { flags |= UInt32(FLASH_INDEX_FLAG_DISCARDED) }
        if isTruncated { flags |= UInt32(FLASH_INDEX_FLAG_TRUNCATED) }
        if isUnreachable { flags |= UInt32(FLASH_INDEX_FLAG_UNREACHABLE) }
        self.rawFlags = flags
        self.cursor = cursor
        self.entries = entries
        self.scanned = scanned
        self.skipped = skipped
        self.isStale = isStale
        self.wasDiscarded = wasDiscarded
        self.isTruncated = isTruncated
        self.isUnreachable = isUnreachable
    }

    init(copying raw: FlashIndexStatus) {
        state =
            switch raw.state {
            case FLASH_INDEX_STATE_EMPTY.rawValue: .empty
            case FLASH_INDEX_STATE_SCANNING.rawValue: .scanning
            case FLASH_INDEX_STATE_READY.rawValue: .ready
            default: .loading
            }
        rawState = raw.state
        rawFlags = raw.flags
        cursor = raw.cursor
        entries = raw.entries
        scanned = raw.scanned
        skipped = raw.skipped
        isStale = raw.flags & UInt32(FLASH_INDEX_FLAG_STALE) != 0
        wasDiscarded = raw.flags & UInt32(FLASH_INDEX_FLAG_DISCARDED) != 0
        isTruncated = raw.flags & UInt32(FLASH_INDEX_FLAG_TRUNCATED) != 0
        isUnreachable = raw.flags & UInt32(FLASH_INDEX_FLAG_UNREACHABLE) != 0
    }
}

/// What the core knows of one `[files]` root; same numbers as `FlashIndexRootState`.
public enum IndexRootState: Sendable, Equatable {
    /// No scan or root rescan has looked at it yet; also any state a newer core adds.
    case unread
    /// The last look read it.
    case read
    /// Its volume is absent: its entries are kept, hidden, for up to 30 days.
    case unreachable
    /// Nothing is there on a mounted volume.
    case missing
    /// At or below a blocked path.
    case blocked
    /// Unreachable for 30 days: its entries were dropped until it returns.
    case expired

    init(raw: UInt32) {
        self =
            switch raw {
            case FLASH_INDEX_ROOT_STATE_READ.rawValue: .read
            case FLASH_INDEX_ROOT_STATE_UNREACHABLE.rawValue: .unreachable
            case FLASH_INDEX_ROOT_STATE_MISSING.rawValue: .missing
            case FLASH_INDEX_ROOT_STATE_BLOCKED.rawValue: .blocked
            case FLASH_INDEX_ROOT_STATE_EXPIRED.rawValue: .expired
            default: .unread
            }
    }
}

/// One root as the core spells it (the prefix change paths must start with), with its state.
public struct IndexRoot: Sendable, Equatable {
    public let path: String
    public let state: IndexRootState

    public init(path: String, state: IndexRootState) {
        self.path = path
        self.state = state
    }
}

extension Core {
    /// Every root `[files] roots` expands to, in config order and the core's spelling, with its
    /// state. Reads the core's memory only, so it is cheap and may run on any thread.
    public func indexRoots() throws(FlashError) -> [IndexRoot] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_index_roots(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_ROOTS.rawValue, minimumRecordSize: MemoryLayout<FlashIndexRootRecord>.size
        ) { (list) throws(FlashError) in
            var out: [IndexRoot] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashIndexRootRecord.self)
                out.append(IndexRoot(path: try list.text(raw.path), state: IndexRootState(raw: raw.state)))
            }
            return out
        }
    }
}

extension Core {
    /// Starts a walk of the folders in `[files] roots` and returns at once. Progress arrives as
    /// `.indexProgress` events; the last one has state `.ready`. The core never scans on its own:
    /// call this when the index is `.empty` or stale, or after the user changes `[files]`.
    public func scanFiles() throws(FlashError) {
        try check { flash_index_scan(handle, $0) }
    }

    /// Hands the core one batch of file changes and returns at once; `cursor` is the FSEvents id
    /// after this batch (0 = none). Returns how many changes were skipped because a path was not
    /// UTF-8, which a Swift `String` can never be, so 0. Build each path with
    /// `String(validatingCString:)` and leave out the ones it refuses: `String(cString:)` would
    /// repair the bytes into a valid path that names a different file.
    @discardableResult
    public func filesChanged(_ changes: [FileChange], cursor: UInt64) throws(FlashError) -> Int {
        // Every path in one buffer and every record in one array, so one call costs two pinned
        // allocations whatever the batch holds.
        var packer = TextPacker()
        var records: [CFlash.FlashFileChange] = []
        records.reserveCapacity(changes.count)
        for change in changes {
            records.append(
                CFlash.FlashFileChange(
                    kind: change.kind.native, is_dir: change.isDirectory ? 1 : 0, reserved: 0,
                    path: packer.appendRef(change.path), old_path: packer.appendRef(change.oldPath)))
        }
        var skipped: UInt32 = 0
        try packer.withBytes { (textBuffer) throws(FlashError) in
            try records.withUnsafeBufferPointer { (recordBuffer) throws(FlashError) in
                var batch = FlashFileBatch(
                    struct_size: UInt32(MemoryLayout<FlashFileBatch>.size),
                    record_size: UInt32(MemoryLayout<CFlash.FlashFileChange>.stride),
                    records: recordBuffer.baseAddress, count: recordBuffer.count,
                    text: textBuffer.baseAddress, text_len: textBuffer.count, cursor: cursor)
                try check { flash_files_changed(handle, &batch, &skipped, $0) }
            }
        }
        return Int(skipped)
    }

    /// The file index's state, counts, cursor and flags.
    public func indexStatus() throws(FlashError) -> IndexStatus {
        var raw = FlashIndexStatus()
        try check { flash_index_status(handle, &raw, UInt32(MemoryLayout<FlashIndexStatus>.size), $0) }
        return IndexStatus(copying: raw)
    }
}

/// How hard the file index works; same numbers as `FlashIndexPriority`.
public enum IndexPriority: Sendable {
    /// Utility priority and the walk's usual threads (the default).
    case normal
    /// Background priority and one walking thread, for Low Power Mode or a hot Mac.
    case low

    var native: UInt32 {
        switch self {
        case .normal: FLASH_INDEX_PRIORITY_NORMAL.rawValue
        case .low: FLASH_INDEX_PRIORITY_LOW.rawValue
        }
    }
}

extension Core {
    /// Sets the folders Flash cannot read without a system prompt. A scan lists such a folder but
    /// never opens anything at or below it, a change there is skipped before the disk is touched,
    /// and entries already indexed below it go. The list replaces the previous one and is not
    /// saved: set it after every start, before the first scan or change batch. Each path must be
    /// absolute with no empty, `.` or `..` component; at most 64 of them.
    public func setBlockedPaths(_ paths: [String]) throws(FlashError) {
        try withPathList(paths) { list, err in
            flash_files_set_blocked(handle, list, err)
        }
    }

    /// Supplies app-read project paths for `source` (ordered most recent first).
    public func projectsSupply(source: ProjectSource, paths: [String]) throws(FlashError) {
        try withPathList(paths) { list, err in
            flash_projects_supply(handle, source.rawValue, list, err)
        }
    }

    private func withPathList(
        _ paths: [String],
        _ body: (UnsafePointer<FlashPathList>, UnsafeMutablePointer<UnsafeMutablePointer<CFlash.FlashError>?>) ->
            UInt32
    ) throws(FlashError) {
        // One buffer for every path and one ref array, as `filesChanged` packs its batch.
        var packer = TextPacker()
        var refs: [FlashTextRef] = []
        refs.reserveCapacity(paths.count)
        for path in paths {
            refs.append(packer.appendRef(path))
        }
        try packer.withBytes { (textBuffer) throws(FlashError) in
            try refs.withUnsafeBufferPointer { (refBuffer) throws(FlashError) in
                var list = FlashPathList(
                    struct_size: UInt32(MemoryLayout<FlashPathList>.size), reserved: 0,
                    paths: refBuffer.baseAddress, count: refBuffer.count, text: textBuffer.baseAddress,
                    text_len: textBuffer.count)
                try check { body(&list, $0) }
            }
        }
    }

    /// Sets how hard scans and the indexer work; a running scan takes it at its next folder.
    public func setIndexPriority(_ priority: IndexPriority) throws(FlashError) {
        try check { flash_index_set_priority(handle, priority.native, $0) }
    }
}
