import Darwin
import FlashCore
import Foundation
import UniformTypeIdentifiers

/// Metadata of one candidate file returned by a `ScreenshotListing` implementation.
public struct ScreenshotDirEntry: Sendable, Equatable {
    public let path: String
    public let createdMs: Int64
    public let sizeBytes: UInt64
    public let isDataless: Bool

    public init(path: String, createdMs: Int64, sizeBytes: UInt64, isDataless: Bool) {
        self.path = path
        self.createdMs = createdMs
        self.sizeBytes = sizeBytes
        self.isDataless = isDataless
    }
}

/// Lists regular non-hidden `public.image` files directly inside one folder without materializing
/// dataless files or crossing symlinks.
public protocol ScreenshotListing: Sendable {
    func listImages(in folder: String, diskStat: any DiskStat) -> [ScreenshotDirEntry]
}

/// Strategy selecting which regular image files in a screenshot folder count as screenshots.
public protocol ScreenshotMark: Sendable {
    var logLabel: String { get }
    func hasScreenshotMark(path: String) -> Bool
}

public struct SystemScreenshotListing: ScreenshotListing {
    private static let millisecondsPerSecond: Int = 1_000

    public init() {}

    public func listImages(in folder: String, diskStat: any DiskStat) -> [ScreenshotDirEntry] {
        withMaterializationOff {
            let folderURL = URL(filePath: folder, directoryHint: .isDirectory)
            let keys: Set<URLResourceKey> = [
                .creationDateKey,
                .contentModificationDateKey,
                .fileSizeKey,
                .isRegularFileKey,
                .contentTypeKey,
            ]
            guard
                let urls = try? FileManager.default.contentsOfDirectory(
                    at: folderURL,
                    includingPropertiesForKeys: Array(keys),
                    options: [.skipsHiddenFiles]
                )
            else { return [] }

            var out: [ScreenshotDirEntry] = []
            out.reserveCapacity(urls.count)
            for entryURL in urls {
                let entryPath = entryURL.path(percentEncoded: false)
                let st = diskStat.lstat(entryPath)
                if st?.isDirectory == true || st?.isLink == true {
                    continue
                }
                let values = try? entryURL.resourceValues(forKeys: keys)
                guard values?.isRegularFile == true || (values?.isRegularFile == nil && st != nil) else {
                    continue
                }
                let type = values?.contentType ?? UTType(filenameExtension: entryURL.pathExtension)
                guard let type, type.conforms(to: .image) else {
                    continue
                }
                let date = values?.creationDate ?? values?.contentModificationDate ?? Date(timeIntervalSince1970: 0)
                let createdMs = max(
                    0,
                    Int64((date.timeIntervalSince1970 * Double(Self.millisecondsPerSecond)).rounded()))
                let sizeBytes = UInt64(max(0, values?.fileSize ?? 0))
                out.append(
                    ScreenshotDirEntry(
                        path: entryPath,
                        createdMs: createdMs,
                        sizeBytes: sizeBytes,
                        isDataless: st?.isDataless == true
                    )
                )
            }
            return out
        }
    }
}

public struct XattrScreenshotMark: ScreenshotMark {
    public let logLabel = "xattr"

    public init() {}

    public func hasScreenshotMark(path: String) -> Bool {
        withMaterializationOff {
            path.withCString { cPath in
                getxattr(cPath, "com.apple.metadata:kMDItemIsScreenCapture", nil, 0, 0, XATTR_NOFOLLOW) >= 0
            }
        }
    }
}

/// Explicit fallback strategy counting every regular `public.image` file in a screenshot folder.
public struct AllImagesScreenshotMark: ScreenshotMark {
    public let logLabel = "all"

    public init() {}

    public func hasScreenshotMark(path: String) -> Bool { true }
}

/// Output of one off-main screenshot scan.
public struct ScreenshotReadResult: Sendable, Equatable {
    public let records: [ScreenshotRecord]
    public let datalessPaths: Set<String>
    public let allBlocked: Bool
    public let skippedTiming: Bool
    public let elapsedMs: Int
}

/// Scans resolved screenshot folders on a utility queue and shapes up to `maxRecords` entries
/// newest-first for the core.
public enum ScreenshotReader {
    public static let maxRecords = 5_000
    public static let blockedMessage = "Needs Full Disk Access: allow it in Settings > Files."
    public static let emptyMessage = "No screenshots found."

    public static func read(
        context: ScreenshotFoldersContext,
        listing: any ScreenshotListing = SystemScreenshotListing(),
        mark: any ScreenshotMark = XattrScreenshotMark(),
        log: LogSink
    ) -> ScreenshotReadResult {
        let startedNs = uptimeNanoseconds()
        let resolved = ScreenshotFolders.resolve(context)
        if resolved.skippedTiming {
            let ms = Int((uptimeNanoseconds() &- startedNs) / 1_000_000)
            log.write(.info, "screenshots read skipped=timing")
            return ScreenshotReadResult(
                records: [], datalessPaths: [], allBlocked: false, skippedTiming: true, elapsedMs: ms)
        }
        if resolved.allBlocked {
            let ms = Int((uptimeNanoseconds() &- startedNs) / 1_000_000)
            log.write(
                .info,
                "screenshots read folders=\(resolved.foldersCount) blocked=\(resolved.blockedCount) files=0 kept=0 ms=\(ms) mark=none"
            )
            return ScreenshotReadResult(
                records: [], datalessPaths: [], allBlocked: true, skippedTiming: false, elapsedMs: ms)
        }

        var entries: [ScreenshotDirEntry] = []
        var seenPaths = Set<String>()
        for folder in resolved.readable {
            for item in listing.listImages(in: folder, diskStat: context.diskStat)
            where seenPaths.insert(item.path).inserted {
                entries.append(item)
            }
        }

        let selected = entries.filter { mark.hasScreenshotMark(path: $0.path) }
        let markLabel = mark.logLabel

        let sorted = selected.sorted { lhs, rhs in
            if lhs.createdMs != rhs.createdMs {
                return lhs.createdMs > rhs.createdMs
            }
            return lhs.path.utf8.lexicographicallyPrecedes(rhs.path.utf8)
        }
        let kept = Array(sorted.prefix(maxRecords))
        let records = kept.map { ScreenshotRecord(createdMs: $0.createdMs, sizeBytes: $0.sizeBytes, path: $0.path) }
        let dataless = Set(kept.filter(\.isDataless).map(\.path))
        let ms = Int((uptimeNanoseconds() &- startedNs) / 1_000_000)
        log.write(
            .info,
            "screenshots read folders=\(resolved.foldersCount) blocked=\(resolved.blockedCount) files=\(entries.count) kept=\(records.count) ms=\(ms) mark=\(markLabel)"
        )
        return ScreenshotReadResult(
            records: records,
            datalessPaths: dataless,
            allBlocked: false,
            skippedTiming: false,
            elapsedMs: ms
        )
    }
}
