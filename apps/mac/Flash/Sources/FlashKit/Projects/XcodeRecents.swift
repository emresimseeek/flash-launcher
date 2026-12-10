import Foundation

/// Reads Xcode's recent project paths from macOS's shared-file-list archive (`com.apple.dt.xcode.sfl*`)
/// without resolving bookmarks or touching any project folder on disk.
public enum XcodeRecents {
    private static let filePrefix = "com.apple.dt.xcode.sfl"
    private static let maxPaths = 64
    private static let maxPathBytes = 4096

    /// Returns the shared-file-list directory under `home`.
    public static func sharedFileListFolder(home: URL) -> URL {
        home
            .appending(path: "Library", directoryHint: .isDirectory)
            .appending(path: "Application Support", directoryHint: .isDirectory)
            .appending(path: "com.apple.sharedfilelist", directoryHint: .isDirectory)
            .appending(
                path: "com.apple.LSSharedFileList.ApplicationRecentDocuments",
                directoryHint: .isDirectory
            )
    }

    /// Reads the highest-numbered `com.apple.dt.xcode.sfl*` in `folder` and returns up to 64
    /// absolute paths in archive order. Never resolves bookmarks. Returns `[]` on any failure.
    public static func recentPaths(in folder: URL) -> [String] {
        guard let fileURL = latestArchiveURL(in: folder),
            let data = try? Data(contentsOf: fileURL)
        else {
            return []
        }
        return decodePaths(from: data)
    }

    /// Decodes `NSKeyedArchiver` shared-file-list bytes into paths via bookmark resource values.
    public static func decodePaths(from data: Data) -> [String] {
        let allowed: [AnyClass] = [
            NSDictionary.self, NSArray.self, NSData.self, NSString.self,
            NSNumber.self, NSUUID.self, NSDate.self,
        ]
        guard
            let root = try? NSKeyedUnarchiver.unarchivedObject(ofClasses: allowed, from: data) as? NSDictionary,
            let items = root["items"] as? [Any]
        else {
            return []
        }
        var out: [String] = []
        out.reserveCapacity(min(items.count, maxPaths))
        for item in items {
            if out.count >= maxPaths { break }
            guard let dict = item as? NSDictionary,
                let bookmark = dict["Bookmark"] as? Data,
                let values = URL.resourceValues(forKeys: [.pathKey], fromBookmarkData: bookmark),
                let path = values.path,
                isValidSupplyPath(path)
            else {
                continue
            }
            out.append(path)
        }
        return out
    }

    static func isValidSupplyPath(_ path: String) -> Bool {
        !path.isEmpty
            && path.hasPrefix("/")
            && !path.hasSuffix("/")
            && !path.contains("\0")
            && path.utf8.count <= maxPathBytes
    }

    private static func latestArchiveURL(in folder: URL) -> URL? {
        guard let names = try? FileManager.default.contentsOfDirectory(atPath: folder.path(percentEncoded: false))
        else {
            return nil
        }
        var best: (version: Int, name: String)?
        for name in names where name.hasPrefix(filePrefix) {
            let suffix = String(name.dropFirst(filePrefix.count))
            let version = Int(suffix) ?? 0
            if best == nil || version > best!.version {
                best = (version, name)
            }
        }
        return best.map { folder.appending(path: $0.name, directoryHint: .notDirectory) }
    }
}
