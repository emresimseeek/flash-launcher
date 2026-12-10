import CoreGraphics
import Foundation

/// Direction for reordering a checklist item up or down by one slot.
public enum QuickChecklistMoveDirection: Equatable, Sendable {
    case up
    case down
}

/// One checklist entry persisted locally as JSON inside Flash's data directory.
public struct QuickChecklistItem: Equatable, Sendable, Codable, Identifiable {
    public let id: UUID
    public var text: String
    public var isDone: Bool
    public let createdAt: Date

    public init(id: UUID = UUID(), text: String, isDone: Bool = false, createdAt: Date = Date()) {
        self.id = id
        self.text = text
        self.isDone = isDone
        self.createdAt = createdAt
    }
}

/// Immutable snapshot rendered by `QuickChecklistOverlayPanel` and synced to `AppModel`.
public struct QuickChecklistSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let items: [QuickChecklistItem]
    public let completedCount: Int
    public let totalCount: Int
    public let progressFraction: Double
    public let headerTitle: String

    public init(
        isShown: Bool,
        items: [QuickChecklistItem],
        completedCount: Int,
        totalCount: Int,
        progressFraction: Double,
        headerTitle: String
    ) {
        self.isShown = isShown
        self.items = items
        self.completedCount = completedCount
        self.totalCount = totalCount
        self.progressFraction = progressFraction
        self.headerTitle = headerTitle
    }
}

/// Persistence seam for atomic JSON checklist storage or in-memory test storage.
@MainActor
public protocol QuickChecklistStore: AnyObject {
    func load() -> [QuickChecklistItem]
    func save(_ items: [QuickChecklistItem])
}

/// In-memory store used in headless tests and `--settings-store memory`.
@MainActor
public final class InMemoryQuickChecklistStore: QuickChecklistStore {
    public private(set) var storedItems: [QuickChecklistItem]
    public private(set) var saveCount = 0

    public init(initialItems: [QuickChecklistItem] = []) {
        self.storedItems = Array(initialItems.prefix(QuickChecklistMetrics.maxItems))
    }

    public func load() -> [QuickChecklistItem] {
        storedItems
    }

    public func save(_ items: [QuickChecklistItem]) {
        storedItems = Array(items.prefix(QuickChecklistMetrics.maxItems))
        saveCount += 1
    }
}

/// Atomic JSON file store persisted inside Flash's data directory (`quick-checklist.json`).
@MainActor
public final class FileQuickChecklistStore: QuickChecklistStore {
    public let fileURL: URL

    public init(fileURL: URL) {
        self.fileURL = fileURL
    }

    public func load() -> [QuickChecklistItem] {
        guard let data = try? Data(contentsOf: fileURL) else { return [] }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        guard let decoded = try? decoder.decode([QuickChecklistItem].self, from: data) else {
            return []
        }
        return decoded.prefix(QuickChecklistMetrics.maxItems).compactMap { item in
            guard let clean = QuickChecklistModel.normalizeText(item.text) else { return nil }
            return QuickChecklistItem(
                id: item.id,
                text: clean,
                isDone: item.isDone,
                createdAt: item.createdAt
            )
        }
    }

    public func save(_ items: [QuickChecklistItem]) {
        let clamped = Array(items.prefix(QuickChecklistMetrics.maxItems))
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(clamped) else { return }
        let dir = fileURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? data.write(to: fileURL, options: [.atomic])
    }
}

/// Platform driver seam for the draggable floating Quick Checklist `NSPanel`.
@MainActor
public protocol QuickChecklistDriver: AnyObject {
    var isShown: Bool { get }
    var onAddItem: (@MainActor (String) -> Void)? { get set }
    var onToggleItem: (@MainActor (UUID) -> Void)? { get set }
    var onRemoveItem: (@MainActor (UUID) -> Void)? { get set }
    var onMoveItem: (@MainActor (UUID, QuickChecklistMoveDirection) -> Void)? { get set }
    var onClearCompleted: (@MainActor () -> Void)? { get set }
    var onCopyMarkdown: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func showOrUpdate(snapshot: QuickChecklistSnapshot)
    func hide()
    func tearDown()
}

/// Pure Swift checklist state model with 32-item / 160-char caps, concealed clipboard guard,
/// and Markdown checklist export (`- [x]` / `- [ ]`).
@MainActor
public final class QuickChecklistModel {
    private nonisolated static let concealedTypes: Set<String> = [
        "org.nspasteboard.ConcealedType",
        "org.nspasteboard.TransientType",
        "org.nspasteboard.AutoGeneratedType",
        "com.agilebits.onepassword",
    ]

    public private(set) var items: [QuickChecklistItem]

    public init(items: [QuickChecklistItem] = []) {
        self.items = Array(items.prefix(QuickChecklistMetrics.maxItems))
    }

