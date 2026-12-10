import ApplicationServices
import CoreGraphics
import Foundation

/// Reads apps through the Accessibility API, as an assistive app would.
enum AXReader {
    /// Default wait budget for UI state transitions.
    static let defaultWaitSeconds: Double = 2
    /// Poll step for `wait` (5 ms keeps latency measurement crisp without burning CPU).
    static let pollIntervalUs: useconds_t = 5_000
    /// Default depth when searching inside a known window or panel.
    static let axSearchDepth = 12
    /// Deeper bound when searching across arbitrary windows or SwiftUI sheets.
    static let windowSearchDepth = 16
    /// Depth inside a single table row to reach its title/description cell.
    static let rowSearchDepth = 4
    /// Default depth for collecting text values under a subtree.
    static let textSearchDepth = 8
    /// Maximum depth for diagnostic AX tree dumps.
    static let treeDumpDepth = 7
    /// Maximum parent hops from a sidebar label up to its enclosing AXRow.
    static let rowAncestorLimit = 6

    static func attribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success else { return nil }
        return value
    }

    static func elements(_ element: AXUIElement, _ name: String) -> [AXUIElement] {
        (attribute(element, name) as? [AXUIElement]) ?? []
    }

    static func string(_ element: AXUIElement, _ name: String) -> String? {
        attribute(element, name) as? String
    }

    static func identifier(_ element: AXUIElement) -> String? {
        string(element, kAXIdentifierAttribute)
    }

    static func frame(_ element: AXUIElement) -> CGRect? {
        guard let position = attribute(element, kAXPositionAttribute), let size = attribute(element, kAXSizeAttribute),
            CFGetTypeID(position) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID()
        else { return nil }
        var point = CGPoint.zero
        var extent = CGSize.zero
        // The type IDs were checked above, so these casts cannot fail.
        guard AXValueGetValue(position as! AXValue, .cgPoint, &point),
            AXValueGetValue(size as! AXValue, .cgSize, &extent)
        else { return nil }
        return CGRect(origin: point, size: extent)
    }

    /// The pid of the frontmost app, read through AX: `NSWorkspace.frontmostApplication` keeps its
    /// value "until the next turn of the main run loop", which a test process does not turn.
    static func frontmostPID() -> pid_t? {
        let system = AXUIElementCreateSystemWide()
        guard let app = attribute(system, kAXFocusedApplicationAttribute) else { return nil }
        var pid: pid_t = 0
        // `kAXFocusedApplicationAttribute` holds an AXUIElement.
        guard AXUIElementGetPid(app as! AXUIElement, &pid) == .success else { return nil }
        return pid
    }

    static func focusedElement(ofPID pid: pid_t) -> AXUIElement? {
        attribute(AXUIElementCreateApplication(pid), kAXFocusedUIElementAttribute).map { $0 as! AXUIElement }
    }

    static func focusedWindow(ofPID pid: pid_t) -> AXUIElement? {
        attribute(AXUIElementCreateApplication(pid), kAXFocusedWindowAttribute).map { $0 as! AXUIElement }
    }

    /// The first element under `root` (depth first, at most `depth` levels) with `identifier`.
    static func find(_ identifier: String, under root: AXUIElement, depth: Int = axSearchDepth) -> AXUIElement? {
        if self.identifier(root) == identifier { return root }
        guard depth > 0 else { return nil }
        for child in elements(root, kAXChildrenAttribute) {
            if let hit = find(identifier, under: child, depth: depth - 1) {
                return hit
            }
        }
        return nil
    }

    /// Flash's panel window, when it is on screen.
    static func panel(pid: pid_t) -> AXUIElement? {
        elements(AXUIElementCreateApplication(pid), kAXWindowsAttribute).first { identifier($0) == "flash.panel" }
    }

    static func windows(pid: pid_t) -> [AXUIElement] {
        elements(AXUIElementCreateApplication(pid), kAXWindowsAttribute)
    }

    /// The results table inside Flash's panel window, when shown.
    static func resultsTable(pid: pid_t) -> AXUIElement? {
        guard let panel = panel(pid: pid) else { return nil }
        return find("flash.results", under: panel)
    }

    /// The panel's rows as their titles (the `flash.row.title` element of each row).
    static func rowTitles(pid: pid_t) -> [String] {
        guard let table = resultsTable(pid: pid) else { return [] }
        return elements(table, kAXRowsAttribute).map { row in
            find("flash.row.title", under: row, depth: rowSearchDepth).flatMap { string($0, kAXValueAttribute) } ?? ""
        }
    }

    /// The first row with a title: section headers ("Results", `Use "x" with…`) have none, so
    /// this is the row Enter or a click acts on first, whatever header sits above it.
    static func topRowTitle(pid: pid_t) -> String? {
        rowTitles(pid: pid).first { !$0.isEmpty }
    }

    /// The table index of `topRowTitle`'s row, the index `selectedRows` reports for it.
    static func topRowIndex(pid: pid_t) -> Int? {
        rowTitles(pid: pid).firstIndex { !$0.isEmpty }
    }

    /// The titles of the rows that have one, in order, headers left out: what ⌘1-9 count.
    static func selectableTitles(pid: pid_t) -> [String] {
        rowTitles(pid: pid).filter { !$0.isEmpty }
    }

    /// Every row's text: its title when it has one, else the first text under it (a section
    /// header's name); "" for a row without text.
    static func rowTexts(pid: pid_t) -> [String] {
        guard let table = resultsTable(pid: pid) else { return [] }
        return elements(table, kAXRowsAttribute).map { row in
            if let title = find("flash.row.title", under: row, depth: rowSearchDepth).flatMap({
                string($0, kAXValueAttribute)
            }) {
                return title
            }
            return texts(under: row, depth: rowSearchDepth).first ?? ""
        }
    }

    /// Every static text string visible across the result rows (titles, subtitles, kind labels).
    static func allRowTexts(pid: pid_t) -> [String] {
        guard let table = resultsTable(pid: pid) else { return [] }
        return elements(table, kAXRowsAttribute).flatMap { texts(under: $0, depth: rowSearchDepth) }
    }

    /// Each result row's accessibility label (`kAXDescriptionAttribute` on `flash.row.title`),
    /// which carries both the title and any accessory text (such as "Current" or memory usage).
    static func rowLabels(pid: pid_t) -> [String] {
        guard let table = resultsTable(pid: pid) else { return [] }
        return elements(table, kAXRowsAttribute).compactMap { row in
            find("flash.row.title", under: row, depth: rowSearchDepth).flatMap {
                string($0, kAXDescriptionAttribute)
            }
        }
    }

    /// The action list's entries as VoiceOver reads them: each cell's label, "name, shortcut" or the
    /// name alone. The cell view sets that label, which AX exposes as the description.
    static func actionTexts(pid: pid_t) -> [String] {
        // The list has its own window beside the launcher's.
        guard let table = find("flash.actions.table", pid: pid) else { return [] }
        return elements(table, kAXRowsAttribute).map { row in description(under: row, depth: rowSearchDepth) ?? "" }
    }

    /// Dumps an AX subtree as `role#identifier"description"=value` lines, for failure diagnostics.
    static func axTree(under root: AXUIElement, maxDepth: Int = treeDumpDepth) -> String {
        var lines: [String] = []
        func walk(_ element: AXUIElement, _ depth: Int) {
            let role = string(element, kAXRoleAttribute) ?? "?"
            let id = identifier(element) ?? ""
            let text = string(element, kAXDescriptionAttribute) ?? ""
            let value = string(element, kAXValueAttribute) ?? ""
            lines.append(String(repeating: " ", count: depth) + "\(role)#\(id)\"\(text)\"=\(value)")
            guard depth < maxDepth else { return }
            for child in elements(element, kAXChildrenAttribute) { walk(child, depth + 1) }
        }
        walk(root, 0)
        return lines.joined(separator: " | ")
    }

    /// The action list's AX tree as `role#identifier"description"` lines, for a failure message.
    static func actionTree(pid: pid_t) -> String {
        guard let list = find("flash.actions.table", pid: pid) else { return "no flash.actions.table" }
        return axTree(under: list)
    }

    /// The first non-empty description under `root`, depth first.
    static func description(under root: AXUIElement, depth: Int) -> String? {
        if let text = string(root, kAXDescriptionAttribute), !text.isEmpty { return text }
        guard depth > 0 else { return nil }
        for child in elements(root, kAXChildrenAttribute) {
            if let hit = description(under: child, depth: depth - 1) { return hit }
        }
        return nil
    }

    /// The text values under `root`, depth first.
    static func texts(under root: AXUIElement, depth: Int = textSearchDepth) -> [String] {
        var out: [String] = []
        if let value = string(root, kAXValueAttribute), !value.isEmpty { out.append(value) }
        guard depth > 0 else { return out }
        for child in elements(root, kAXChildrenAttribute) {
            out += texts(under: child, depth: depth - 1)
        }
        return out
    }

    /// The window of `pid` with `identifier`.
    static func window(pid: pid_t, identifier wanted: String) -> AXUIElement? {
        windows(pid: pid).first { identifier($0) == wanted }
    }

    /// The first element with `identifier` in any window of `pid` (a sheet is its own window to AX).
    static func find(_ wanted: String, pid: pid_t, depth: Int = windowSearchDepth) -> AXUIElement? {
        for window in windows(pid: pid) {
            if let hit = find(wanted, under: window, depth: depth) { return hit }
        }
        return nil
    }

    static func press(_ element: AXUIElement) -> Bool {
        AXUIElementPerformAction(element, kAXPressAction as CFString) == .success
    }

    /// Selects the list row that holds `element`: a sidebar entry's text takes AXPress without
    /// changing the page, while the row's AXSelected does.
    static func selectRow(holding element: AXUIElement) -> Bool {
        var current: AXUIElement? = element
        for _ in 0..<rowAncestorLimit {
            guard let candidate = current else { return false }
            if string(candidate, kAXRoleAttribute) == kAXRowRole {
                _ = AXUIElementPerformAction(candidate, "AXScrollToVisible" as CFString)
                return AXUIElementSetAttributeValue(candidate, kAXSelectedAttribute as CFString, kCFBooleanTrue)
                    == .success
            }
            // `kAXParentAttribute` holds an AXUIElement.
            current = attribute(candidate, kAXParentAttribute).map { $0 as! AXUIElement }
        }
        return false
    }

    /// Finds the enclosing `AXRow` of the first element with `identifier` under `root` while
    /// walking down the AX tree, avoiding off-screen SwiftUI list cells whose `AXParent` is nil.
    static func findRow(containing wanted: String, under root: AXUIElement, depth: Int) -> AXUIElement? {
        findRowWalk(wanted, under: root, enclosingRow: nil, depth: depth)
    }

    private static func findRowWalk(
        _ wanted: String, under root: AXUIElement, enclosingRow: AXUIElement?, depth: Int
    ) -> AXUIElement? {
        let row = string(root, kAXRoleAttribute) == kAXRowRole ? root : enclosingRow
        if identifier(root) == wanted { return row }
        guard depth > 0 else { return nil }
        for child in elements(root, kAXChildrenAttribute) {
            if let hit = findRowWalk(wanted, under: child, enclosingRow: row, depth: depth - 1) { return hit }
        }
        return nil
    }

    /// Scrolls `row` into view (if off-screen in a long sidebar) and selects it.
    static func selectRow(_ row: AXUIElement) -> Bool {
        _ = AXUIElementPerformAction(row, "AXScrollToVisible" as CFString)
        return AXUIElementSetAttributeValue(row, kAXSelectedAttribute as CFString, kCFBooleanTrue) == .success
    }

    static func focus(_ element: AXUIElement) -> Bool {
        AXUIElementSetAttributeValue(element, kAXFocusedAttribute as CFString, kCFBooleanTrue) == .success
    }

    static func focusedIdentifier(pid: pid_t) -> String? {
        focusedElement(ofPID: pid).flatMap { identifier($0) }
    }

    /// The block row number of table line `line`: its place among the lines that have a title,
    /// headers left out. The app's own lines (`ql shown`, `ql follow`) name rows by this number.
    static func rowNumber(ofLine line: Int, titles: [String]) -> Int {
        titles.prefix(line).filter { !$0.isEmpty }.count
    }

    /// The block row number of the selected row; a list with no selection fails the step.
    static func selectedRowNumber(pid: pid_t) throws -> Int {
        guard let line = selectedRows(pid: pid).first else { throw UIFailure("no row is selected") }
        return rowNumber(ofLine: line, titles: rowTitles(pid: pid))
    }

    /// Whether the panel shows the section name `header`: a header line of the list or the fixed
    /// label above a message, both marked `flash.header`; a row title never counts.
    static func showsHeader(_ header: String, pid: pid_t) -> Bool {
        guard let panel = panel(pid: pid) else { return false }
        func walk(_ element: AXUIElement, _ depth: Int) -> Bool {
            if identifier(element) == "flash.header", string(element, kAXValueAttribute) == header { return true }
            guard depth > 0 else { return false }
            return elements(element, kAXChildrenAttribute).contains { walk($0, depth - 1) }
        }
        return walk(panel, axSearchDepth)
    }

    /// The indexes of the selected rows.
    static func selectedRows(pid: pid_t) -> [Int] {
        guard let table = resultsTable(pid: pid) else { return [] }
        let rows = elements(table, kAXRowsAttribute)
        let selected = elements(table, kAXSelectedRowsAttribute)
        return selected.compactMap { chosen in rows.firstIndex { CFEqual($0, chosen) } }
    }

    static func queryValue(pid: pid_t) -> String? {
        guard let panel = panel(pid: pid), let field = find("flash.query", under: panel) else { return nil }
        return string(field, kAXValueAttribute)
    }

    static func queryIsFocused(pid: pid_t) -> Bool {
        focusedIdentifier(pid: pid) == "flash.query"
    }

    /// Polls `check` every 5 ms for up to `defaultWaitSeconds`.
    static func wait(_ check: () -> Bool) -> Bool {
        wait(defaultWaitSeconds, check)
    }

    /// Polls `check` every 5 ms for up to `seconds`.
    static func wait(_ seconds: Double, _ check: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if check() { return true }
            usleep(pollIntervalUs)
        }
        return check()
    }
}

/// The active app as LaunchServices sees it (`lsappinfo front`, then its pid). Unlike AX's focused
/// application, which follows the keyboard into a non-activating panel, this is the app that owns the
/// menu bar, which is what mode A promises to keep.
enum LaunchServicesFront {
    static func pid() -> pid_t? {
        guard let asn = run(["front"])?.trimmingCharacters(in: .whitespacesAndNewlines), !asn.isEmpty,
            let info = run(["info", "-only", "pid", asn]),
            let range = info.range(of: #"pid = (\d+)"#, options: .regularExpression)
        else { return nil }
        return pid_t(info[range].split(separator: " ").last ?? "")
    }

    private static func run(_ arguments: [String]) -> String? {
        runTool("/usr/bin/lsappinfo", arguments: arguments)?.stdout
    }
}
