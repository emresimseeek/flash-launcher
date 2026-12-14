import AppKit
import Carbon.HIToolbox
import Quartz

/// How Quick Look comes up over the launcher. `nonactivating` keeps the app in front where it was
/// (the launcher's own mode); `activating` is the named fallback for a Mac where the preview does not
/// show over a panel of an app that is not active.
public enum PreviewMode: String, Sendable {
    case nonactivating, activating
}

/// The mode that ships; one constant, never both.
public let shippedPreview = PreviewMode.nonactivating

/// The system preview panel as the controller drives it, so the logic tests use a fake.
@MainActor
public protocol PreviewPanel: AnyObject {
    var isVisible: Bool { get }
    var isKeyWindow: Bool { get }
    var window: NSWindow? { get }
    func show()
    func close()
    func forceClose()
    func reloadData()
    func updateController()
}

extension PreviewPanel {
    public func forceClose() { close() }
}

/// `QLPreviewPanel.shared()`: one per app, never subclassed.
@MainActor
public final class SystemPreviewPanel: PreviewPanel {
    public init() {}

    private var exists: Bool { QLPreviewPanel.sharedPreviewPanelExists() }

    public var isVisible: Bool { exists && QLPreviewPanel.shared().isVisible }
    public var isKeyWindow: Bool { exists && QLPreviewPanel.shared().isKeyWindow }
    public var window: NSWindow? { exists ? QLPreviewPanel.shared() : nil }

    // Ordered front without taking the key, so the launcher keeps the keyboard and its field keeps
    // typing.
    public func show() {
        guard let panel = QLPreviewPanel.shared() else { return }
        // An inactive app's panel cannot hold the key, so a preview that tries to take it leaves the
        // launcher without it; the preview takes the key only when a click asks for it.
        if (panel.currentController as AnyObject?) != nil { panel.becomesKeyOnlyIfNeeded = true }
        panel.orderFront(nil)
    }
    public func close() { if exists { QLPreviewPanel.shared().orderOut(nil) } }
    public func forceClose() {
        guard exists, let preview = QLPreviewPanel.shared() else { return }
        preview.orderOut(nil)
        if preview.isVisible {
            preview.order(.out, relativeTo: 0)
        }
    }
    public func reloadData() { if exists { QLPreviewPanel.shared().reloadData() } }
    // The responder chain changes without notice when the launcher shows over another app.
    public func updateController() { QLPreviewPanel.shared().updateController() }
}

/// The preview of the selected file row: the panel's data source and delegate. Owned strongly by the
/// launcher controller for the app's life, because the panel holds both as `assign`.
@MainActor
public final class QuickLookController: NSObject, QLPreviewPanelDataSource, QLPreviewPanelDelegate {
    private let panel: PreviewPanel
    /// The file shown, from the row's icon key (its absolute path); nothing is read by Flash.
    public private(set) var url: URL?
    /// The keys the preview does not handle itself, handed back to the launcher.
    public var onKey: (@MainActor (PreviewKey) -> Void)?
    /// A preview session is running.
    public private(set) var isControlling = false

    public enum PreviewKey: Equatable, Sendable {
        case escape, up, down, toggle
    }

    public init(panel: PreviewPanel) {
        self.panel = panel
        super.init()
    }

    public var isOpen: Bool { panel.isVisible }
    public var isKey: Bool { panel.isKeyWindow }

    /// Cmd+Y: shows `url`, or closes the preview when it is open.
    public func toggle(_ url: URL) {
        if panel.isVisible {
            close()
            return
        }
        self.url = url
        panel.updateController()
        panel.show()
        panel.reloadData()
    }

    /// The selection moved while the preview is open: show the new file, or close for a row that is
    /// no file.
    public func follow(_ url: URL?) {
        guard panel.isVisible else { return }
        guard let url else {
            close()
            return
        }
        self.url = url
        panel.reloadData()
    }

    public func close() {
        guard panel.isVisible else { return }
        // A preview that took the key after the launcher hid still names the hidden launcher as
        // its controller (`QLPreviewPanel` re-reads the responder chain only on `updateController`
        // or a key change), so it drops it first: the launcher refuses control once hidden.
        panel.updateController()
        panel.close()
    }

    /// Last-resort dismiss after repeated `orderOut` beats left a hidden launcher's preview on
    /// screen. Kept off the normal `Cmd+Y` / `Esc` close path so reopening stays intact.
    public func forceClose() {
        guard panel.isVisible else { return }
        panel.updateController()
        panel.forceClose()
    }

    // MARK: control, from the responders that answer for the panel

    public func begin(_ preview: QLPreviewPanel) {
        isControlling = true
        preview.dataSource = self
        preview.delegate = self
    }

    public func end(_ preview: QLPreviewPanel) {
        isControlling = false
        preview.dataSource = nil
        preview.delegate = nil
    }

    // MARK: QLPreviewPanelDataSource

    public nonisolated func numberOfPreviewItems(in panel: QLPreviewPanel!) -> Int {
        MainActor.assumeIsolated { url == nil ? 0 : 1 }
    }

    public nonisolated func previewPanel(_ panel: QLPreviewPanel!, previewItemAt index: Int) -> (any QLPreviewItem)! {
        let shown = MainActor.assumeIsolated { url }
        return shown.map { $0 as NSURL }
    }

    // MARK: QLPreviewPanelDelegate

    /// A key the preview did not handle: Esc closes it and gives the keys back to the launcher, the
    /// arrows move the launcher's selection, Cmd+Y closes.
    public nonisolated func previewPanel(_ panel: QLPreviewPanel!, handle event: NSEvent!) -> Bool {
        guard let event, event.type == .keyDown else { return false }
        let key = QuickLookController.previewKey(event)
        guard let key else { return false }
        MainActor.assumeIsolated { onKey?(key) }
        return true
    }

    nonisolated static func previewKey(_ event: NSEvent) -> PreviewKey? {
        let flags = event.modifierFlags.intersection(.chordModifiers)
        switch Int(event.keyCode) {
        case kVK_Escape: return .escape
        case kVK_UpArrow: return .up
        case kVK_DownArrow: return .down
        case kVK_ANSI_Y where flags == .command: return .toggle
        default: return nil
        }
    }
}
