import ApplicationServices
import CoreGraphics
import Foundation

/// On-screen window queries and guarded clicks over `CGWindowListCopyWindowInfo`.
enum WindowList {
    /// Normal app windows and floating panels sit in `0..<1000`; cursor and screen shields sit higher.
    private static let maxInteractiveLayer = 1000
    /// Minimum size of a Quick Look preview window (excludes tiny system helper overlays).
    private static let minPreviewExtent: CGFloat = 100
    /// Frame match tolerance in points between AX and window-server bounds.
    private static let frameMatchTolerance: CGFloat = 2

    struct Entry {
        let pid: pid_t
        let number: Int
        let layer: Int
        let alpha: Double
        let ownerName: String
        let bounds: CGRect
    }

    static func windowFrame(_ info: [String: Any]) -> CGRect? {
        guard let raw = info[kCGWindowBounds as String] else { return nil }
        return CGRect(dictionaryRepresentation: raw as! CFDictionary)
    }

    static func onScreen() -> [Entry] {
        let list = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
        return list.compactMap { info -> Entry? in
            guard let pid = info[kCGWindowOwnerPID as String] as? pid_t,
                let number = info[kCGWindowNumber as String] as? Int,
                let bounds = windowFrame(info)
            else { return nil }
            return Entry(
                pid: pid, number: number,
                layer: info[kCGWindowLayer as String] as? Int ?? 0,
                alpha: info[kCGWindowAlpha as String] as? Double ?? 0,
                ownerName: info[kCGWindowOwnerName as String] as? String ?? "pid \(pid)",
                bounds: bounds)
        }
    }

    static func flashWindows(pid: pid_t) -> [Entry] {
        onScreen().filter { $0.pid == pid }
    }

    private static func isInteractive(_ entry: Entry) -> Bool {
        entry.layer >= 0 && entry.layer < maxInteractiveLayer && entry.alpha > 0
            && RunningProcess.bundleID(of: entry.pid) != "com.apple.dock"
    }

    /// The frontmost interactive on-screen window under `point`.
    static func frontWindow(at point: CGPoint) -> Entry? {
        onScreen().first { isInteractive($0) && $0.bounds.contains(point) }
    }

    /// The owner of another app's on-screen window lying over `rect` in front of Flash, if any.
    static func coveringWindow(over rect: CGRect, flash: LaunchedFlash) -> String? {
        for entry in onScreen() {
            if entry.pid == flash.pid { return nil }
            if isInteractive(entry), entry.bounds.intersects(rect) { return entry.ownerName }
        }
        return nil
    }

    /// On-screen windows of `flash` other than the launcher (the Quick Look preview).
    static func previewWindows(_ flash: LaunchedFlash) -> [Entry] {
        let launcher = AXReader.panel(pid: flash.pid).flatMap { AXReader.frame($0) }
        return flashWindows(pid: flash.pid).filter { entry in
            guard entry.layer >= 0, entry.bounds.width > minPreviewExtent, entry.bounds.height > minPreviewExtent else {
                return false
            }
            if let launcher, abs(launcher.width - entry.bounds.width) < frameMatchTolerance,
                abs(launcher.height - entry.bounds.height) < frameMatchTolerance
            {
                return false
            }
            return true
        }
    }

    static func previewWindow(_ flash: LaunchedFlash) -> Int? {
        previewWindows(flash).first?.number
    }

    static func previewFrame(_ flash: LaunchedFlash) -> CGRect? {
        previewWindows(flash).first?.bounds
    }

    /// Moves the preview so its top edge is at `top`, through its AX window.
    static func movePreview(_ flash: LaunchedFlash, toTop top: CGFloat) -> Bool {
        guard let frame = previewFrame(flash) else { return false }
        let app = AXUIElementCreateApplication(flash.pid)
        let window = AXReader.elements(app, kAXWindowsAttribute).first { element in
            AXReader.frame(element).map {
                abs($0.minX - frame.minX) < frameMatchTolerance && abs($0.minY - frame.minY) < frameMatchTolerance
            } ?? false
        }
        var origin = CGPoint(x: frame.minX, y: top)
        guard let window, let position = AXValueCreate(.cgPoint, &origin),
            AXUIElementSetAttributeValue(window, kAXPositionAttribute as CFString, position) == .success
        else { return false }
        return AXReader.wait(1) { abs((previewFrame(flash)?.minY ?? 0) - top) <= frameMatchTolerance }
    }

    /// The launcher's window number: Flash's on-screen window matching the launcher panel's AX frame.
    static func launcherWindow(_ flash: LaunchedFlash) -> Int? {
        guard let frame = AXReader.panel(pid: flash.pid).flatMap({ AXReader.frame($0) }) else { return nil }
        return flashWindows(pid: flash.pid).first {
            abs($0.bounds.width - frame.width) < frameMatchTolerance
                && abs($0.bounds.height - frame.height) < frameMatchTolerance
        }?.number
    }

    /// A left click at `point`, only when the frontmost window there belongs to `owner` (and is `window` if given).
    static func click(_ point: CGPoint, owner: pid_t, what: String, window: Int? = nil) throws {
        let hit = frontWindow(at: point)
        guard hit?.pid == owner, window == nil || hit?.number == window else {
            let own = flashWindows(pid: owner).map { "\($0.number)/\($0.layer)/\($0.bounds)" }
            throw UIFailure(
                "\(what) (\(window.map(String.init) ?? "any")) is not the frontmost window at the click point (\(hit.map { "\($0.pid)/\($0.number)" } ?? "none")); not clicking; windows: \(own)"
            )
        }
        let source = CGEventSource(stateID: .hidSystemState)
        for type in [CGEventType.leftMouseDown, .leftMouseUp] {
            CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: point, mouseButton: .left)?
                .post(tap: .cghidEventTap)
        }
    }
}
