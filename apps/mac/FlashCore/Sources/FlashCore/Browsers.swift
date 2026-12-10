import CFlash
import Foundation

/// Consent/read state of one running browser in a `Core.setBrowserTabs` snapshot;
/// same numbers as `FlashBrowserTabsState`.
public enum BrowserTabsState: UInt32, Sendable, Equatable {
    case listed = 1
    case reading = 2
    case notAsked = 3
    case denied = 4
    case noAnswer = 5
    case failed = 6
}

/// Option bits for `BrowserTabRecord.flags`; same bits as `FLASH_BROWSER_TAB_FLAG_*`.
public struct BrowserTabFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let active = BrowserTabFlags(rawValue: UInt32(FLASH_BROWSER_TAB_FLAG_ACTIVE))
    public static let frontWindow = BrowserTabFlags(rawValue: UInt32(FLASH_BROWSER_TAB_FLAG_FRONT_WINDOW))
}

/// Option bits for `BrowserStateRecord.flags`; same bits as `FLASH_BROWSER_FLAG_*`.
public struct BrowserFlags: OptionSet, Sendable, Equatable {
    public let rawValue: UInt32

    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    public static let canReload = BrowserFlags(rawValue: UInt32(FLASH_BROWSER_FLAG_CAN_RELOAD))
}

/// One open browser tab passed inside `Core.setBrowserTabs(tabs:states:)`.
public struct BrowserTabRecord: Sendable, Equatable {
    public let app: String
    public let window: String
    public let tab: String
    public let title: String
    public let url: String
    public let flags: BrowserTabFlags

    public init(
        app: String,
        window: String,
        tab: String,
        title: String,
        url: String,
        flags: BrowserTabFlags = []
    ) {
        self.app = app
        self.window = window
        self.tab = tab
        self.title = title
        self.url = url
        self.flags = flags
    }
}

/// Per-browser consent and listing state passed inside `Core.setBrowserTabs(tabs:states:)`.
public struct BrowserStateRecord: Sendable, Equatable {
    public let app: String
    public let state: BrowserTabsState
    public let flags: BrowserFlags

    public init(app: String, state: BrowserTabsState, flags: BrowserFlags = []) {
        self.app = app
        self.state = state
        self.flags = flags
    }
}

private struct TabSpans {
    let app: TextPacker.Span
    let window: TextPacker.Span
    let tab: TextPacker.Span
    let title: TextPacker.Span
    let url: TextPacker.Span
    let flags: UInt32
}

extension Core {
    /// Supplies app-read bookmarks for `source` (currently Safari on macOS).
    public func bookmarksSupply(source: BookmarkSource, records: [BookmarkRecord]) throws(FlashError) {
        if records.isEmpty {
            try check { flash_bookmarks_supply(handle, source.rawValue, nil, 0, $0) }
            return
        }
        guard let count = UInt32(exactly: records.count) else {
            throw FlashError(kind: .invalidArgument, message: "bookmark record count overflow")
        }

        // Pack all UTF-8 bytes into one contiguous buffer so every FlashStr pointer stays valid
        // across the FFI call without per-record heap allocations.
        var packer = TextPacker()
        var spans: [(id: TextPacker.Span, title: TextPacker.Span, url: TextPacker.Span, folder: TextPacker.Span)] = []
        spans.reserveCapacity(records.count)
        for rec in records {
            spans.append(
                (
                    id: packer.append(rec.id),
                    title: packer.append(rec.title),
                    url: packer.append(rec.url),
                    folder: packer.append(rec.folder)
                ))
        }

        try packer.withBytes { buf throws(FlashError) in
            let native = spans.map { s in
                FlashBookmarkRecord(
                    id: TextPacker.slice(s.id, in: buf),
                    title: TextPacker.slice(s.title, in: buf),
                    url: TextPacker.slice(s.url, in: buf),
                    folder: TextPacker.slice(s.folder, in: buf)
                )
            }
            try native.withUnsafeBufferPointer { ptr throws(FlashError) in
                try check {
                    flash_bookmarks_supply(handle, source.rawValue, ptr.baseAddress, count, $0)
                }
            }
        }
    }

    /// Replaces the live browser tab snapshot held by the Search Tabs plugin while its scope is open.
    public func setBrowserTabs(tabs: [BrowserTabRecord], states: [BrowserStateRecord]) throws(FlashError) {
        guard let tabCount = UInt32(exactly: tabs.count),
            let stateCount = UInt32(exactly: states.count)
        else {
            throw FlashError(kind: .invalidArgument, message: "browser tab feed count overflow")
        }

        var packer = TextPacker()
        var tabSpans: [TabSpans] = []
        tabSpans.reserveCapacity(tabs.count)
        for t in tabs {
            tabSpans.append(
                TabSpans(
                    app: packer.append(t.app),
                    window: packer.append(t.window),
                    tab: packer.append(t.tab),
                    title: packer.append(t.title),
                    url: packer.append(t.url),
                    flags: t.flags.rawValue
                ))
        }
        var stateSpans: [(app: TextPacker.Span, state: UInt32, flags: UInt32)] = []
        stateSpans.reserveCapacity(states.count)
        for s in states {
            stateSpans.append((app: packer.append(s.app), state: s.state.rawValue, flags: s.flags.rawValue))
        }

        try packer.withBytes { buf throws(FlashError) in
            let nativeTabs = tabSpans.map { s in
                FlashBrowserTab(
                    app: TextPacker.slice(s.app, in: buf),
                    window: TextPacker.slice(s.window, in: buf),
                    tab: TextPacker.slice(s.tab, in: buf),
                    title: TextPacker.slice(s.title, in: buf),
                    url: TextPacker.slice(s.url, in: buf),
                    flags: s.flags,
                    reserved: 0
                )
            }
            let nativeStates = stateSpans.map { s in
                FlashBrowserState(
                    app: TextPacker.slice(s.app, in: buf),
                    state: s.state,
                    flags: s.flags
                )
            }
            try nativeTabs.withUnsafeBufferPointer { tabPtr throws(FlashError) in
                try nativeStates.withUnsafeBufferPointer { statePtr throws(FlashError) in
                    var feed = FlashBrowserTabsFeed(
                        struct_size: UInt32(MemoryLayout<FlashBrowserTabsFeed>.size),
                        tab_count: tabCount,
                        tabs: tabPtr.baseAddress,
                        state_count: stateCount,
                        reserved: 0,
                        states: statePtr.baseAddress
                    )
                    try check { flash_browser_tabs_set(handle, &feed, $0) }
                }
            }
        }
    }

    /// Parses address-bar text into an HTTP(S) URL, or throws `.notFound` when not a web URL.
    public func addressBarUrl(_ text: String) throws(FlashError) -> String {
        var raw = text
        var out = FlashStr(ptr: nil, len: 0)
        try raw.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_address_bar_url(handle, bytes.baseAddress, bytes.count, &out, $0) }
        }
        defer { flash_string_free(out) }
        return string(out)
    }
}
