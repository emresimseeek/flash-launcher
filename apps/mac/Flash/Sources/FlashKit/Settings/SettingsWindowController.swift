import AppKit
import SwiftUI

/// How a hosted window was made key, for the timing log.
public enum ActivationRoute: String, Sendable {
    case activate
    case ignoring
    case regular
}

/// The calls that make Flash, an accessory app, the active one; a fake in the tests.
@MainActor
public protocol AppActivator: AnyObject {
    /// `NSApp.activate()`: "doesn't guarantee app activation".
    func activate()
    /// The deprecated `activate(ignoringOtherApps: true)`, the middle step of the fallback.
    func activateIgnoringOtherApps()
    func setRegularPolicy(_ regular: Bool)
}

@MainActor
public final class SystemActivator: AppActivator {
    public init() {}

    public func activate() {
        NSApp.activate()
    }

    public func activateIgnoringOtherApps() {
        // Only after `activate()` was not honoured within half a second; the header says it "will
        // be deprecated in a future release".
        NSApp.activate(ignoringOtherApps: true)
    }

    public func setRegularPolicy(_ regular: Bool) {
        NSApp.setActivationPolicy(regular ? .regular : .accessory)
    }
}

/// The hosted windows one app has open, so the activation policy follows the last one. One object
/// per app, handed to every controller: no state is shared through the process, so a test's
/// windows never hold another test's policy.
@MainActor
public final class HostedWindows {
    /// Every controller with an open window.
    var open: Set<ObjectIdentifier> = []
    /// The regular policy is on for one of them.
    var isRegular = false

    public init() {}

    /// Whether any controller of this registry has a window open.
    public var anyOpen: Bool { !open.isEmpty }
}

/// Static window geometry and identity for a hosted SwiftUI window.
public struct HostedWindowSpec: Sendable {
    public var title: String
    public var identifier: String
    public var size: NSSize
    public var autosaveName: String?
    public var borderless: Bool
    /// The smallest the user may resize to; the opening size when `nil`.
    public var minSize: NSSize?
    /// An empty unified toolbar: macOS then centres the traffic lights 26 pt down, with room
    /// around them, instead of tucking them 16 pt into the corner.
    public var unifiedToolbar: Bool
    /// A titled window's own corner radius. macOS gives every titled window the same ~16 pt corner
    /// whatever its toolbar or sidebar (measured on screen); with a radius set the window turns
    /// clear and its content is clipped to this continuous corner, which the system rim and shadow
    /// then follow, while the traffic lights stay the real ones. `nil` keeps the system corner.
    public var cornerRadius: CGFloat?
    /// The SwiftUI content gets no safe area at all, so a view drawing its own chrome under the
    /// unified toolbar is laid out from the window's top edge. With the toolbar's safe area in
    /// place, every `.background(_:)` whose top lands on the toolbar's bottom line extends up
    /// over the toolbar (its default `ignoresSafeAreaEdges` is `.all`) and hides it.
    public var contentIgnoresSafeArea: Bool
    /// Show Flash in the Dock and ⌘Tab App Switcher while this window is open so users can return
    /// to it after switching to a browser or another app; automatically reverts to accessory mode
    /// once the last Dock-visible hosted window closes.
    public var showsInDock: Bool

    public init(
        title: String, identifier: String, size: NSSize, autosaveName: String?, borderless: Bool = false,
        minSize: NSSize? = nil, unifiedToolbar: Bool = false, cornerRadius: CGFloat? = nil,
        contentIgnoresSafeArea: Bool = false, showsInDock: Bool = false
    ) {
        self.title = title
        self.identifier = identifier
        self.size = size
        self.autosaveName = autosaveName
        self.borderless = borderless
        self.minSize = minSize
        self.unifiedToolbar = unifiedToolbar
        self.cornerRadius = cornerRadius
        self.contentIgnoresSafeArea = contentIgnoresSafeArea
        self.showsInDock = showsInDock
    }
}

/// Owns one hosted window while it is open; closing drops the window, its hosting controller and
/// the view's model, so the memory goes back. The activation policy returns to accessory only
/// when the last hosted window of its registry closes.
@MainActor
public final class HostedWindowController: NSObject, NSWindowDelegate {
    /// Time to wait for an asynchronous activation attempt to make the window key before trying
    /// the next fallback step.
    public static let activationFallbackDelay: Duration = .milliseconds(500)
    /// Per-window activation fallback delay; defaults to `activationFallbackDelay`.
    public var fallbackDelay: Duration = HostedWindowController.activationFallbackDelay

