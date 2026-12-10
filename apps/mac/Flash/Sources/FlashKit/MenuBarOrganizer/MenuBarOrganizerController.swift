import Foundation

/// Coordinates `MenuBarOrganizerModel`, `MenuBarOrganizerDriver`, and atomic persistence store
/// with strict zero-idle guarantees: creates zero `NSStatusItem`s and zero timers while disabled,
/// schedules the auto re-hide timer ONLY while enabled + expanded + interval > 0, and emits
/// numeric/enum-only telemetry.
@MainActor
public final class MenuBarOrganizerController {
    public let model: MenuBarOrganizerModel
    private let driver: any MenuBarOrganizerDriver
    private let store: any MenuBarOrganizerStore
    private let log: LogSink?

    /// Invoked whenever HUD visibility, organizer state, or preferences change.
    public var onStateChange: (@MainActor (MenuBarOrganizerSnapshot, String) -> Void)?
    /// Invoked with a short privacy-safe status banner.
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var activeStatusItemCount: Int {
        driver.activeStatusItemCount
    }

    public var hasAutoRehideTimer: Bool {
        driver.hasAutoRehideTimer
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: MenuBarOrganizerModel = MenuBarOrganizerModel(),
        driver: any MenuBarOrganizerDriver,
        store: any MenuBarOrganizerStore = MemoryMenuBarOrganizerStore(),
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.store = store
        self.log = log

        let saved = store.load()
        model.apply(config: saved)

        driver.onToggleEnabled = { [weak self] in _ = self?.toggleEnabled() }
        driver.onToggleCollapsed = { [weak self] in _ = self?.toggleCollapsed() }
        driver.onSelectDividerStyle = { [weak self] style in self?.selectDividerStyle(style) }
        driver.onSelectAutoRehide = { [weak self] interval in self?.selectAutoRehide(interval) }
        driver.onSelectWidthMode = { [weak self] mode in self?.selectCollapseWidthMode(mode) }
        driver.onDividerClicked = { [weak self] in _ = self?.toggleCollapsed() }
        driver.onAutoRehideFired = { [weak self] in self?.handleAutoRehideFired() }
        driver.onClose = { [weak self] in self?.hide() }

        // Only create status items at launch if the user explicitly enabled the organizer before.
        if model.isEnabled {
            syncDriverStatusAndTimer()
        }
    }

    /// Toggles the Menu Bar Organizer configuration HUD open or closed.
    @discardableResult
    public func toggleHud() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Opens the Menu Bar Organizer HUD.
    public func show() {
        model.setShown(true)
        let snap = model.snapshot(hasAutoRehideTimer: driver.hasAutoRehideTimer)
        driver.showOrUpdate(snapshot: snap)
        emit(snap, action: "open")
    }

    /// Closes the HUD panel without altering enabled status items.
    public func hide() {
        driver.hideOverlay()
        model.setShown(false)
        let snap = model.snapshot(hasAutoRehideTimer: driver.hasAutoRehideTimer)
        emit(snap, action: "hide")
    }

    /// Enables or disables the organizer (disabling removes all extra status items and cancels timers).
    @discardableResult
    public func setEnabled(_ enabled: Bool) -> Bool {
        let value = model.setEnabled(enabled)
        syncDriverStatusAndTimer()
        store.save(model.currentConfig())
        broadcast(action: value ? "enable" : "disable")
        return value
    }

    @discardableResult
    public func toggleEnabled() -> Bool {
        setEnabled(!model.isEnabled)
    }

    /// Collapses or expands icons left of the divider (enables organizer first if disabled).
    @discardableResult
    public func toggleCollapsed() -> Bool {
        let collapsed = model.toggleCollapsed()
        syncDriverStatusAndTimer()
        store.save(model.currentConfig())
        broadcast(action: collapsed ? "collapse" : "expand")
        return collapsed
    }

    /// Explicitly sets collapsed state when enabled.
    @discardableResult
    public func setCollapsed(_ collapsed: Bool) -> Bool {
        guard model.isEnabled else { return false }
        let value = model.setCollapsed(collapsed)
        syncDriverStatusAndTimer()
        store.save(model.currentConfig())
        broadcast(action: value ? "collapse" : "expand")
        return value
    }

    /// Updates the clickable divider glyph (`chevron` / `dot` / `pipe`).
    public func selectDividerStyle(_ style: MenuBarDividerStyle) {
        model.setDividerStyle(style)
        if model.isEnabled {
            syncDriverStatusAndTimer()
        }
        store.save(model.currentConfig())
        broadcast(action: "style")
    }

    /// Updates the auto re-hide timer interval (`off` / `5s` / `10s` / `30s`).
    public func selectAutoRehide(_ interval: MenuBarAutoRehideInterval) {
        model.setAutoRehide(interval)
        reconcileAutoRehideTimer()
        store.save(model.currentConfig())
        broadcast(action: "auto_hide")
    }

    /// Updates the spacer width mode (`standard` 10,000pt / `notchSafe` 3,200pt).
    public func selectCollapseWidthMode(_ mode: MenuBarCollapseWidthMode) {
        model.setCollapseWidthMode(mode)
        if model.isEnabled {
            syncDriverStatusAndTimer()
        }
        store.save(model.currentConfig())
        broadcast(action: "width_mode")
    }

    /// Unconditionally removes all status items, cancels timers, tears down HUD, and clears callbacks.
    public func shutdown() {
        driver.onToggleEnabled = nil
        driver.onToggleCollapsed = nil
        driver.onSelectDividerStyle = nil
        driver.onSelectAutoRehide = nil
        driver.onSelectWidthMode = nil
        driver.onDividerClicked = nil
        driver.onAutoRehideFired = nil
        driver.onClose = nil
        driver.tearDown()
        model.clearForShutdown()
        onStateChange = nil
        onStatus = nil
    }

    private func handleAutoRehideFired() {
        guard model.isEnabled, !model.isCollapsed else {
            driver.cancelAutoRehide()
            return
        }
        _ = model.setCollapsed(true)
        syncDriverStatusAndTimer()
        store.save(model.currentConfig())
        broadcast(action: "auto_rehide")
    }

    private func syncDriverStatusAndTimer() {
        driver.applyStatusItems(
            enabled: model.isEnabled,
            collapsed: model.isCollapsed,
            spacerLength: model.spacerLength,
            dividerGlyph: model.dividerGlyph
        )
        reconcileAutoRehideTimer()
    }

    private func reconcileAutoRehideTimer() {
        if model.shouldRunAutoRehideTimer, let interval = model.autoRehide.timeInterval {
            driver.scheduleAutoRehide(seconds: interval)
        } else {
            driver.cancelAutoRehide()
        }
    }

    private func broadcast(action: String) {
        let snap = model.snapshot(hasAutoRehideTimer: driver.hasAutoRehideTimer)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: action)
    }

    private func emit(_ snap: MenuBarOrganizerSnapshot, action: String) {
        let enabledFlag = snap.isEnabled ? 1 : 0
        let collapsedFlag = snap.isCollapsed ? 1 : 0
        log?.write(
            .info,
            "menubar_organizer enabled=\(enabledFlag) collapsed=\(collapsedFlag) style=\(snap.dividerStyle.rawValue) auto_hide=\(snap.autoRehide.logToken) action=\(action)"
        )
        onStateChange?(snap, action)
    }
}
