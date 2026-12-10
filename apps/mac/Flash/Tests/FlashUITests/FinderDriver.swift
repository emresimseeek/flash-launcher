import AppKit
import ApplicationServices
import Foundation

/// Deadline for Finder to come to the front and open a requested window.
let finderDeadlineS: Double = 3

/// Finder's windows through AX. The windows a step opened are told apart from the user's by the
/// list taken before the step; only those are closed, by their close button, and Finder itself
/// is never quit.
struct FinderDriver {
    static let bundleID = "com.apple.finder"
    let pid: pid_t
    let before: [AXUIElement]

    init() throws {
        guard let app = NSRunningApplication.runningApplications(withBundleIdentifier: Self.bundleID).first else {
            throw UIFailure("Finder is not running")
        }
        pid = app.processIdentifier
        before = AXReader.windows(pid: pid)
    }

    func opened() -> [AXUIElement] {
        AXReader.windows(pid: pid).filter { window in !before.contains { CFEqual($0, window) } }
    }

    func openedTitles() -> [String] {
        opened().map { AXReader.string($0, kAXTitleAttribute) ?? "?" }
    }

    func waitForWindow(titled title: String, seconds: Double) -> AXUIElement? {
        var found: AXUIElement?
        _ = AXReader.wait(seconds) {
            found = opened().first { AXReader.string($0, kAXTitleAttribute) == title }
            return found != nil
        }
        return found
    }

    /// Whether the window shows `name` among its selected items: nil when no selection could be
    /// read at all (Finder's views differ in what they expose).
    func selects(_ name: String, in window: AXUIElement) -> Bool? {
        var seen = false
        var hit = false
        func walk(_ element: AXUIElement, _ depth: Int) {
            guard !hit, depth > 0 else { return }
            for attribute in [kAXSelectedRowsAttribute, kAXSelectedChildrenAttribute] {
                let selected = AXReader.elements(element, attribute)
                if !selected.isEmpty {
                    seen = true
                    if selected.contains(where: { AXReader.texts(under: $0, depth: 6).contains(name) }) { hit = true }
                }
            }
            for child in AXReader.elements(element, kAXChildrenAttribute) { walk(child, depth - 1) }
        }
        walk(window, 14)
        return seen ? hit : nil
    }

    /// Moves and sizes a window this driver saw open.
    func place(_ window: AXUIElement, at frame: CGRect) throws {
        var origin = frame.origin
        var size = frame.size
        guard let position = AXValueCreate(.cgPoint, &origin), let extent = AXValueCreate(.cgSize, &size),
            AXUIElementSetAttributeValue(window, kAXPositionAttribute as CFString, position) == .success,
            AXUIElementSetAttributeValue(window, kAXSizeAttribute as CFString, extent) == .success
        else { throw UIFailure("the Finder window could not be moved") }
    }

    func closeOpened() {
        for window in opened() {
            guard let button = AXReader.attribute(window, kAXCloseButtonAttribute),
                CFGetTypeID(button) == AXUIElementGetTypeID()
            else { continue }
            _ = AXReader.press(button as! AXUIElement)
        }
        _ = AXReader.wait(finderDeadlineS) { opened().isEmpty }
    }
}

func frontBundle() -> String {
    AXReader.frontmostPID().flatMap { RunningProcess.bundleID(of: $0) } ?? "?"
}

/// Posts `post` to Flash's search field, waits for Finder to come to front and open a new window
/// titled `title` within `finderDeadlineS`, and returns the window and elapsed seconds.
func openInFinder(
    _ flash: LaunchedFlash, finder: FinderDriver, title: String, postName: String, post: () -> Void
) throws -> (window: AXUIElement, elapsedSeconds: Double) {
    let posted = Date()
    try postToQuery(flash, postName, post)
    guard waitFrontmost(bundleID: FinderDriver.bundleID, seconds: finderDeadlineS) else {
        throw UIFailure("Finder did not come to the front within \(Int(finderDeadlineS)) s (front: \(frontBundle()))")
    }
    let remaining = max(0.1, finderDeadlineS - Date().timeIntervalSince(posted))
    guard let window = finder.waitForWindow(titled: title, seconds: remaining) else {
        throw UIFailure(
            "no new Finder window titled \(title) within \(Int(finderDeadlineS)) s; new windows: \(finder.openedTitles())"
        )
    }
    return (window, Date().timeIntervalSince(posted))
}