    public private(set) var window: HostedWindow?
    private let spec: HostedWindowSpec
    private let activator: AppActivator
    private let scheduler: Scheduler
    private let probe: TimingProbe?
    private var openedAtNs: UInt64 = 0
    private var hasBecomeKey = false
    /// The view's model, dropped with the window.
    private var retained: AnyObject?
    /// The app's hosted windows, shared by all its controllers.
    public let registry: HostedWindows
    /// The window closed (the owner drops its model).
    public var onClose: (@MainActor () -> Void)?
    /// The window lost key (a recording is cancelled).
    public var onResignKey: (@MainActor () -> Void)?
    /// Optional Esc handler forwarded to `HostedWindow.onCancel`.
    public var onCancel: (@MainActor () -> Bool)? {
        didSet { window?.onCancel = onCancel }
    }
    public private(set) var route: ActivationRoute?
    /// The step tried last. Activation is asynchronous, so a window often becomes key only after
    /// the check that follows the step, through the delegate; that late key belongs to this step.
    private var attempted = ActivationRoute.activate
    /// Whether the window is key now. A test host is never the active app, so its tests answer
    /// this themselves to walk the fallback steps.
    public var isKey: @MainActor (NSWindow) -> Bool = { $0.isKeyWindow }
    /// Puts the window in front; the tests keep it off the screen of the Mac they run on.
    public var orderFront: @MainActor (NSWindow) -> Void = { $0.makeKeyAndOrderFront(nil) }

    public init(
        spec: HostedWindowSpec, activator: AppActivator, scheduler: Scheduler, probe: TimingProbe?,
        registry: HostedWindows
    ) {
        self.registry = registry
        self.spec = spec
        self.activator = activator
        self.scheduler = scheduler
        self.probe = probe
    }

    public var isOpen: Bool { window != nil }

