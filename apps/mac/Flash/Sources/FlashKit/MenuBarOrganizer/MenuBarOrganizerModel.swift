import CoreGraphics
import Foundation

/// Visual glyph displayed on the clickable Menu Bar Organizer divider status item.
public enum MenuBarDividerStyle: String, CaseIterable, Codable, Equatable, Sendable {
    case chevron
    case dot
    case pipe

    public var title: String {
        switch self {
        case .chevron:
            return "Chevron"
        case .dot:
            return "Dot"
        case .pipe:
            return "Pipe"
        }
    }

    public func glyph(collapsed: Bool) -> String {
        switch self {
        case .chevron:
            return collapsed ? "<" : ">"
        case .dot:
            return collapsed ? "\u{2022}" : "\u{25E6}"
        case .pipe:
            return collapsed ? "|" : "\u{00A6}"
        }
    }
}

/// Auto re-hide countdown interval active ONLY while organizer is enabled and expanded.
public enum MenuBarAutoRehideInterval: Int, CaseIterable, Codable, Equatable, Sendable {
    case off = 0
    case fiveSeconds = 5
    case tenSeconds = 10
    case thirtySeconds = 30

    public var title: String {
        switch self {
        case .off:
            return "Off"
        case .fiveSeconds:
            return "5s"
        case .tenSeconds:
            return "10s"
        case .thirtySeconds:
            return "30s"
        }
    }

    public var logToken: String {
        switch self {
        case .off:
            return "off"
        case .fiveSeconds:
            return "5s"
        case .tenSeconds:
            return "10s"
        case .thirtySeconds:
            return "30s"
        }
    }

    public var timeInterval: TimeInterval? {
        rawValue > 0 ? TimeInterval(rawValue) : nil
    }
}

/// Spacer width profile used when collapsing items to the left of the divider.
public enum MenuBarCollapseWidthMode: String, CaseIterable, Codable, Equatable, Sendable {
    case standard
    case notchSafe

    public var title: String {
        switch self {
        case .standard:
            return "Standard"
        case .notchSafe:
            return "Notch-Safe"
        }
    }

    public var collapsedLength: CGFloat {
        switch self {
        case .standard:
            return MenuBarOrganizerMetrics.collapsedStandardLength
        case .notchSafe:
            return MenuBarOrganizerMetrics.collapsedNotchSafeLength
        }
    }
}

/// High-level organizer state rendered in the HUD status badge and menu summary.
public enum MenuBarOrganizerState: String, Equatable, Sendable {
    case disabled
    case expanded
    case collapsed

    public var badgeTitle: String {
        switch self {
        case .disabled:
            return "Disabled"
        case .expanded:
            return "Expanded"
        case .collapsed:
            return "Collapsed"
        }
    }
}

/// Atomic persisted settings for the Menu Bar Organizer (defaults to disabled on first launch).
public struct MenuBarOrganizerConfig: Codable, Equatable, Sendable {
    public var isEnabled: Bool
    public var isCollapsed: Bool
    public var dividerStyle: MenuBarDividerStyle
    public var autoRehide: MenuBarAutoRehideInterval
    public var collapseWidthMode: MenuBarCollapseWidthMode

    public init(
        isEnabled: Bool = false,
        isCollapsed: Bool = false,
        dividerStyle: MenuBarDividerStyle = .chevron,
        autoRehide: MenuBarAutoRehideInterval = .off,
        collapseWidthMode: MenuBarCollapseWidthMode = .standard
    ) {
        self.isEnabled = isEnabled
        self.isCollapsed = isCollapsed
        self.dividerStyle = dividerStyle
        self.autoRehide = autoRehide
        self.collapseWidthMode = collapseWidthMode
    }
}

/// Renderable snapshot handed from `MenuBarOrganizerController` to the overlay panel.
public struct MenuBarOrganizerSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let isEnabled: Bool
    public let isCollapsed: Bool
    public let state: MenuBarOrganizerState
    public let dividerStyle: MenuBarDividerStyle
    public let autoRehide: MenuBarAutoRehideInterval
    public let collapseWidthMode: MenuBarCollapseWidthMode
    public let spacerLength: CGFloat
    public let dividerGlyph: String
    public let hasAutoRehideTimer: Bool
    public let statusMessage: String?
    public let summaryText: String

    public init(
        isShown: Bool,
        isEnabled: Bool,
        isCollapsed: Bool,
        state: MenuBarOrganizerState,
        dividerStyle: MenuBarDividerStyle,
        autoRehide: MenuBarAutoRehideInterval,
        collapseWidthMode: MenuBarCollapseWidthMode,
        spacerLength: CGFloat,
        dividerGlyph: String,
        hasAutoRehideTimer: Bool,
        statusMessage: String?,
        summaryText: String
    ) {
        self.isShown = isShown
        self.isEnabled = isEnabled
        self.isCollapsed = isCollapsed
        self.state = state
        self.dividerStyle = dividerStyle
        self.autoRehide = autoRehide
        self.collapseWidthMode = collapseWidthMode
        self.spacerLength = spacerLength
        self.dividerGlyph = dividerGlyph
        self.hasAutoRehideTimer = hasAutoRehideTimer
        self.statusMessage = statusMessage
        self.summaryText = summaryText
    }
}

