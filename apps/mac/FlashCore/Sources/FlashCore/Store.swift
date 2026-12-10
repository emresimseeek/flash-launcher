import CFlash
import Foundation

/// Kind of one line in a `Core.storeDetail(itemKey:)` list. Append-only.
public enum StoreLineKind: UInt32, Sendable, Equatable {
    case title = 0
    case byline = 1
    case paragraph = 2
    case heading = 3
    case item = 4
    case itemNone = 5
    case note = 6
    case warning = 7
    case code = 8
}

/// One typed detail line returned by `Core.storeDetail(itemKey:)`.
public struct StoreDetailLine: Sendable, Equatable {
    /// Line role for layout, or `nil` for a kind newer than this wrapper.
    public let kind: StoreLineKind?
    /// Raw ABI kind value.
    public let rawKind: UInt32
    /// True when this line marks a right added by a pending update.
    public let isNew: Bool
    /// UTF-8 line text.
    public let text: String

    public init(kind: StoreLineKind?, rawKind: UInt32? = nil, isNew: Bool = false, text: String) {
        self.kind = kind
        self.rawKind = rawKind ?? kind?.rawValue ?? 0
        self.isNew = isNew
        self.text = text
    }
}

/// Kind of a store notice (`StoreNoticeEvent.kind`). Append-only.
public enum StoreNoticeKind: UInt32, Sendable, Equatable {
    case revoked = 1
    case checkStale = 2
    case updateRights = 3
}

/// Payload for `.storeNotice`, copied inside the core callback before returning.
public struct StoreNoticeEvent: Sendable, Equatable {
    public let kind: StoreNoticeKind?
    public let rawKind: UInt32
    public let noticeId: UInt64
    public let title: String
    public let body: String

    public init(kind: StoreNoticeKind?, rawKind: UInt32? = nil, noticeId: UInt64, title: String, body: String) {
        self.kind = kind
        self.rawKind = rawKind ?? kind?.rawValue ?? 0
        self.noticeId = noticeId
        self.title = title
        self.body = body
    }

    init(copying raw: CFlash.FlashStoreNoticeEvent) {
        self.init(
            kind: StoreNoticeKind(rawValue: raw.kind),
            rawKind: raw.kind,
            noticeId: raw.notice_id,
            title: string(raw.title),
            body: string(raw.body)
        )
    }
}

extension Core {
    /// Returns the typed detail lines for `itemKey` (`store:native.<name>`, `store:<id>`,
    /// `storefile:<idx>`, or `storesub:<id>`). Reads RAM only.
    public func storeDetail(itemKey: String) throws(FlashError) -> [StoreDetailLine] {
        var key = itemKey
        var block: UnsafeMutablePointer<FlashListHeader>?
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check {
                flash_store_detail(handle, bytes.baseAddress, bytes.count, &block, $0)
            }
        }
        return try ListBlock.read(
            block,
            kind: FLASH_LIST_KIND_STORE_DETAIL.rawValue,
            minimumRecordSize: MemoryLayout<FlashStoreDetailLine>.size
        ) { (list) throws(FlashError) in
            var out: [StoreDetailLine] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashStoreDetailLine.self)
                out.append(
                    StoreDetailLine(
                        kind: StoreLineKind(rawValue: raw.kind),
                        rawKind: raw.kind,
                        isNew: raw.flags & UInt32(FLASH_STORE_LINE_FLAG_NEW) != 0,
                        text: try list.text(raw.text)
                    ))
            }
            return out
        }
    }

    /// Walks `folder`, runs plugin checks, and prepares a publish draft for `"store-publish"`.
    /// Blocks on disk I/O: never call on the main thread.
    public func storePublishPrepare(folder: URL) throws(FlashError) {
        var path = folder.path(percentEncoded: false)
        try path.withTypedUTF8 { (bytes) throws(FlashError) in
            try check {
                flash_store_publish_prepare(handle, bytes.baseAddress, bytes.count, $0)
            }
        }
    }

    /// Test hook: redirects store index/blob fetches to a local fixture folder and pins its root key.
    public func testSetStoreSource(folder: String, rootKeyHex: String) throws(FlashError) {
        var folderStr = folder
        var keyStr = rootKeyHex
        try folderStr.withTypedUTF8 { (fBytes) throws(FlashError) in
            try keyStr.withTypedUTF8 { (kBytes) throws(FlashError) in
                try check {
                    flash_test_set_store_source(
                        handle, fBytes.baseAddress, fBytes.count, kBytes.baseAddress, kBytes.count, $0)
                }
            }
        }
    }
}
