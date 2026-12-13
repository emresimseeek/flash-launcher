import CFlash
import Foundation

/// Lifecycle state of account sync. Unknown values from a newer core map to `.off`.
public enum SyncState: UInt32, Sendable, Equatable {
    case off = 0
    case idle = 1
    case syncing = 2
    case paused = 3
    case error = 4

    init(native: UInt32) {
        self = SyncState(rawValue: native) ?? .off
    }
}

/// Why sync is paused, stopped, or errored. Unknown values map to `.server`.
public enum SyncReason: UInt32, Sendable, Equatable {
    case none = 0
    case offline = 1
    case proxy = 2
    case proxyAutoUnsupported = 3
    case tls = 4
    case server = 5
    case rateLimited = 6
    case storageFull = 7
    case generationChanged = 8
    case accountSwitched = 9
    case sessionEnded = 10
    case secretStore = 11
    case erased = 12
    case e2eeKeyMissing = 13

    init(native: UInt32) {
        self = SyncReason(rawValue: native) ?? .server
    }
}

/// Bitmask of sync flags (`FLASH_SYNC_FLAG_*`).
public struct SyncFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let enabled = SyncFlags(rawValue: UInt32(FLASH_SYNC_FLAG_ENABLED))
    public static let settings = SyncFlags(rawValue: UInt32(FLASH_SYNC_FLAG_SETTINGS))
    public static let snippets = SyncFlags(rawValue: UInt32(FLASH_SYNC_FLAG_SNIPPETS))
    public static let quicklinks = SyncFlags(rawValue: UInt32(FLASH_SYNC_FLAG_QUICKLINKS))
    public static let plugins = SyncFlags(rawValue: UInt32(FLASH_SYNC_FLAG_PLUGINS))
    public static let conflictsLoaded = SyncFlags(rawValue: UInt32(FLASH_SYNC_FLAG_CONFLICTS_LOADED))
    public static let e2ee = SyncFlags(rawValue: UInt32(FLASH_SYNC_FLAG_E2EE))
}

/// Explicit sync request passed to `Core.requestSync(_:)`.
public enum SyncRequest: UInt32, Sendable, Equatable {
    case shown = 1
    case now = 2
    case conflicts = 3
    case erase = 4
}

/// Action on one conflict copy passed to `Core.resolveSyncConflict(id:action:)`.
public enum SyncConflictAction: UInt32, Sendable, Equatable {
    case restore = 1
    case delete = 2
}

/// Category of a conflicting sync item.
public enum SyncItemKind: UInt32, Sendable, Equatable {
    case unknown = 0
    case setting = 1
    case pluginSettings = 2
    case snippet = 3
    case quicklink = 4
    case plugin = 5
    case note = 6
    case task = 7

    init(native: UInt32) {
        self = SyncItemKind(rawValue: native) ?? .unknown
    }
}

/// Snapshot of account sync returned by `Core.sync()`.
public struct SyncRecord: Sendable, Equatable {
    public let state: SyncState
    public let reason: SyncReason
    public let flags: SyncFlags
    public let hostStatus: Int32
    public let lastSyncedAt: Int64
    public let itemsUsed: UInt32
    public let itemsLimit: UInt32
    public let bytesUsed: UInt64
    public let bytesLimit: UInt64
    public let conflictsCount: UInt32
    public let tooLargeCount: UInt32
    public let heldCount: UInt32
    public let offeredCount: UInt32
    public let pendingCount: UInt32

    public init(
        state: SyncState = .off,
        reason: SyncReason = .none,
        flags: SyncFlags = [],
        hostStatus: Int32 = 0,
        lastSyncedAt: Int64 = 0,
        itemsUsed: UInt32 = 0,
        itemsLimit: UInt32 = 5_000,
        bytesUsed: UInt64 = 0,
        bytesLimit: UInt64 = 10_485_760,
        conflictsCount: UInt32 = 0,
        tooLargeCount: UInt32 = 0,
        heldCount: UInt32 = 0,
        offeredCount: UInt32 = 0,
        pendingCount: UInt32 = 0
    ) {
        self.state = state
        self.reason = reason
        self.flags = flags
        self.hostStatus = hostStatus
        self.lastSyncedAt = lastSyncedAt
        self.itemsUsed = itemsUsed
        self.itemsLimit = itemsLimit
        self.bytesUsed = bytesUsed
        self.bytesLimit = bytesLimit
        self.conflictsCount = conflictsCount
        self.tooLargeCount = tooLargeCount
        self.heldCount = heldCount
        self.offeredCount = offeredCount
        self.pendingCount = pendingCount
    }
}

