import Foundation

/// What the shelf learns about one staged path.
public typealias FileShelfProbeResult = (exists: Bool, byteSize: UInt64, isDirectory: Bool)

/// Looks at one staged path. It runs on the shelf's probe queue with dataless materialization off,
/// never on the main thread: a path on a dead server can block for a long time.
public typealias FileShelfProbe = @Sendable (URL) -> FileShelfProbeResult

/// One file or folder currently staged on the floating File Shelf.
public struct FileShelfItem: Equatable, Sendable {
    public let id: UUID
    public let url: URL
    public let standardizedPath: String
    public let displayName: String
    public let byteSize: UInt64
    public let isDirectory: Bool

    public init(
        id: UUID = UUID(),
        url: URL,
        byteSize: UInt64 = 0,
        isDirectory: Bool = false
    ) {
        let normalized = url.standardizedFileURL
        self.id = id
        self.url = normalized
        self.standardizedPath = normalized.path(percentEncoded: false)
        let last = normalized.lastPathComponent
        self.displayName = last.isEmpty ? self.standardizedPath : last
        self.byteSize = byteSize
        self.isDirectory = isDirectory
    }

    public var formattedSize: String {
        isDirectory ? "Folder" : FileShelfModel.formatBytes(byteSize)
    }
}

/// Outcome of adding one or more URLs to `FileShelfModel`.
public struct FileShelfAddResult: Equatable, Sendable {
    public let addedCount: Int
    public let duplicateCount: Int
    public let droppedByCapCount: Int
    public let missingCount: Int

    public init(addedCount: Int, duplicateCount: Int, droppedByCapCount: Int, missingCount: Int) {
        self.addedCount = addedCount
        self.duplicateCount = duplicateCount
        self.droppedByCapCount = droppedByCapCount
        self.missingCount = missingCount
    }
}

/// Pure, ordered state store for the floating File Shelf with deduplication and a 64-item cap.
public struct FileShelfModel: Equatable, Sendable {
    public let maxCount: Int
    public private(set) var items: [FileShelfItem] = []

    public init(maxCount: Int = FileShelfMetrics.maxCount) {
        self.maxCount = maxCount > 0 ? maxCount : FileShelfMetrics.maxCount
    }

    public var count: Int { items.count }
    public var isEmpty: Bool { items.isEmpty }

    public var totalBytes: UInt64 {
        items.reduce(into: 0) { sum, item in
            if !item.isDirectory {
                sum &+= item.byteSize
            }
        }
    }

    /// Compact badge text shown in the File Shelf header (count and total size).
    public var summaryText: String {
        guard !items.isEmpty else { return "Empty" }
        let noun = items.count == FileShelfMetrics.singleItemCount ? "item" : "items"
        let bytes = totalBytes
        if bytes == 0 {
            return "\(items.count) \(noun)"
        }
        return "\(items.count) \(noun) \u{00B7} \(Self.formatBytes(bytes))"
    }

    /// Adds file URLs with path normalization, deduplication, existence check, and `maxCount` cap.
    @discardableResult
    public mutating func add(
        urls: [URL],
        fileProbe: (URL) -> FileShelfProbeResult
    ) -> FileShelfAddResult {
        var existingPaths = Set(items.map(\.standardizedPath))
        var added = 0
        var duplicates = 0
        var droppedByCap = 0
        var missing = 0

        for rawURL in urls {
            guard rawURL.isFileURL else {
                missing += 1
                continue
            }
            let normalized = rawURL.standardizedFileURL
            let path = normalized.path(percentEncoded: false)
            guard !path.isEmpty else {
                missing += 1
                continue
            }
            if existingPaths.contains(path) {
                duplicates += 1
                continue
            }
            let info = fileProbe(normalized)
            guard info.exists else {
                missing += 1
                continue
            }
            guard items.count < maxCount else {
                droppedByCap += 1
                continue
            }
            let item = FileShelfItem(
                url: normalized,
                byteSize: info.byteSize,
                isDirectory: info.isDirectory
            )
            items.append(item)
            existingPaths.insert(path)
            added += 1
        }

        return FileShelfAddResult(
            addedCount: added,
            duplicateCount: duplicates,
            droppedByCapCount: droppedByCap,
            missingCount: missing
        )
    }