/// Pure `@MainActor` state machine for the Menu Bar Organizer & Auto-Hide Spacer HUD.
@MainActor
public final class MenuBarOrganizerModel {
    public private(set) var isShown: Bool = false
    public private(set) var isEnabled: Bool = false
    public private(set) var isCollapsed: Bool = false
    public private(set) var dividerStyle: MenuBarDividerStyle = .chevron
    public private(set) var autoRehide: MenuBarAutoRehideInterval = .off
    public private(set) var collapseWidthMode: MenuBarCollapseWidthMode = .standard
    public private(set) var statusMessage: String?

    public init(config: MenuBarOrganizerConfig = MenuBarOrganizerConfig()) {
        apply(config: config)
    }

    public var state: MenuBarOrganizerState {
        guard isEnabled else { return .disabled }
        return isCollapsed ? .collapsed : .expanded
    }

    /// Effective spacer `NSStatusItem.length` (`10_000` / `3_200` when collapsed, `0` when expanded/disabled).
    public var spacerLength: CGFloat {
        guard isEnabled, isCollapsed else {
            return MenuBarOrganizerMetrics.expandedSpacerLength
        }
        return collapseWidthMode.collapsedLength
    }

    /// Clickable divider glyph for the current style and collapsed state.
    public var dividerGlyph: String {
        dividerStyle.glyph(collapsed: isCollapsed)
    }

    /// Timer runs ONLY when enabled, currently expanded, and an auto-rehide interval is selected.
    public var shouldRunAutoRehideTimer: Bool {
        isEnabled && !isCollapsed && autoRehide != .off
    }

    /// Privacy-safe summary shown in menus (contains state enum only).
    public var summaryText: String {
        "Menu Bar Organizer \u{00B7} \(state.badgeTitle)"
    }

    public func apply(config: MenuBarOrganizerConfig) {
        self.isEnabled = config.isEnabled
        self.isCollapsed = config.isEnabled ? config.isCollapsed : false
        self.dividerStyle = config.dividerStyle
        self.autoRehide = config.autoRehide
        self.collapseWidthMode = config.collapseWidthMode
    }

    public func currentConfig() -> MenuBarOrganizerConfig {
        MenuBarOrganizerConfig(
            isEnabled: isEnabled,
            isCollapsed: isCollapsed,
            dividerStyle: dividerStyle,
            autoRehide: autoRehide,
            collapseWidthMode: collapseWidthMode
        )
    }

    public func setShown(_ shown: Bool) {
        isShown = shown
    }

    @discardableResult
    public func setEnabled(_ enabled: Bool) -> Bool {
        isEnabled = enabled
        if !enabled {
            isCollapsed = false
            statusMessage = "Menu bar organizer disabled"
        } else {
            statusMessage = "Menu bar organizer enabled"
        }
        return isEnabled
    }

    @discardableResult
    public func setCollapsed(_ collapsed: Bool) -> Bool {
        guard isEnabled else {
            isCollapsed = false
            return false
        }
        isCollapsed = collapsed
        statusMessage = collapsed ? "Left menu bar icons collapsed" : "Hidden menu bar icons expanded"
        return isCollapsed
    }

    @discardableResult
    public func toggleCollapsed() -> Bool {
        if !isEnabled {
            isEnabled = true
            isCollapsed = true
            statusMessage = "Menu bar organizer enabled and collapsed"
            return true
        }
        return setCollapsed(!isCollapsed)
    }

    public func setDividerStyle(_ style: MenuBarDividerStyle) {
        dividerStyle = style
        statusMessage = "Divider style set to \(style.title)"
    }

    public func setAutoRehide(_ interval: MenuBarAutoRehideInterval) {
        autoRehide = interval
        statusMessage =
            interval == .off ? "Auto re-hide turned off" : "Auto re-hide set to \(interval.title)"
    }

    public func setCollapseWidthMode(_ mode: MenuBarCollapseWidthMode) {
        collapseWidthMode = mode
        statusMessage = "Spacer mode set to \(mode.title)"
    }

    public func setStatus(_ message: String?) {
        statusMessage = message
    }

    public func clearForShutdown() {
        isShown = false
        statusMessage = nil
    }

    public func snapshot(hasAutoRehideTimer: Bool? = nil) -> MenuBarOrganizerSnapshot {
        MenuBarOrganizerSnapshot(
            isShown: isShown,
            isEnabled: isEnabled,
            isCollapsed: isCollapsed,
            state: state,
            dividerStyle: dividerStyle,
            autoRehide: autoRehide,
            collapseWidthMode: collapseWidthMode,
            spacerLength: spacerLength,
            dividerGlyph: dividerGlyph,
            hasAutoRehideTimer: hasAutoRehideTimer ?? shouldRunAutoRehideTimer,
            statusMessage: statusMessage,
            summaryText: summaryText
        )
    }
}