/// One retained conflict copy returned by `Core.syncConflicts()`.
public struct SyncConflictRecord: Sendable, Equatable, Identifiable {
    public let id: Int64
    public let changedAt: Int64
    public let lostAt: Int64
    public let keptUntil: Int64
    public let kind: SyncItemKind
    public let isCurrentDeleted: Bool
    public let itemKey: String
    public let title: String
    public let preview: String

    public init(
        id: Int64,
        changedAt: Int64,
        lostAt: Int64,
        keptUntil: Int64,
        kind: SyncItemKind,
        isCurrentDeleted: Bool,
        itemKey: String,
        title: String,
        preview: String
    ) {
        self.id = id
        self.changedAt = changedAt
        self.lostAt = lostAt
        self.keptUntil = keptUntil
        self.kind = kind
        self.isCurrentDeleted = isCurrentDeleted
        self.itemKey = itemKey
        self.title = title
        self.preview = preview
    }
}

extension Core {
    /// Lock-free read of the current sync status record.
    public func sync() throws(FlashError) -> SyncRecord {
        var raw: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_sync_get(handle, &raw, $0) }
        return try ListBlock.read(
            raw, kind: FLASH_LIST_KIND_SYNC.rawValue,
            minimumRecordSize: MemoryLayout<FlashSyncRecord>.size
        ) { block throws(FlashError) in
            guard block.count == 1 else {
                throw FlashError(kind: .internal, message: "sync list block did not contain 1 record")
            }
            let rec = block.record(0, as: FlashSyncRecord.self)
            return SyncRecord(
                state: SyncState(native: rec.state),
                reason: SyncReason(native: rec.reason),
                flags: SyncFlags(rawValue: rec.flags),
                hostStatus: rec.host_status,
                lastSyncedAt: rec.last_synced_at,
                itemsUsed: rec.items_used,
                itemsLimit: rec.items_limit,
                bytesUsed: rec.bytes_used,
                bytesLimit: rec.bytes_limit,
                conflictsCount: rec.conflicts_count,
                tooLargeCount: rec.too_large_count,
                heldCount: rec.held_count,
                offeredCount: rec.offered_count,
                pendingCount: rec.pending_count
            )
        }
    }

    /// Lock-free read of the RAM-only sync conflict list.
    public func syncConflicts() throws(FlashError) -> [SyncConflictRecord] {
        var raw: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_sync_conflicts(handle, &raw, $0) }
        return try ListBlock.read(
            raw, kind: FLASH_LIST_KIND_SYNC_CONFLICTS.rawValue,
            minimumRecordSize: MemoryLayout<FlashSyncConflictRecord>.size
        ) { block throws(FlashError) in
            var out: [SyncConflictRecord] = []
            out.reserveCapacity(block.count)
            for i in 0..<block.count {
                let rec = block.record(i, as: FlashSyncConflictRecord.self)
                out.append(
                    SyncConflictRecord(
                        id: rec.id,
                        changedAt: rec.changed_at,
                        lostAt: rec.lost_at,
                        keptUntil: rec.kept_until,
                        kind: SyncItemKind(native: rec.kind),
                        isCurrentDeleted: (rec.flags & UInt32(FLASH_SYNC_CONFLICT_FLAG_CURRENT_DELETED)) != 0,
                        itemKey: try block.text(rec.item_key),
                        title: try block.text(rec.title),
                        preview: try block.text(rec.preview)
                    )
                )
            }
            return out
        }
    }

    /// Queues a sync request (`.shown`, `.now`, `.conflicts`, `.erase`). Non-blocking.
    public func requestSync(_ request: SyncRequest) throws(FlashError) {
        try check { flash_sync_request(handle, request.rawValue, $0) }
    }

    /// Queues restoring or deleting one conflict copy by id. Non-blocking.
    public func resolveSyncConflict(id: Int64, action: SyncConflictAction) throws(FlashError) {
        try check { flash_sync_resolve_conflict(handle, id, action.rawValue, $0) }
    }
}
