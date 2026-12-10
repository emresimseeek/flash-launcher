import Foundation

/// Coordinates `VisualSwitcherModel` and `VisualSwitcherDriver` with strict privacy and zero-idle guarantees:
/// scans windows only on open, destroys the panel on hide/shutdown, and never logs app names,
/// bundle identifiers, window titles, or query text.
@MainActor
public final class VisualSwitcherController {
    public let model: VisualSwitcherModel
    private let driver: any VisualSwitcherDriver
    private let log: LogSink?

    /// Invoked whenever visibility, filter counts, selection, or activation state changes.
    /// Second parameter is `true` when an activation just completed.
    public var onStateChange: (@MainActor (VisualSwitcherSnapshot, Bool) -> Void)?
    /// Invoked with a short user-facing status banner (never includes app names or window titles).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: VisualSwitcherModel = VisualSwitcherModel(),
        driver: any VisualSwitcherDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.log = log

        driver.onQueryChanged = { [weak self] query in self?.updateQuery(query) }
        driver.onNavigate = { [weak self] action in self?.navigate(action) }
        driver.onSelectIndex = { [weak self] index in self?.selectCard(at: index) }
        driver.onActivateSelected = { [weak self] in _ = self?.activateSelected() }
        driver.onQuickSelect = { [weak self] digit in _ = self?.quickSelect(digit) }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the Visual Window Switcher overlay open or closed.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Scans open windows once and presents the centered card grid overlay.
    public func show() {
        let windows = driver.scanWindows()
        model.load(cards: windows, shown: true)
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        logState(snap, activated: false)
        onStateChange?(snap, false)
    }

    /// Opens the switcher if hidden (defaulting to the previous window in slot 2), or advances
    /// selection to the next window when already visible.
    public func openOrAdvance() {
        if !driver.isShown {
            show()
            return
        }
        navigate(.next)
    }

    /// Closes the overlay, destroys the panel, and clears in-memory window snapshots.
    public func hide() {
        driver.hide()
        model.clearAndHide()
        let snap = model.snapshot()
        logState(snap, activated: false)
        onStateChange?(snap, false)
    }

    /// Updates the live search filter and re-renders the card grid.
    public func updateQuery(_ query: String) {
        guard driver.isShown else { return }
        model.updateQuery(query)
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        logState(snap, activated: false)
        onStateChange?(snap, false)
    }

    /// Moves keyboard selection across the card grid.
    public func navigate(_ action: VisualSwitcherNavAction) {
        guard driver.isShown else { return }
        switch action {
        case .next:
            _ = model.selectNext()
        case .previous:
            _ = model.selectPrevious()
        case .rowDown:
            _ = model.selectRowDown()
        case .rowUp:
            _ = model.selectRowUp()
        }
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        onStateChange?(snap, false)
    }

    /// Updates selection to `index` (e.g. from mouse click).
    public func selectCard(at index: Int) {
        guard driver.isShown else { return }
        guard model.selectCard(at: index) else { return }
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        onStateChange?(snap, false)
    }

    /// Activates the currently highlighted window and dismisses the overlay.
    @discardableResult
    public func activateSelected() -> Bool {
        guard driver.isShown, let target = model.selectedCard else {
            return false
        }
        let total = model.allCards.count
        let filtered = model.filteredCards.count
        let activated = driver.activateWindow(target)
        driver.hide()
        model.clearAndHide()
        let snap = VisualSwitcherSnapshot(
            isShown: false,
            query: "",
            totalCount: total,
            cards: [],
            selectedIndex: 0,
            columns: VisualSwitcherMetrics.minColumns,
            summaryText: model.summaryText
        )
        logState(shown: false, total: total, filtered: filtered, activated: activated)
        onStateChange?(snap, activated)
        return activated
    }

    /// Selects and immediately activates card `1...9` from the filtered grid.
    @discardableResult
    public func quickSelect(_ oneBased: Int) -> Bool {
        guard driver.isShown else { return false }
        guard model.selectQuickIndex(oneBased) != nil else { return false }
        return activateSelected()
    }

    /// Unconditionally hides, tears down the overlay panel, and clears all callbacks on shutdown.
    public func shutdown() {
        driver.onQueryChanged = nil
        driver.onNavigate = nil
        driver.onSelectIndex = nil
        driver.onActivateSelected = nil
        driver.onQuickSelect = nil
        driver.onClose = nil
        driver.tearDown()
        model.clearAndHide()
        onStateChange = nil
        onStatus = nil
    }

    private func logState(_ snap: VisualSwitcherSnapshot, activated: Bool) {
        logState(shown: snap.isShown, total: snap.totalCount, filtered: snap.cards.count, activated: activated)
    }

    private func logState(shown: Bool, total: Int, filtered: Int, activated: Bool) {
        let shownFlag = shown ? 1 : 0
        let activatedFlag = activated ? 1 : 0
        log?.write(
            .info,
            "visual_switcher shown=\(shownFlag) total=\(total) filtered=\(filtered) activated=\(activatedFlag)"
        )
    }
}
