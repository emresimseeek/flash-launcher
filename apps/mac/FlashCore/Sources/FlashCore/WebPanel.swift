import CFlash

/// Decision for one address in Flash's web panel (`FlashWebTarget`).
public enum WebTarget: UInt32, Sendable, Equatable {
    /// Never loaded; the app cancels navigation and reports why.
    case refused = 0
    /// Allowed inside Flash's web panel.
    case panel = 1
    /// `mailto:` handed to the system on a user's link click.
    case os = 2
}

/// Flags returned by `Core.webCheck(_:)` (`FLASH_WEB_CHECK_FLAG_*`).
public struct WebCheckFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }

    /// The address uses plain `http` on a local host.
    public static let notSecure = WebCheckFlags(rawValue: UInt32(FLASH_WEB_CHECK_FLAG_NOT_SECURE))
}

/// Result of `Core.webCheck(_:)`.
public struct WebCheck: Sendable, Equatable {
    public let target: WebTarget
    public let flags: WebCheckFlags
    /// Host substring sliced directly from the input address (empty unless `.panel`).
    public let host: String
    /// Milliseconds a hidden launcher may keep this page; 0 means free at the hide.
    public let keepMs: UInt32

    public init(target: WebTarget, flags: WebCheckFlags, host: String, keepMs: UInt32) {
        self.target = target
        self.flags = flags
        self.host = host
        self.keepMs = keepMs
    }
}

/// Page state bits passed to `Core.webActions(state:)` (`FLASH_WEB_STATE_*`).
public struct WebState: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }

    public static let canGoBack = WebState(rawValue: UInt32(FLASH_WEB_STATE_CAN_GO_BACK))
    public static let canGoForward = WebState(rawValue: UInt32(FLASH_WEB_STATE_CAN_GO_FORWARD))
    public static let loading = WebState(rawValue: UInt32(FLASH_WEB_STATE_LOADING))
}

/// Flags passed to `Core.webVisit(url:title:flags:)` (`FLASH_WEB_VISIT_FLAG_*`).
public struct WebVisitFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }

    /// Update the title of the address without counting a visit.
    public static let titleOnly = WebVisitFlags(rawValue: UInt32(FLASH_WEB_VISIT_FLAG_TITLE_ONLY))
}

extension Core {
    /// Classifies `url` for Flash's web panel. Pure, RAM-only, lock-free, allowed inside the
    /// event callback, never logs the address.
    public func webCheck(_ url: String) throws(FlashError) -> WebCheck {
        var copy = url
        var raw = FlashWebCheck(
            struct_size: 0, target: 0, flags: 0, host_offset: 0, host_len: 0, keep_ms: 0
        )
        let host: String = try copy.withTypedUTF8 { (bytes) throws(FlashError) in
            try check {
                flash_web_check(
                    handle, bytes.baseAddress, bytes.count, &raw,
                    UInt32(MemoryLayout<FlashWebCheck>.size), $0)
            }
            let start = Int(raw.host_offset)
            let len = Int(raw.host_len)
            if len > 0, start >= 0, start + len <= bytes.count {
                let slice = UnsafeBufferPointer(
                    rebasing: bytes[start..<(start + len)]
                )
                return String(decoding: slice, as: UTF8.self)
            }
            return ""
        }
        let target = WebTarget(rawValue: raw.target) ?? .refused
        return WebCheck(
            target: target,
            flags: WebCheckFlags(rawValue: raw.flags),
            host: host,
            keepMs: raw.keep_ms
        )
    }

    /// Returns the web panel's ⌘K actions for `state`. Lock-free and allowed inside the event
    /// callback.
    public func webActions(state: WebState) throws(FlashError) -> [RowAction] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_web_actions(handle, state.rawValue, &block, $0) }
        return try Self.decodeRowActions(block)
    }

    /// Records a web panel visit (or title-only update) asynchronously through the writer thread.
    /// Must not be called from inside the event callback.
    public func webVisit(url: String, title: String = "", flags: WebVisitFlags = []) throws(FlashError) {
        var packer = TextPacker()
        let urlSpan = packer.append(url)
        let titleSpan = packer.append(title)
        try packer.withBytes { (all) throws(FlashError) in
            var raw = FlashWebVisit(
                struct_size: UInt32(MemoryLayout<FlashWebVisit>.size),
                flags: flags.rawValue,
                url: TextPacker.slice(urlSpan, in: all),
                title: TextPacker.slice(titleSpan, in: all)
            )
            try check { flash_web_visit(handle, &raw, $0) }
        }
    }

    /// Removes one web history entry by `id`, waiting for disk commit and posting `resultsStale`.
    public func webHistoryDelete(id: Int64) throws(FlashError) {
        try check { flash_web_history_delete(handle, id, $0) }
    }

    /// Removes every web history entry, returning how many rows went.
    @discardableResult
    public func webHistoryClear() throws(FlashError) -> UInt64 {
        var removed: UInt64 = 0
        try check { flash_web_history_clear(handle, &removed, $0) }
        return removed
    }
}
