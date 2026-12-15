import AppKit
import Foundation

/// Handle to one transient status bar item; faked in logic tests so nothing enters the real menu bar.
@MainActor
public protocol StatusItemHandle: AnyObject {
    var title: String { get set }
    var image: NSImage? { get set }
    var menu: NSMenu? { get set }
    var toolTip: String? { get set }
    var autosaveName: String? { get set }
    var anchorButton: NSStatusBarButton? { get }
    func setClickAction(target: AnyObject?, action: Selector?)
}

extension StatusItemHandle {
    public var toolTip: String? {
        get { nil }
        set {}
    }

    public var autosaveName: String? {
        get { nil }
        set {}
    }

    public var anchorButton: NSStatusBarButton? { nil }

    public func setClickAction(target: AnyObject?, action: Selector?) {}
}

/// Creates and removes transient status bar items; faked in logic tests.
@MainActor
public protocol StatusBarAccess: AnyObject {
    func makeItem() -> any StatusItemHandle
    func removeItem(_ item: any StatusItemHandle)
}

@MainActor
private final class SystemStatusItemHandle: StatusItemHandle {
    let raw: NSStatusItem

    init(_ raw: NSStatusItem) {
        self.raw = raw
    }

    var title: String {
        get { raw.button?.title ?? "" }
        set { raw.button?.title = newValue }
    }

    var image: NSImage? {
        get { raw.button?.image }
        set { raw.button?.image = newValue }
    }

    var menu: NSMenu? {
        get { raw.menu }
        set { raw.menu = newValue }
    }

    var toolTip: String? {
        get { raw.button?.toolTip }
        set { raw.button?.toolTip = newValue }
    }

    var autosaveName: String? {
        get { raw.autosaveName }
        set { raw.autosaveName = newValue }
    }

    var anchorButton: NSStatusBarButton? {
        raw.button
    }

    func setClickAction(target: AnyObject?, action: Selector?) {
        raw.button?.target = target
        raw.button?.action = action
    }
}

/// Live `StatusBarAccess` backed by `NSStatusBar.system`.
@MainActor
public final class SystemStatusBar: StatusBarAccess {
    public init() {}

    public func makeItem() -> any StatusItemHandle {
        SystemStatusItemHandle(NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength))
    }

    public func removeItem(_ item: any StatusItemHandle) {
        guard let sys = item as? SystemStatusItemHandle else { return }
        NSStatusBar.system.removeStatusItem(sys.raw)
    }
}

/// Owns transient AppKit `NSStatusItem`s by key, creating them on demand and removing them when
/// hidden so idle cost with nothing running is zero.
@MainActor
public final class StatusItemHost {
    private let bar: StatusBarAccess
    private let probe: TimingProbe?
    private var items: [String: any StatusItemHandle] = [:]
    private var pluginProbeIndex: [String: Int] = [:]

    public init(bar: StatusBarAccess = SystemStatusBar(), probe: TimingProbe? = nil) {
        self.bar = bar
        self.probe = probe
    }

    public func isShown(key: String) -> Bool {
        items[key] != nil
    }

    public func show(
        key: String, title: String, image: NSImage?, toolTip: String? = nil, menu: NSMenu
    ) {
        let wasShown = items[key] != nil
        let item = items[key] ?? bar.makeItem()
        if !wasShown {
            item.autosaveName = "flash.\(key)"
        }
        items[key] = item
        if item.title != title {
            item.title = title
        }
        item.image = image
        if item.toolTip != toolTip {
            item.toolTip = toolTip
        }
        if item.menu !== menu {
            item.setClickAction(target: nil, action: nil)
            item.menu = menu
        }
        if !wasShown {
            probe?.write("status_item shown key=\(probeKey(key))")
        }
    }

    /// Shows a transient status bar button wired to a click action (e.g. for an `NSPopover`).
    /// Falls back cleanly on fake test handles whose `anchorButton` is `nil`.
    @discardableResult
    public func showButton(
        key: String,
        title: String,
        image: NSImage?,
        toolTip: String? = nil,
        target: AnyObject,
        action: Selector,
        fallbackMenu: NSMenu? = nil
    ) -> NSStatusBarButton? {
        let wasShown = items[key] != nil
        let item = items[key] ?? bar.makeItem()
        if !wasShown {
            item.autosaveName = "flash.\(key)"
        }
        items[key] = item
        if item.title != title {
            item.title = title
        }
        item.image = image
        if item.toolTip != toolTip {
            item.toolTip = toolTip
        }
        if let button = item.anchorButton {
            if item.menu != nil {
                item.menu = nil
            }
            if button.target !== target || button.action != action {
                item.setClickAction(target: target, action: action)
            }
            if !wasShown {
                probe?.write("status_item shown key=\(probeKey(key))")
            }
            return button
        }
        if item.menu !== fallbackMenu {
            item.menu = fallbackMenu
        }
        if !wasShown {
            probe?.write("status_item shown key=\(probeKey(key))")
        }
        return nil
    }

    public func anchorButton(key: String) -> NSStatusBarButton? {
        items[key]?.anchorButton
    }

    public func hide(key: String) {
        guard let item = items.removeValue(forKey: key) else { return }
        bar.removeItem(item)
        probe?.write("status_item hidden key=\(probeKey(key))")
    }

    private func probeKey(_ key: String) -> String {
        guard key.hasPrefix("plugin:") else { return key }
        if let existing = pluginProbeIndex[key] {
            return "plugin.\(existing)"
        }
        let next = pluginProbeIndex.count
        pluginProbeIndex[key] = next
        return "plugin.\(next)"
    }

    public func hideAll() {
        for key in Array(items.keys) {
            hide(key: key)
        }
    }
}
