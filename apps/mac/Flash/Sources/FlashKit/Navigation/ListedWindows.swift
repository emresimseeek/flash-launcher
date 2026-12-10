import Foundation

/// One listed window stored in the active Switch Windows session table.
public struct ListedWindowEntry: Sendable {
    public let token: String
    public let handle: WindowHandle
    public let pid: pid_t
    public let appName: String
    public let bundleID: String
    public let bundleURL: URL?
    public let isMinimized: Bool
    public let isFullScreen: Bool

    public init(
        token: String,
        handle: WindowHandle,
        pid: pid_t,
        appName: String,
        bundleID: String,
        bundleURL: URL?,
        isMinimized: Bool,
        isFullScreen: Bool
    ) {
        self.token = token
        self.handle = handle
        self.pid = pid
        self.appName = appName
        self.bundleID = bundleID
        self.bundleURL = bundleURL
        self.isMinimized = isMinimized
        self.isFullScreen = isFullScreen
    }
}

/// Per-scope-session token table mapping opaque `w<n>` tokens to AX window handles.
/// Preserves existing tokens across re-reads using `WindowHandle.matches(_:)` (`CFEqual`).
public struct WindowSessionTable: Sendable {
    private var entries: [ListedWindowEntry] = []
    private var byToken: [String: ListedWindowEntry] = [:]
    private var nextCounter: UInt64 = 1

    public init() {}

    /// All entries currently in the table.
    public var count: Int { entries.count }

    /// Looks up the window entry for `token`.
    public func entry(for token: String) -> ListedWindowEntry? {
        byToken[token]
    }

    /// Assigns an existing token if `handle` matches a previously listed window, otherwise allocates
    /// the next `w<n>` token.
    public mutating func assignToken(for handle: WindowHandle) -> String {
        if let existing = entries.first(where: { $0.handle.matches(handle) }) {
            return existing.token
        }
        let token = "w\(nextCounter)"
        nextCounter &+= 1
        return token
    }

    /// Replaces the visible set with `newEntries` while keeping `nextCounter` monotonic so a
    /// removed window's token is never reused in the same session. Duplicate tokens (e.g. an app
    /// returning two `CFEqual` AX window elements) are deduplicated, keeping the first occurrence.
    public mutating func replace(with newEntries: [ListedWindowEntry]) {
        var unique: [ListedWindowEntry] = []
        unique.reserveCapacity(newEntries.count)
        var map: [String: ListedWindowEntry] = Dictionary(minimumCapacity: newEntries.count)
        for entry in newEntries where map[entry.token] == nil {
            map[entry.token] = entry
            unique.append(entry)
        }
        entries = unique
        byToken = map
    }
}