    /// Removes the item matching `id`.
    @discardableResult
    public mutating func remove(id: UUID) -> Bool {
        guard let index = items.firstIndex(where: { $0.id == id }) else { return false }
        items.remove(at: index)
        return true
    }

    /// Removes the item at `index` when valid.
    @discardableResult
    public mutating func remove(at index: Int) -> Bool {
        guard items.indices.contains(index) else { return false }
        items.remove(at: index)
        return true
    }

    /// Removes every item matching `indices`.
    @discardableResult
    public mutating func remove(indices: IndexSet) -> Int {
        var removed = 0
        for index in indices.sorted(by: >) where items.indices.contains(index) {
            items.remove(at: index)
            removed += 1
        }
        return removed
    }

    /// Clears the shelf and returns how many items were removed.
    @discardableResult
    public mutating func removeAll() -> Int {
        let count = items.count
        items.removeAll()
        return count
    }

    /// Drops items whose underlying files no longer exist on disk; returns how many were pruned.
    /// Judged per item, not per path, so an item staged again after a probe started is kept.
    @discardableResult
    public mutating func pruneMissing(isPresent: (FileShelfItem) -> Bool) -> Int {
        let before = items.count
        items.removeAll { !isPresent($0) }
        return before - items.count
    }

    /// Returns newline-joined paths for `indices` (or all items when `indices` is empty).
    public func joinedPaths(for indices: IndexSet = []) -> String {
        urls(for: indices).map { $0.path(percentEncoded: false) }.joined(separator: "\n")
    }

    /// Returns URLs for `indices` (or all shelf items when `indices` is empty).
    public func urls(for indices: IndexSet = []) -> [URL] {
        let picked = indices.compactMap { items.indices.contains($0) ? items[$0].url : nil }
        return picked.isEmpty ? items.map(\.url) : picked
    }

    /// Computes a right-edge resting frame inside `visibleFrame` for the File Shelf panel.
    public static func initialFrame(visibleFrame: NSRect) -> NSRect {
        let width = min(
            FileShelfMetrics.panelWidth,
            max(visibleFrame.width - FileShelfMetrics.screenMargin, FileShelfMetrics.emptyHintMaxWidth)
        )
        let height = min(
            FileShelfMetrics.panelHeight,
            max(visibleFrame.height - FileShelfMetrics.screenMargin, FileShelfMetrics.headerHeight)
        )
        let originX = max(visibleFrame.minX, visibleFrame.maxX - width - FileShelfMetrics.screenMargin)
        let originY = max(visibleFrame.minY, visibleFrame.midY - height / FileShelfMetrics.halfDivisor)
        return NSRect(x: originX.rounded(), y: originY.rounded(), width: width, height: height)
    }

    /// Human-readable byte count (`B`, `KB`, `MB`, `GB`).
    public static func formatBytes(_ bytes: UInt64) -> String {
        if bytes < FileShelfMetrics.kiloLimit {
            return "\(bytes) B"
        }
        if bytes < FileShelfMetrics.megaLimit {
            let value = Double(bytes) / FileShelfMetrics.byteUnit
            return String(format: "%.1f KB", value)
        }
        if bytes < FileShelfMetrics.gigaLimit {
            let value = Double(bytes) / (FileShelfMetrics.byteUnit * FileShelfMetrics.byteUnit)
            return String(format: "%.1f MB", value)
        }
        let value =
            Double(bytes)
            / (FileShelfMetrics.byteUnit * FileShelfMetrics.byteUnit * FileShelfMetrics.byteUnit)
        return String(format: "%.1f GB", value)
    }
}