    public var totalCount: Int {
        items.count
    }

    public var completedCount: Int {
        items.reduce(0) { $0 + ($1.isDone ? 1 : 0) }
    }

    public var progressFraction: Double {
        guard !items.isEmpty else { return 0.0 }
        return Double(completedCount) / Double(items.count)
    }

    /// Compact header title without ever exposing task text (`Checklist` or `Checklist · 2/5`).
    public var headerTitle: String {
        guard !items.isEmpty else { return "Checklist" }
        return "Checklist \u{00B7} \(completedCount)/\(items.count)"
    }

    /// Concise status summary for the menu bar without task text.
    public var summaryText: String {
        headerTitle
    }

    /// Trims whitespace/newlines, collapses internal newlines to spaces, and clamps to 160 characters.
    public nonisolated static func normalizeText(_ raw: String) -> String? {
        let singleLine =
            raw
            .replacingOccurrences(of: "\r\n", with: " ")
            .replacingOccurrences(of: "\n", with: " ")
            .replacingOccurrences(of: "\r", with: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard !singleLine.isEmpty else { return nil }
        if singleLine.count <= QuickChecklistMetrics.maxTextLength {
            return singleLine
        }
        return String(singleLine.prefix(QuickChecklistMetrics.maxTextLength))
    }

    /// Returns true when pasteboard types carry any concealed/password-manager marker.
    public nonisolated static func isConcealedPasteboard(types: [String]) -> Bool {
        types.contains { concealedTypes.contains($0) }
    }

    /// Computes a top-right docked AppKit frame inside `visibleFrame`.
    public static func topRightFrame(in visibleFrame: NSRect) -> NSRect {
        let width = QuickChecklistMetrics.panelWidth
        let height = min(
            QuickChecklistMetrics.panelHeight,
            max(
                QuickChecklistMetrics.minPanelHeight,
                visibleFrame.height - QuickChecklistMetrics.screenMargin * QuickChecklistMetrics.halfDivisor
            )
        )
        let x = (visibleFrame.maxX - width - QuickChecklistMetrics.screenMargin).rounded()
        let y = (visibleFrame.maxY - height - QuickChecklistMetrics.screenMargin).rounded()
        return NSRect(x: x, y: y, width: width, height: height.rounded())
    }

    /// Adds a trimmed item if non-empty and under the 32-item cap.
    @discardableResult
    public func add(_ rawText: String, now: Date = Date()) -> QuickChecklistItem? {
        guard items.count < QuickChecklistMetrics.maxItems else { return nil }
        guard let clean = Self.normalizeText(rawText) else { return nil }
        let item = QuickChecklistItem(text: clean, isDone: false, createdAt: now)
        items.append(item)
        return item
    }

    /// Toggles the completion state of the item matching `id`.
    @discardableResult
    public func toggle(id: UUID) -> Bool {
        guard let idx = items.firstIndex(where: { $0.id == id }) else { return false }
        items[idx].isDone.toggle()
        return true
    }

    /// Removes the item matching `id`.
    @discardableResult
    public func remove(id: UUID) -> Bool {
        guard let idx = items.firstIndex(where: { $0.id == id }) else { return false }
        items.remove(at: idx)
        return true
    }

    /// Moves an item up or down by one slot when within bounds.
    @discardableResult
    public func move(id: UUID, direction: QuickChecklistMoveDirection) -> Bool {
        guard let idx = items.firstIndex(where: { $0.id == id }) else { return false }
        let target: Int
        switch direction {
        case .up:
            guard idx > 0 else { return false }
            target = idx - 1
        case .down:
            guard idx + 1 < items.count else { return false }
            target = idx + 1
        }
        items.swapAt(idx, target)
        return true
    }

    /// Removes all completed items and returns how many were cleared.
    @discardableResult
    public func clearCompleted() -> Int {
        let before = items.count
        items.removeAll(where: \.isDone)
        return before - items.count
    }

    /// Removes all items and returns how many were cleared.
    @discardableResult
    public func clearAll() -> Int {
        let count = items.count
        items.removeAll()
        return count
    }

    /// Formats all items as GitHub-flavored Markdown task items (`- [x] ...` / `- [ ] ...`).
    public func exportMarkdown() -> String {
        guard !items.isEmpty else { return "" }
        return items.map { item in
            let box = item.isDone ? "[x]" : "[ ]"
            return "- \(box) \(item.text)"
        }.joined(separator: "\n") + "\n"
    }

    /// Builds an immutable snapshot for the floating overlay panel and `AppModel`.
    public func snapshot(isShown: Bool) -> QuickChecklistSnapshot {
        QuickChecklistSnapshot(
            isShown: isShown,
            items: items,
            completedCount: completedCount,
            totalCount: totalCount,
            progressFraction: progressFraction,
            headerTitle: headerTitle
        )
    }
}
