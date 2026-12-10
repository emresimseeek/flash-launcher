import Foundation

/// Coordinates `QuickChecklistModel`, atomic JSON `QuickChecklistStore`, and `QuickChecklistDriver`.
/// Privacy: never logs task text or clipboard content; logs `shown`, `total`, and `done` counts only.
@MainActor
public final class QuickChecklistController {
    public let model: QuickChecklistModel
    private let store: any QuickChecklistStore
    private let driver: any QuickChecklistDriver
    private let readClipboard: @MainActor () -> (text: String?, types: [String])
    private let copyText: @MainActor (String) -> Void
    private let now: @MainActor () -> Date
    private let log: LogSink?

    /// Invoked whenever visibility or checklist items change.
    public var onStateChange: (@MainActor (QuickChecklistSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner (never contains task text).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        store: any QuickChecklistStore = InMemoryQuickChecklistStore(),
        driver: any QuickChecklistDriver,
        readClipboard: @escaping @MainActor () -> (text: String?, types: [String]) = { (nil, []) },
        copyText: @escaping @MainActor (String) -> Void = { _ in },
        now: @escaping @MainActor () -> Date = { Date() },
        log: LogSink? = nil
    ) {
        self.store = store
        self.model = QuickChecklistModel(items: store.load())
        self.driver = driver
        self.readClipboard = readClipboard
        self.copyText = copyText
        self.now = now
        self.log = log

        driver.onAddItem = { [weak self] text in _ = self?.addItem(text) }
        driver.onToggleItem = { [weak self] id in _ = self?.toggleItem(id: id) }
        driver.onRemoveItem = { [weak self] id in _ = self?.removeItem(id: id) }
        driver.onMoveItem = { [weak self] id, dir in _ = self?.moveItem(id: id, direction: dir) }
        driver.onClearCompleted = { [weak self] in _ = self?.clearCompleted() }
        driver.onCopyMarkdown = { [weak self] in _ = self?.copyMarkdown() }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the Floating Quick Checklist HUD visibility.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Shows the floating checklist card.
    public func show() {
        let snap = model.snapshot(isShown: true)
        driver.showOrUpdate(snapshot: snap)
        logState(snap)
        onStateChange?(snap)
    }

    /// Hides the floating checklist card and destroys the panel (zero idle resources).
    public func hide() {
        driver.hide()
        let snap = model.snapshot(isShown: false)
        logState(snap)
        onStateChange?(snap)
    }

    /// Adds a trimmed checklist item if non-empty and below the 32-item cap.
    @discardableResult
    public func addItem(_ rawText: String) -> QuickChecklistItem? {
        guard let added = model.add(rawText, now: now()) else {
            if model.totalCount >= QuickChecklistMetrics.maxItems {
                onStatus?("Checklist limit reached (\(QuickChecklistMetrics.maxItems) items)")
            }
            return nil
        }
        persistAndBroadcast()
        return added
    }

    /// Adds plain text from the clipboard as a checklist item while rejecting concealed pasteboard items.
    @discardableResult
    public func addFromClipboard() -> QuickChecklistItem? {
        let (text, types) = readClipboard()
        if QuickChecklistModel.isConcealedPasteboard(types: types) {
            onStatus?("Clipboard item is concealed and was not added")
            return nil
        }
        guard let text, let added = addItem(text) else {
            onStatus?("Clipboard has no text to add")
            return nil
        }
        onStatus?("Added task to Checklist")
        return added
    }

    /// Toggles completion state of an item by `id`.
    @discardableResult
    public func toggleItem(id: UUID) -> Bool {
        guard model.toggle(id: id) else { return false }
        persistAndBroadcast()
        return true
    }

    /// Removes an item by `id`.
    @discardableResult
    public func removeItem(id: UUID) -> Bool {
        guard model.remove(id: id) else { return false }
        persistAndBroadcast()
        return true
    }

    /// Moves an item up or down by one slot.
    @discardableResult
    public func moveItem(id: UUID, direction: QuickChecklistMoveDirection) -> Bool {
        guard model.move(id: id, direction: direction) else { return false }
        persistAndBroadcast()
        return true
    }

    /// Clears all completed items and persists the updated list.
    @discardableResult
    public func clearCompleted() -> Int {
        let removed = model.clearCompleted()
        guard removed > 0 else { return 0 }
        persistAndBroadcast()
        onStatus?("Cleared \(removed) completed item(s)")
        return removed
    }

    /// Clears every item and persists the empty list.
    @discardableResult
    public func clearAll() -> Int {
        let removed = model.clearAll()
        guard removed > 0 else { return 0 }
        persistAndBroadcast()
        onStatus?("Cleared checklist")
        return removed
    }

    /// Exports all checklist items as Markdown (`- [x]` / `- [ ]`) and copies to the clipboard.
    @discardableResult
    public func copyMarkdown() -> String {
        let md = model.exportMarkdown()
        guard !md.isEmpty else {
            onStatus?("Checklist is empty")
            return ""
        }
        copyText(md)
        onStatus?("Copied \(model.totalCount) item(s) as Markdown")
        return md
    }

    /// Tears down the panel and clears all callbacks cleanly on app shutdown.
    public func shutdown() {
        driver.onAddItem = nil
        driver.onToggleItem = nil
        driver.onRemoveItem = nil
        driver.onMoveItem = nil
        driver.onClearCompleted = nil
        driver.onCopyMarkdown = nil
        driver.onClose = nil
        driver.tearDown()
        onStateChange = nil
        onStatus = nil
    }

    private func persistAndBroadcast() {
        store.save(model.items)
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        logState(snap)
        onStateChange?(snap)
    }

    private func logState(_ snap: QuickChecklistSnapshot) {
        let shownFlag = snap.isShown ? 1 : 0
        log?.write(
            .info,
            "quick_checklist shown=\(shownFlag) total=\(snap.totalCount) done=\(snap.completedCount)"
        )
    }
}