    /// Shows `view` (creating the window on first open) and makes it key.
    public func show<Content: View>(_ view: @autoclosure () -> Content, model: AnyObject?) {
        if window == nil {
            let styleMask: NSWindow.StyleMask =
                spec.borderless
                ? [.borderless]
                : [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
            let window = HostedWindow(
                contentRect: NSRect(origin: .zero, size: spec.size),
                styleMask: styleMask, backing: .buffered, defer: false)
            window.appearance = FlashThemeStore.shared.preferredNSAppearance
            window.title = spec.title
            window.identifier = NSUserInterfaceItemIdentifier(spec.identifier)
            window.setAccessibilityIdentifier(spec.identifier)
            if spec.borderless {
                window.isOpaque = false
                window.backgroundColor = .clear
                window.hasShadow = true
                window.isMovableByWindowBackground = true
            } else {
                window.titleVisibility = .hidden
                window.titlebarAppearsTransparent = true
                window.backgroundColor = FlashColor.bgWindow
                if spec.cornerRadius != nil {
                    window.isOpaque = false
                    window.backgroundColor = .clear
                }
                if spec.unifiedToolbar {
                    window.toolbar = NSToolbar(identifier: "\(spec.identifier).toolbar")
                    window.toolbarStyle = .unified
                }
            }
            // Kept by this controller, which drops it on close; "must be explicitly retained".
            window.isReleasedWhenClosed = false
            let host = NSHostingController(rootView: view())
            if spec.contentIgnoresSafeArea {
                host.safeAreaRegions = []
            }
            if spec.borderless {
                host.view.wantsLayer = true
                host.view.layer?.backgroundColor = FlashColor.clearCGColor
            } else if let radius = spec.cornerRadius {
                host.view.wantsLayer = true
                host.view.layer?.backgroundColor = FlashColor.clearCGColor
                host.view.layer?.cornerRadius = radius
                host.view.layer?.cornerCurve = .continuous
                host.view.layer?.masksToBounds = true
            }
            // No size from the SwiftUI side: from a root minimum the hosting controller sets the
            // window's smallest content size with the title bar's and toolbar's safe area added, so
            // the window opened taller than its token. The window's own `contentMinSize` cannot
            // hold the token either, because the hosting controller writes it again on layout; the
            // delegate's `windowWillResize` keeps the window's own minimum (the token size by default).
            host.sizingOptions = []
            window.contentViewController = host
            // After the content view controller, which resizes the window to its content.
            window.setContentSize(spec.size)
            window.delegate = self
            window.onCancel = onCancel
            // Naming the autosave only records later moves; the saved frame is read back on its own,
            // and centring is for a window that was never placed.
            if let autosaveName = spec.autosaveName {
                window.setFrameAutosaveName(autosaveName)
            }
            if let autosaveName = spec.autosaveName, !window.setFrameUsingName(autosaveName) {
                window.center()
            } else if spec.autosaveName == nil {
                centerOnMainScreen(window)
            } else if spec.autosaveName != nil, spec.borderless, window.contentLayoutRect.size != spec.size {
                window.setContentSize(spec.size)
                centerOnMainScreen(window)
            }
            fitOnScreen(window)
            self.window = window
            retained = model
            registry.open.insert(ObjectIdentifier(self))
        }
        // Windows without a saved frame are centred on every show, so a display change or a
        // move since the last open never leaves the window off-centre.
        if spec.autosaveName == nil, let window {
            centerOnMainScreen(window)
        }
        if spec.showsInDock, !registry.isRegular {
            registry.isRegular = true
            activator.setRegularPolicy(true)
        }
        openedAtNs = uptimeNanoseconds()
        hasBecomeKey = false
        route = nil
        attempted = .activate
        activator.activate()
        if let window { orderFront(window) }
        if let window, isKey(window) {
            becameKey(.activate)
            return
        }
        scheduler.schedule(after: fallbackDelay) { [weak self] in self?.fallback(step: 1) }
    }

    /// Centres the window in the main screen's full frame. The visible frame would shift the
    /// window by half the Dock's width when the Dock reserves space on the left; the token
    /// content size sets the width, while the frame height keeps a titled window's title bar
    /// inside the centred rect.
    private func centerOnMainScreen(_ window: NSWindow) {
        guard let frame = (NSScreen.main ?? NSScreen.screens.first)?.frame else {
            window.center()
            return
        }
        let x = (frame.minX + (frame.width - spec.size.width) / SettingsMetrics.centerDivisor).rounded()
        let y = (frame.minY + (frame.height - window.frame.size.height) / SettingsMetrics.centerDivisor).rounded()
        window.setFrameOrigin(NSPoint(x: x, y: y))
    }

    /// A window larger than the screen's usable area (a small display) shrinks to fit it, never
    /// below its minimum, and moves fully onto the screen.
    private func fitOnScreen(_ window: NSWindow) {
        guard let visible = (window.screen ?? NSScreen.main)?.visibleFrame else { return }
        let minimum = spec.minSize ?? spec.size
        var frame = window.frame
        frame.size.width = min(frame.width, max(visible.width, minimum.width))
        frame.size.height = min(frame.height, max(visible.height, minimum.height))
        frame.origin.x = min(max(frame.minX, visible.minX), max(visible.maxX - frame.width, visible.minX))
        frame.origin.y = min(max(frame.minY, visible.minY), max(visible.maxY - frame.height, visible.minY))
        if frame != window.frame { window.setFrame(frame, display: false) }
    }

    private func fallback(step: Int) {
        guard let window, !hasBecomeKey else { return }
        attempted = step == 1 ? .ignoring : .regular
        switch step {
        case 1:
            activator.activateIgnoringOtherApps()
        default:
            // The last resort: a Dock icon while the window is open.
            registry.isRegular = true
            activator.setRegularPolicy(true)
            activator.activate()
        }
        orderFront(window)
        if isKey(window) {
            becameKey(attempted)
        } else if step == 1 {
            scheduler.schedule(after: fallbackDelay) { [weak self] in self?.fallback(step: 2) }
        }
    }

    private func becameKey(_ route: ActivationRoute) {
        guard !hasBecomeKey else { return }
        hasBecomeKey = true
        self.route = route
        let label = Self.probeLabel(for: spec)
        probe?.write("\(label) key via=\(route.rawValue) \(uptimeNanoseconds() - openedAtNs)")
    }

    static func probeLabel(for spec: HostedWindowSpec) -> String {
        if spec.identifier.hasPrefix("flash."), spec.identifier.count > 6 {
            return String(spec.identifier.dropFirst(6))
        }
        if !spec.identifier.isEmpty {
            return spec.identifier
        }
        return spec.title.isEmpty ? "window" : spec.title.lowercased()
    }

    public func close() {
        window?.close()
    }

    // MARK: NSWindowDelegate

    public func windowDidBecomeKey(_ notification: Notification) {
        if !hasBecomeKey {
            becameKey(attempted)
        }
    }

    public func windowWillResize(_ sender: NSWindow, to frameSize: NSSize) -> NSSize {
        let minimum = spec.minSize ?? spec.size
        return NSSize(width: max(frameSize.width, minimum.width), height: max(frameSize.height, minimum.height))
    }

    public func windowDidResignKey(_ notification: Notification) {
        onResignKey?()
    }

    public func windowWillClose(_ notification: Notification) {
        window?.delegate = nil
        window?.contentViewController = nil
        window = nil
        retained = nil
        registry.open.remove(ObjectIdentifier(self))
        if registry.open.isEmpty, registry.isRegular {
            registry.isRegular = false
            activator.setRegularPolicy(false)
        }
        onClose?()
    }
}
