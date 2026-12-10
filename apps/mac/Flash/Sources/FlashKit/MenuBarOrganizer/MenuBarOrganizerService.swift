import AppKit
import Foundation

/// Platform boundary for managing the public AppKit divider and spacer `NSStatusItem`s, the
/// active-only auto re-hide timer, and the HUD overlay panel.
@MainActor
public protocol MenuBarOrganizerDriver: AnyObject {
    var isShown: Bool { get }
    var activeStatusItemCount: Int { get }
    var hasAutoRehideTimer: Bool { get }
    var onToggleEnabled: (@MainActor () -> Void)? { get set }
    var onToggleCollapsed: (@MainActor () -> Void)? { get set }
    var onSelectDividerStyle: (@MainActor (MenuBarDividerStyle) -> Void)? { get set }
    var onSelectAutoRehide: (@MainActor (MenuBarAutoRehideInterval) -> Void)? { get set }
    var onSelectWidthMode: (@MainActor (MenuBarCollapseWidthMode) -> Void)? { get set }
    var onDividerClicked: (@MainActor () -> Void)? { get set }
    var onAutoRehideFired: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func applyStatusItems(
        enabled: Bool,
        collapsed: Bool,
        spacerLength: CGFloat,
        dividerGlyph: String
    )
    func scheduleAutoRehide(seconds: TimeInterval)
    func cancelAutoRehide()
    func showOrUpdate(snapshot: MenuBarOrganizerSnapshot)
    func hideOverlay()
    func tearDown()
}

/// Live public AppKit `NSStatusBar` driver for the Menu Bar Organizer.
/// Creates zero status items and zero timers while disabled; removes every created `NSStatusItem`
/// via `NSStatusBar.system.removeStatusItem(_:)` on disable or shutdown.
@MainActor
public final class LiveMenuBarOrganizerDriver: NSObject, MenuBarOrganizerDriver {
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let usesSystemStatusBar: Bool
    private var overlay: MenuBarOrganizerOverlayPanel?
    private var dividerItem: NSStatusItem?
    private var spacerItem: NSStatusItem?
    private var autoRehideTimer: Timer?
    private var virtualStatusItemsEnabled = false
    private var virtualTimerActive = false

    /// Exposes the HUD panel for zero-resource lifecycle tests (`nil` while hidden).
    public var hudPanel: MenuBarOrganizerOverlayPanel? {
        overlay
    }

    public var isShown: Bool {
        overlay?.isShown == true
    }

    public var activeStatusItemCount: Int {
        if usesSystemStatusBar {
            return (dividerItem == nil ? 0 : 1) + (spacerItem == nil ? 0 : 1)
        }
        return virtualStatusItemsEnabled ? 2 : 0
    }

    public var hasAutoRehideTimer: Bool {
        usesSystemStatusBar ? autoRehideTimer != nil : virtualTimerActive
    }

    public var onToggleEnabled: (@MainActor () -> Void)?
    public var onToggleCollapsed: (@MainActor () -> Void)?
    public var onSelectDividerStyle: (@MainActor (MenuBarDividerStyle) -> Void)?
    public var onSelectAutoRehide: (@MainActor (MenuBarAutoRehideInterval) -> Void)?
    public var onSelectWidthMode: (@MainActor (MenuBarCollapseWidthMode) -> Void)?
    public var onDividerClicked: (@MainActor () -> Void)?
    public var onAutoRehideFired: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        usesSystemStatusBar: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.usesSystemStatusBar = usesSystemStatusBar
        super.init()
    }

    public func applyStatusItems(
        enabled: Bool,
        collapsed: Bool,
        spacerLength: CGFloat,
        dividerGlyph: String
    ) {
        guard usesSystemStatusBar else {
            virtualStatusItemsEnabled = enabled
            return
        }

        guard enabled else {
            removeAllStatusItems()
            return
        }

        if dividerItem == nil {
            let divider = NSStatusBar.system.statusItem(withLength: MenuBarOrganizerMetrics.dividerButtonLength)
            divider.autosaveName = MenuBarOrganizerMetrics.dividerAutosaveName
            divider.button?.target = self
            divider.button?.action = #selector(handleDividerButtonClick)
            divider.button?.toolTip = "Flash Menu Bar Organizer (click to collapse or expand)"
            dividerItem = divider
        }

        if spacerItem == nil {
            let spacer = NSStatusBar.system.statusItem(withLength: MenuBarOrganizerMetrics.expandedSpacerLength)
            spacer.autosaveName = MenuBarOrganizerMetrics.spacerAutosaveName
            spacer.button?.isEnabled = false
            spacerItem = spacer
        }

        dividerItem?.button?.title = dividerGlyph
        spacerItem?.isVisible = collapsed
        spacerItem?.length = collapsed ? spacerLength : MenuBarOrganizerMetrics.expandedSpacerLength
    }

    public func scheduleAutoRehide(seconds: TimeInterval) {
        cancelAutoRehide()
        guard seconds > 0 else { return }
        guard usesSystemStatusBar else {
            virtualTimerActive = true
            return
        }
        autoRehideTimer = Timer.scheduledTimer(withTimeInterval: seconds, repeats: false) { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.handleAutoRehideTimerFired()
            }
        }
    }

    public func cancelAutoRehide() {
        virtualTimerActive = false
        autoRehideTimer?.invalidate()
        autoRehideTimer = nil
    }

    public func showOrUpdate(snapshot: MenuBarOrganizerSnapshot) {
        let hud: MenuBarOrganizerOverlayPanel
        if let existing = overlay {
            hud = existing
        } else {
            let created = MenuBarOrganizerOverlayPanel(
                screenFrameProvider: screenFrameProvider,
                ordersOnScreen: ordersOnScreen
            )
            created.onToggleEnabled = { [weak self] in self?.onToggleEnabled?() }
            created.onToggleCollapsed = { [weak self] in self?.onToggleCollapsed?() }
            created.onSelectDividerStyle = { [weak self] style in self?.onSelectDividerStyle?(style) }
            created.onSelectAutoRehide = { [weak self] interval in self?.onSelectAutoRehide?(interval) }
            created.onSelectWidthMode = { [weak self] mode in self?.onSelectWidthMode?(mode) }
            created.onClose = { [weak self] in self?.onClose?() }
            overlay = created
            hud = created
        }
        hud.showOrUpdate(snapshot: snapshot)
    }

    public func hideOverlay() {
        overlay?.hidePanel()
        overlay?.close()
        overlay = nil
    }

    public func tearDown() {
        cancelAutoRehide()
        removeAllStatusItems()
        hideOverlay()
    }

    private func removeAllStatusItems() {
        virtualStatusItemsEnabled = false
        if let spacer = spacerItem {
            NSStatusBar.system.removeStatusItem(spacer)
            spacerItem = nil
        }
        if let divider = dividerItem {
            NSStatusBar.system.removeStatusItem(divider)
            dividerItem = nil
        }
    }

    @objc private func handleDividerButtonClick() {
        onDividerClicked?()
    }

    private func handleAutoRehideTimerFired() {
        autoRehideTimer = nil
        virtualTimerActive = false
        onAutoRehideFired?()
    }
}

