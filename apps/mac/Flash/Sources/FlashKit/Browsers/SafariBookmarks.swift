import FlashCore
import Foundation

/// Reads Safari's binary `Bookmarks.plist` and produces `BookmarkRecord` values for the core.
///
/// Never logs URLs, titles, folder names, or file paths; returns only parsed records and a
/// privacy-safe outcome word for logging.
public enum SafariBookmarks {
    /// Maximum `Bookmarks.plist` size read into memory (16 MiB).
    public static let plistByteLimit = 16_777_216
    /// Maximum folder nesting depth walked in the property list tree.
    public static let depthLimit = 32
    /// Maximum bookmark records supplied per batch (matches core `MAX_SUPPLIED_BOOKMARKS`).
    public static let maxSuppliedRecords = 20_000
    /// Maximum UTF-8 byte length of a supplied bookmark id.
    public static let maxBookmarkIDBytes = 256
    /// Maximum UTF-8 byte length of a supplied URL.
    public static let maxURLBytes = 8_192
    /// Maximum UTF-8 byte length of a supplied bookmark title.
    public static let maxTitleBytes = 1_024

    /// Privacy-safe outcome of reading `Bookmarks.plist`.
    public enum ReadOutcome: String, Sendable, Equatable {
        case ok
        case missing
        case unreadable
        case tooLarge = "too_large"
        case invalidPlist = "invalid_plist"
    }

    /// Result of reading and walking `Bookmarks.plist`.
    public struct ReadResult: Sendable, Equatable {
        public let outcome: ReadOutcome
        public let records: [BookmarkRecord]
        public let skipped: Int
    }

    /// Returns `<home>/Library/Safari/Bookmarks.plist`.
    public static func plistURL(home: URL) -> URL {
        home.appendingPathComponent("Library", isDirectory: true)
            .appendingPathComponent("Safari", isDirectory: true)
            .appendingPathComponent("Bookmarks.plist", isDirectory: false)
    }

    /// Reads and parses `Bookmarks.plist` at `url` with a bounded 16 MiB cap.
    public static func read(at url: URL) -> ReadResult {
        let handle: FileHandle
        do {
            handle = try FileHandle(forReadingFrom: url)
        } catch let error as NSError {
            if isMissingFileError(error) {
                return ReadResult(outcome: .missing, records: [], skipped: 0)
            }
            return ReadResult(outcome: .unreadable, records: [], skipped: 0)
        }
        defer { try? handle.close() }

        let data: Data
        do {
            data = try handle.read(upToCount: plistByteLimit + 1) ?? Data()
        } catch {
            return ReadResult(outcome: .unreadable, records: [], skipped: 0)
        }
        if data.count > plistByteLimit {
            return ReadResult(outcome: .tooLarge, records: [], skipped: 0)
        }

        let plist: Any
        do {
            plist = try PropertyListSerialization.propertyList(from: data, options: [], format: nil)
        } catch {
            return ReadResult(outcome: .invalidPlist, records: [], skipped: 0)
        }
        guard let root = plist as? [String: Any] else {
            return ReadResult(outcome: .invalidPlist, records: [], skipped: 0)
        }

        var records: [BookmarkRecord] = []
        var skipped = 0
        var folders: [String] = []
        walk(
            node: root,
            depth: 0,
            isTopLevel: true,
            inReadingList: false,
            folders: &folders,
            records: &records,
            skipped: &skipped
        )
        return ReadResult(outcome: .ok, records: records, skipped: skipped)
    }

    private static func walk(
        node: [String: Any],
        depth: Int,
        isTopLevel: Bool,
        inReadingList: Bool,
        folders: inout [String],
        records: inout [BookmarkRecord],
        skipped: inout Int
    ) {
        if depth > depthLimit {
            skipped += 1
            return
        }

        if let kind = node["WebBookmarkType"] as? String, kind == "WebBookmarkTypeLeaf" {
            guard records.count < maxSuppliedRecords,
                let url = node["URLString"] as? String, !url.isEmpty,
                url.utf8.count <= maxURLBytes, !hasControlChar(url),
                let id = node["WebBookmarkUUID"] as? String, !id.isEmpty,
                id.utf8.count <= maxBookmarkIDBytes, !hasControlChar(id)
            else {
                skipped += 1
                return
            }
            let uriDict = node["URIDictionary"] as? [String: Any]
            let readingListNonSync = node["ReadingListNonSync"] as? [String: Any]
            let rawTitle: String =
                if inReadingList, let rlTitle = readingListNonSync?["Title"] as? String, !rlTitle.isEmpty {
                    rlTitle
                } else if let uriTitle = uriDict?["title"] as? String {
                    uriTitle
                } else {
                    ""
                }
            let title = truncateUTF8(stripControlChars(rawTitle), maxBytes: maxTitleBytes)
            records.append(
                BookmarkRecord(
                    id: id,
                    title: title,
                    url: url,
                    folder: folders.joined(separator: "\n")
                )
            )
            return
        }

        guard let children = node["Children"] as? [[String: Any]] else {
            if !isTopLevel {
                skipped += 1
            }
            return
        }

        let rawTitle = stripControlChars(
            (node["Title"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        ).trimmingCharacters(in: .whitespacesAndNewlines)
        let isReadingListRoot = depth == 1 && rawTitle == "com.apple.ReadingList"
        let folderLabel: String? =
            if isTopLevel || rawTitle.isEmpty {
                nil
            } else if isReadingListRoot {
                "Reading List"
            } else if rawTitle == "BookmarksBar" {
                "Favorites"
            } else {
                rawTitle
            }

        if let folderLabel {
            folders.append(folderLabel)
        }
        let nextReadingList = inReadingList || isReadingListRoot
        for child in children {
            walk(
                node: child,
                depth: depth + 1,
                isTopLevel: false,
                inReadingList: nextReadingList,
                folders: &folders,
                records: &records,
                skipped: &skipped
            )
        }
        if folderLabel != nil {
            folders.removeLast()
        }
    }

    private static func isMissingFileError(_ error: NSError) -> Bool {
        if error.domain == NSCocoaErrorDomain,
            error.code == NSFileReadNoSuchFileError || error.code == NSFileNoSuchFileError
        {
            return true
        }
        if error.domain == NSPOSIXErrorDomain && error.code == ENOENT {
            return true
        }
        if let underlying = error.userInfo[NSUnderlyingErrorKey] as? NSError {
            return isMissingFileError(underlying)
        }
        return false
    }

    private static func hasControlChar(_ text: String) -> Bool {
        text.utf8.contains { $0 < 0x20 || $0 == 0x7F }
    }

    private static func stripControlChars(_ text: String) -> String {
        guard hasControlChar(text) else { return text }
        return String(text.unicodeScalars.filter { $0.value >= 0x20 && $0.value != 0x7F })
    }

    private static func truncateUTF8(_ text: String, maxBytes: Int) -> String {
        guard text.utf8.count > maxBytes else { return text }
        var bytes = 0
        var end = text.startIndex
        while end < text.endIndex {
            let next = text.index(after: end)
            let charBytes = text[end..<next].utf8.count
            if bytes + charBytes > maxBytes {
                break
            }
            bytes += charBytes
            end = next
        }
        return String(text[..<end])
    }
}
