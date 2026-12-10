import CFlash

/// What kind of `flash://` link was parsed.
public enum FlashLinkKind: UInt32, Sendable, Equatable {
    case item = 1
    case search = 2
}

/// A validated `flash://` link returned by `Core.parseLink(_:)`.
public struct FlashLink: Sendable, Equatable {
    public let kind: FlashLinkKind
    /// Target scope for a search link; `.root` for an item link.
    public let scope: SearchScope
    /// Decoded `text` query parameter; may be empty.
    public let text: String
    /// Decoded item key (`plugin:stable-id`) for an item link; empty for a search link.
    public let itemKey: String

    public init(kind: FlashLinkKind, scope: SearchScope, text: String, itemKey: String) {
        self.kind = kind
        self.scope = scope
        self.text = text
        self.itemKey = itemKey
    }
}

extension Core {
    /// Parses and validates a `flash://` link without checking whether the target item exists now.
    public func parseLink(_ url: String) throws(FlashError) -> FlashLink {
        var rawURL = url
        var block: UnsafeMutablePointer<FlashListHeader>?
        try rawURL.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_link_parse(handle, bytes.baseAddress, bytes.count, &block, $0) }
        }
        return try ListBlock.read(
            block,
            kind: FLASH_LIST_KIND_LINK.rawValue,
            minimumRecordSize: MemoryLayout<FlashLinkRecord>.size
        ) { list throws(FlashError) in
            guard list.count == 1 else {
                throw FlashError(kind: .internal, message: "flash_link_parse returned \(list.count) records")
            }
            let raw = list.record(0, as: FlashLinkRecord.self)
            guard let kind = FlashLinkKind(rawValue: raw.kind) else {
                throw FlashError(kind: .internal, message: "unknown link kind \(raw.kind)")
            }
            guard let scope = SearchScope(rawValue: raw.scope) else {
                throw FlashError(kind: .internal, message: "unknown link scope \(raw.scope)")
            }
            return FlashLink(
                kind: kind,
                scope: scope,
                text: try list.text(raw.text),
                itemKey: try list.text(raw.item_key)
            )
        }
    }

    /// Builds a single-row confirmation result block for `itemKey` with optional `text` argument.
    /// Replaces the resolvable block until a newer search is delivered.
    public func linkItemBlock(itemKey: String, text: String = "") throws(FlashError) -> ResultBlock {
        var key = itemKey
        var arg = text
        var block: UnsafeMutablePointer<FlashResultHeader>?
        try key.withTypedUTF8 { (keyBytes) throws(FlashError) in
            try arg.withTypedUTF8 { (textBytes) throws(FlashError) in
                try check {
                    flash_link_item_block(
                        handle, keyBytes.baseAddress, keyBytes.count,
                        textBytes.baseAddress, textBytes.count, &block, $0)
                }
            }
        }
        guard let block else {
            throw FlashError(kind: .internal, message: "flash_link_item_block returned no block")
        }
        return try ResultBlock(taking: block, offMainThread: false)
    }

    /// Formats an ASCII `flash://item/<percent-encoded itemKey>` link for a linkable item.
    public func link(for itemKey: String) throws(FlashError) -> String {
        var key = itemKey
        var out = FlashStr(ptr: nil, len: 0)
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_link_for(handle, bytes.baseAddress, bytes.count, &out, $0) }
        }
        defer { flash_string_free(out) }
        return string(out)
    }
}
