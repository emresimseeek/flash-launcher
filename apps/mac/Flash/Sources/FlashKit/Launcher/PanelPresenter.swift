import AppKit

/// How the panel is shown and hidden. Apple documents `.nonactivatingPanel` only as "does
/// not activate the owning app" and says nothing about where the key window goes after
/// `orderOut`, so there are two strategies behind one seam and real-app steps 3 and 8 decide.
public enum ActivationStrategy: String, Sendable {
    /// Non-activating: the previous app stays frontmost.
    case a = "A"
    /// Activating, with yield-then-hide on Enter.
    case b = "B"
}

/// The strategy that ships: real-app steps 2, 3 and 8 passed with it on macOS 27.0.1. A red
/// one switches to `.b`.
public let shippedStrategy: ActivationStrategy = .a

@MainActor
public protocol PanelPresenter: AnyObject {
    var strategy: ActivationStrategy { get }
    func show(_ panel: NSPanel)
    /// Esc and every other hide that does not open an app.
    func hide(_ panel: NSPanel)
    /// The hide right before an app opens; `stableID` is the target's bundle id.
    func hideForOpening(_ panel: NSPanel, stableID: String)
    /// The hide right before focusing a specific process id's window.
    func hideForOpening(_ panel: NSPanel, pid: pid_t)
    /// The hide right before an action that needs `pid` active without an explicit activate call.
    func hideHandingOver(_ panel: NSPanel, pid: pid_t)
    /// Attaches `child` above `parent`, so it moves with it, and makes it key.
    func showChild(_ child: NSWindow, of parent: NSWindow)
    /// Detaches `child` and orders it out; `parent` takes the key back when `refocus`, never while
    /// it is being hidden itself (it would take the key from the app the user went to).
    func hideChild(_ child: NSWindow, of parent: NSWindow, refocus: Bool)
}

extension PanelPresenter {
    public func hideForOpening(_ panel: NSPanel, pid: pid_t) {
        hide(panel)
    }

    public func hideHandingOver(_ panel: NSPanel, pid: pid_t) {
        hide(panel)
    }
}

/// The child window rules both strategies share: a child "is maintained in relative position" and
/// moves with its parent (`addChildWindow(_:ordered:)`).
@MainActor
func attachChild(_ child: NSWindow, to parent: NSWindow) {
    if child.parent !== parent {
        parent.addChildWindow(child, ordered: .above)
    }
    child.makeKeyAndOrderFront(nil)
}

@MainActor
func detachChild(_ child: NSWindow, from parent: NSWindow, refocus: Bool) {
    if child.parent === parent {
        parent.removeChildWindow(child)
    }
    child.orderOut(nil)
    if refocus, parent.isVisible {
        parent.makeKey()
    }
}

/// Mode A: Flash never becomes the active app.
@MainActor
public final class NonActivatingPresenter: PanelPresenter {
    public let strategy = ActivationStrategy.a

    public init() {}

    public func show(_ panel: NSPanel) {
        panel.makeKeyAndOrderFront(nil)
    }

    public func hide(_ panel: NSPanel) {
        panel.orderOut(nil)
    }

    public func hideForOpening(_ panel: NSPanel, stableID: String) {
        panel.orderOut(nil)
    }

    public func hideForOpening(_ panel: NSPanel, pid: pid_t) {
        panel.orderOut(nil)
    }

    public func hideHandingOver(_ panel: NSPanel, pid: pid_t) {
        panel.orderOut(nil)
    }

    public func showChild(_ child: NSWindow, of parent: NSWindow) {
        attachChild(child, to: parent)
    }

    public func hideChild(_ child: NSWindow, of parent: NSWindow, refocus: Bool) {
        detachChild(child, from: parent, refocus: refocus)
    }
}

/// Mode B, the named fallback: Flash activates while the panel is up.
@MainActor
public final class ActivatingPresenter: PanelPresenter {
    public let strategy = ActivationStrategy.b

    public init() {}

    public func show(_ panel: NSPanel) {
        // macOS 14+: "doesn't guarantee app activation".
        NSApp.activate()
        panel.makeKeyAndOrderFront(nil)
    }

    public func hide(_ panel: NSPanel) {
        // "Hides all the receiver's windows, and the next app in line is activated".
        NSApp.hide(nil)
    }

    public func hideForOpening(_ panel: NSPanel, stableID: String) {
        // Yield first, then order out: `NSApp.hide` would activate "the next app in line" and race
        // the target.
        if let running = NSRunningApplication.runningApplications(withBundleIdentifier: stableID).first {
            NSApp.yieldActivation(to: running)
        } else {
            NSApp.yieldActivation(toApplicationWithBundleIdentifier: stableID)
        }
        panel.orderOut(nil)
    }

    public func hideForOpening(_ panel: NSPanel, pid: pid_t) {
        if let running = NSRunningApplication(processIdentifier: pid) {
            NSApp.yieldActivation(to: running)
        }
        panel.orderOut(nil)
    }

    public func hideHandingOver(_ panel: NSPanel, pid: pid_t) {
        if let running = NSRunningApplication(processIdentifier: pid) {
            NSApp.yieldActivation(to: running)
        }
        NSApp.hide(nil)
    }

    public func showChild(_ child: NSWindow, of parent: NSWindow) {
        attachChild(child, to: parent)
    }

    public func hideChild(_ child: NSWindow, of parent: NSWindow, refocus: Bool) {
        detachChild(child, from: parent, refocus: refocus)
    }
}

/// The presenter for `strategy`.
@MainActor
public func makePresenter(_ strategy: ActivationStrategy) -> PanelPresenter {
    switch strategy {
    case .a: return NonActivatingPresenter()
    case .b: return ActivatingPresenter()
    }
}