/// Deterministic headless driver for tests and `--system-runner record` runs.
/// Never creates real `NSStatusItem`s or `Timer`s.
@MainActor
public final class RecordingMenuBarOrganizerDriver: MenuBarOrganizerDriver {
    public struct ApplyCall: Equatable, Sendable {
        public let enabled: Bool
        public let collapsed: Bool
        public let spacerLength: CGFloat
        public let dividerGlyph: String
    }

    public private(set) var isShown: Bool = false
    public private(set) var activeStatusItemCount: Int = 0
    public private(set) var hasAutoRehideTimer: Bool = false
    public private(set) var scheduledRehideSeconds: TimeInterval?
    public private(set) var applyCalls: [ApplyCall] = []
    public private(set) var scheduleTimerCount: Int = 0
    public private(set) var cancelTimerCount: Int = 0
    public private(set) var showCount: Int = 0
    public private(set) var hideCount: Int = 0
    public private(set) var tearDownCount: Int = 0
    public private(set) var lastSnapshot: MenuBarOrganizerSnapshot?

    public var onToggleEnabled: (@MainActor () -> Void)?
    public var onToggleCollapsed: (@MainActor () -> Void)?
    public var onSelectDividerStyle: (@MainActor (MenuBarDividerStyle) -> Void)?
    public var onSelectAutoRehide: (@MainActor (MenuBarAutoRehideInterval) -> Void)?
    public var onSelectWidthMode: (@MainActor (MenuBarCollapseWidthMode) -> Void)?
    public var onDividerClicked: (@MainActor () -> Void)?
    public var onAutoRehideFired: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init() {}

    public func applyStatusItems(
        enabled: Bool,
        collapsed: Bool,
        spacerLength: CGFloat,
        dividerGlyph: String
    ) {
        activeStatusItemCount = enabled ? 2 : 0
        applyCalls.append(
            ApplyCall(
                enabled: enabled,
                collapsed: collapsed,
                spacerLength: spacerLength,
                dividerGlyph: dividerGlyph
            )
        )
    }

    public func scheduleAutoRehide(seconds: TimeInterval) {
        hasAutoRehideTimer = true
        scheduledRehideSeconds = seconds
        scheduleTimerCount += 1
    }

    public func cancelAutoRehide() {
        if hasAutoRehideTimer {
            cancelTimerCount += 1
        }
        hasAutoRehideTimer = false
        scheduledRehideSeconds = nil
    }

    public func triggerAutoRehide() {
        guard hasAutoRehideTimer else { return }
        hasAutoRehideTimer = false
        scheduledRehideSeconds = nil
        onAutoRehideFired?()
    }

    public func simulateDividerClick() {
        onDividerClicked?()
    }

    public func showOrUpdate(snapshot: MenuBarOrganizerSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func hideOverlay() {
        isShown = false
        hideCount += 1
    }

    public func tearDown() {
        cancelAutoRehide()
        activeStatusItemCount = 0
        isShown = false
        tearDownCount += 1
    }
}
