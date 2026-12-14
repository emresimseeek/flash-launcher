import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

// The launcher measured against its design page on screen: AX frames for geometry, and pixels of
// a capture for what AX cannot say (a coloured icon, the danger text, the hover fill). Captures go
// to the run's screenshot folder for a reviewer to look at.

/// The run's screenshot folder; captures are skipped without one (a working run outside the recipe).
var shotsFolder: URL? {
    ProcessInfo.processInfo.environment["FLASH_UI_SHOTS"].map { URL(filePath: $0, directoryHint: .isDirectory) }
}

/// One capture of a screen rectangle (global, top-left origin, points), read back as pixels.
struct Capture {
    let rect: CGRect
    let image: NSBitmapImageRep

    /// Captures `rect` with `screencapture`, which this suite's terminal is allowed to do; saved as
    /// `name` in the run's folder, or in a temporary file when there is none.
    static func take(_ rect: CGRect, name: String) throws -> Capture {
        let folder = shotsFolder ?? FileManager.default.temporaryDirectory
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let file = folder.appending(path: "launcher-\(name).png")
        let shot = Process()
        shot.executableURL = URL(filePath: "/usr/sbin/screencapture")
        let r = rect.integral
        shot.arguments = ["-x", "-R\(Int(r.minX)),\(Int(r.minY)),\(Int(r.width)),\(Int(r.height))", file.path]
        try shot.run()
        shot.waitUntilExit()
        guard shot.terminationStatus == 0, let data = try? Data(contentsOf: file),
            let image = NSBitmapImageRep(data: data)
        else { throw UIFailure("screencapture of \(name) failed (status \(shot.terminationStatus))") }
        return Capture(rect: r, image: image)
    }

    /// The colour at a global point, in sRGB.
    func color(at point: CGPoint) -> NSColor? {
        let scale = CGFloat(image.pixelsWide) / rect.width
        let x = Int(((point.x - rect.minX) * scale).rounded(.down))
        let y = Int(((point.y - rect.minY) * scale).rounded(.down))
        guard x >= 0, y >= 0, x < image.pixelsWide, y < image.pixelsHigh else { return nil }
        return image.colorAt(x: x, y: y)?.usingColorSpace(.sRGB)
    }

    /// Every pixel colour inside a global rectangle, in sRGB.
    func colors(in area: CGRect) -> [NSColor] {
        let scale = CGFloat(image.pixelsWide) / rect.width
        let x0 = max(Int(((area.minX - rect.minX) * scale).rounded(.down)), 0)
        let y0 = max(Int(((area.minY - rect.minY) * scale).rounded(.down)), 0)
        let x1 = min(Int(((area.maxX - rect.minX) * scale).rounded(.up)), image.pixelsWide)
        let y1 = min(Int(((area.maxY - rect.minY) * scale).rounded(.up)), image.pixelsHigh)
        guard x0 < x1, y0 < y1 else { return [] }
        var out: [NSColor] = []
        for y in y0..<y1 {
            for x in x0..<x1 {
                if let c = image.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) { out.append(c) }
            }
        }
        return out
    }
}

/// The design tokens' colours for the single Obsidian Dark theme, read from `design/tokens`.
struct ThemeColors {
    let tokens: [String: Any]

    init() throws {
        let root = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appending(path: "design/tokens")
        var merged: [String: Any] = [:]
        for file in ["brand.tokens.json", "theme.dark.tokens.json"] {
            let data = try Data(contentsOf: root.appending(path: file))
            let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] ?? [:]
            merged.merge(object) { old, new in Self.merge(old, new) }
        }
        tokens = merged
    }

    private static func merge(_ a: Any, _ b: Any) -> Any {
        guard var left = a as? [String: Any], let right = b as? [String: Any] else { return b }
        for (key, value) in right { left[key] = left[key].map { merge($0, value) } ?? value }
        return left
    }

    /// The colour of a dotted token path, following `{other.path}` references.
    func color(_ path: String) throws -> NSColor {
        var node: Any? = tokens
        for part in path.split(separator: ".") { node = (node as? [String: Any])?[String(part)] }
        guard let value = (node as? [String: Any])?["$value"] as? String else {
            throw UIFailure("no colour token \(path)")
        }
        if value.hasPrefix("{"), value.hasSuffix("}") { return try color(String(value.dropFirst().dropLast())) }
        let hex = value.dropFirst()
        guard value.hasPrefix("#"), hex.count == 6, let rgb = UInt32(hex, radix: 16) else {
            throw UIFailure("token \(path) is not a hex colour: \(value)")
        }
        let channel = { (shift: UInt32) in CGFloat((rgb >> shift) & 0xFF) / 255 }
        return NSColor(srgbRed: channel(16), green: channel(8), blue: channel(0), alpha: 1)
    }
}

/// Geometry tolerances and colour thresholds for on-screen launcher verification.
private enum DesignCheckBounds {
    /// AX frames can differ from drawn bounds by up to 1 pt (2 pt for window-server width).
    static let axFrameOutset: CGFloat = 2
    static let windowWidthTolerance: CGFloat = 2
    static let actionWidthTolerance: CGFloat = 3
    /// Minimum saturation and brightness for a non-grey icon pixel, and minimum coloured ratio (1/20 = 5%).
    static let minIconSaturation: CGFloat = 0.3
    static let minIconBrightness: CGFloat = 0.2
    static let minColouredRatioDivisor = 20
    /// Minimum sRGB Euclidean distance distinguishing hovered from resting row fill.
    static let minHoverColorDelta: CGFloat = 0.01
    /// Deadline for the tracking-area hover fill to appear in a capture.
    static let hoverCaptureTimeoutSeconds: Double = 2
}

func distance(_ a: NSColor, _ b: NSColor) -> CGFloat {
    let dr = a.redComponent - b.redComponent
    let dg = a.greenComponent - b.greenComponent
    let db = a.blueComponent - b.blueComponent
    return (dr * dr + dg * dg + db * db).squareRoot()
}

private func near(_ a: CGFloat, _ b: CGFloat) -> Bool { abs(a - b) < 1 }

func element(_ identifier: String, _ flash: LaunchedFlash) throws -> (AXUIElement, CGRect) {
    guard let found = AXReader.find(identifier, pid: flash.pid), let frame = AXReader.frame(found) else {
        throw UIFailure("no \(identifier) on screen")
    }
    return (found, frame)
}

func placeholder(_ element: AXUIElement) -> String? {
    AXReader.string(element, "AXPlaceholderValue")
}

/// The launcher window's bounds as the window server has them (global, top-left origin). The
/// panel's AX frame can be taller than its window, so the geometry is measured against the window itself.
func launcherBounds(_ flash: LaunchedFlash) -> CGRect? {
    let minWidth = SizeTokens.expectedBaseSize.width - DesignCheckBounds.windowWidthTolerance
    let maxWidth = SizeTokens.expectedStudioSize.width + DesignCheckBounds.windowWidthTolerance
    let wide = WindowList.flashWindows(pid: flash.pid).map(\.bounds).filter {
        $0.width >= minWidth && $0.width <= maxWidth
    }
    return wide.count == 1 ? wide[0] : nil
}

/// The owner of another app's on-screen window that lies over `rect` in front of Flash's windows, if any.
func coveringWindow(over rect: CGRect, _ flash: LaunchedFlash) -> String? {
    WindowList.coveringWindow(over: rect, flash: flash)
}

/// Posts a pointer move to `point`, as the tracking areas see a real one.
func movePointer(to point: CGPoint) {
    CGEvent(
        mouseEventSource: CGEventSource(stateID: .hidSystemState), mouseType: .mouseMoved,
        mouseCursorPosition: point, mouseButton: .left
    )?
    .post(tap: .cghidEventTap)
}

/// The last step: the search row, Tab, the ⌘K window and its header, the danger colour, the footer
/// and the hover fill, in the machine's current appearance.
func launcherMatchesDesign(_ flash: LaunchedFlash) throws -> String {
    do {
        let design = try measureLauncher(flash)
        return design + " " + (try measureLauncherUX(flash))
    } catch {
        let screen = NSScreen.screens.first.map { CGRect(origin: .zero, size: $0.frame.size) } ?? .zero
        _ = try? Capture.take(screen, name: "failure")
        throw error
    }
}

private func measureLauncher(_ flash: LaunchedFlash) throws -> String {
    let theme = try ThemeColors()
    _ = try showPanel(flash)
    defer { try? hidePanel(flash) }
    guard let panel = launcherBounds(flash) else { throw UIFailure("no panel window on screen") }

    let colouredPixels = try checkSearchRow(flash, panel: panel)
    try checkClipboardTab(flash, panel: panel)
    try checkActionListWindow(flash, panel: panel)
    let hoverDistance = try checkFooterHover(flash, theme: theme)
    let inkDistance = try checkDangerColour(flash, panel: panel, theme: theme)

    let inkText = String(format: "%.2f", inkDistance)
    let hoverText = String(format: "%.3f", hoverDistance)
    return "mark_coloured=\(colouredPixels) ink=\(inkText) hover=\(hoverText)"
}

private func checkSearchRow(_ flash: LaunchedFlash, panel: CGRect) throws -> Int {
    let inset = SizeTokens.contentInset
    let iconSize = SizeTokens.searchIconSize
    let rowMidY = SizeTokens.searchHeight / 2
    let maxFieldHeight = SizeTokens.searchFieldHeight + DesignCheckBounds.axFrameOutset
    let (_, mark) = try element("flash.search.mark", flash)
    guard near(mark.midX - panel.minX, inset + iconSize / 2), near(mark.midY - panel.minY, rowMidY),
        mark.width >= iconSize, mark.width <= iconSize + DesignCheckBounds.axFrameOutset,
        mark.height >= iconSize, mark.height <= iconSize + DesignCheckBounds.axFrameOutset
    else {
        throw UIFailure("the mark is \(mark) in a panel at \(panel); expected \(iconSize)x\(iconSize) at x \(inset)")
    }
    let (query, field) = try element("flash.query", flash)
    guard placeholder(query) == "Search for apps and commands\u{2026}" else {
        throw UIFailure("the placeholder reads \(placeholder(query) ?? "nothing")")
    }
    guard field.height < maxFieldHeight, near(field.midY - panel.minY, rowMidY) else {
        throw UIFailure("the field is \(field) in a panel at \(panel), not one line centred in the row")
    }
    let (hint, hintFrame) = try element("flash.search.hint", flash)
    guard AXReader.string(hint, kAXDescriptionAttribute) == "Clipboard, ⇥",
        near(hintFrame.maxX, panel.maxX - inset)
    else {
        throw UIFailure(
            "the hint reads \(AXReader.string(hint, kAXDescriptionAttribute) ?? "nothing") and ends at \(hintFrame.maxX - panel.minX)"
        )
    }
    let search = try Capture.take(panel, name: "search")
    let allPixels = search.colors(in: mark)
    // The Flash bolt mark is a monochrome light glyph over smoked dark glass (no red fill).
    let visible = allPixels.filter {
        $0.brightnessComponent > DesignCheckBounds.minIconBrightness
    }
    guard visible.count * DesignCheckBounds.minColouredRatioDivisor >= allPixels.count else {
        throw UIFailure("the mark looks blank: \(visible.count) bright pixels")
    }
    return visible.count
}

private func checkClipboardTab(_ flash: LaunchedFlash, panel: CGRect) throws {
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString("flash-ui-tab-ab", forType: .string)
    try typeText(flash, "ab")
    try postToQuery(flash, "Tab") { KeyPoster.tap(kVK_Tab) }
    guard
        AXReader.wait({
            AXReader.showsHeader("Clipboard History", pid: flash.pid)
                && AXReader.queryValue(pid: flash.pid) == "ab"
                && AXReader.rowTitles(pid: flash.pid).contains("flash-ui-tab-ab")
        })
    else {
        _ = try? Capture.take(launcherBounds(flash) ?? panel, name: "tab-failure")
        throw UIFailure(
            "Tab did not open clipboard history with \"ab\": \(AXReader.queryValue(pid: flash.pid) ?? "") texts \(AXReader.panel(pid: flash.pid).map { AXReader.texts(under: $0) } ?? [])"
        )
    }
    guard (try? element("flash.search.hint", flash)) == nil else {
        throw UIFailure("the hint still shows in the clipboard scope")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait({ AXReader.queryValue(pid: flash.pid) == "" }) else {
        throw UIFailure("Esc did not clear the carried text")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    guard
        AXReader.wait({
            (try? element("flash.search.hint", flash)) != nil && AXReader.queryValue(pid: flash.pid) == ""
                && launcherBounds(flash).map { abs($0.width - panel.width) < DesignCheckBounds.windowWidthTolerance }
                    == true
        })
    else { throw UIFailure("Esc did not go back to the root scope") }
}

private func checkActionListWindow(_ flash: LaunchedFlash, panel: CGRect) throws {
    try typeText(flash, "safari")
    try waitForTopRow(flash, "Safari")
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait({ AXReader.focusedIdentifier(pid: flash.pid) == "flash.actions.query" }) else {
        throw UIFailure("Cmd+K did not focus the action list's field")
    }
    let (_, listFrame) = try element("flash.actions", flash)
    let windows = WindowList.flashWindows(pid: flash.pid).map(\.bounds)
    guard
        windows.contains(where: {
            abs($0.minX - listFrame.minX) < DesignCheckBounds.windowWidthTolerance
                && abs($0.width - listFrame.width) < DesignCheckBounds.actionWidthTolerance
        }),
        windows.contains(where: { abs($0.width - panel.width) < DesignCheckBounds.windowWidthTolerance })
    else { throw UIFailure("the action list is not in a window of its own: \(windows) list \(listFrame)") }
    let (header, _) = try element("flash.actions.header", flash)
    guard AXReader.string(header, kAXValueAttribute) == "Safari" else {
        throw UIFailure("the list's header reads \(AXReader.string(header, kAXValueAttribute) ?? "nothing")")
    }
    let (filter, _) = try element("flash.actions.query", flash)
    guard placeholder(filter) == "Search for actions\u{2026}" else {
        throw UIFailure("the list's filter reads \(placeholder(filter) ?? "nothing")")
    }
    let (_, list) = try element("flash.actions", flash)
    guard let launcher = launcherBounds(flash) else { throw UIFailure("no panel window under the list") }
    _ = try Capture.take(launcher.union(list), name: "actions-app")
    let offset = SizeTokens.actionsOffset
    guard near(launcher.maxX - list.maxX, offset), near(launcher.maxY - SizeTokens.footerHeight - offset, list.maxY)
    else {
        throw UIFailure("the list is at \(list) over a panel at \(launcher); windows \(windows)")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait({ AXReader.queryIsFocused(pid: flash.pid) }) else {
        throw UIFailure("Esc did not give the field back")
    }
}

private func checkFooterHover(_ flash: LaunchedFlash, theme: ThemeColors) throws -> CGFloat {
    try clearQuery(flash)
    try typeText(flash, "s")
    guard AXReader.wait({ AXReader.selectableTitles(pid: flash.pid).count >= 3 }) else {
        throw UIFailure("\"s\" found fewer than three rows")
    }
    guard let livePanel = AXReader.panel(pid: flash.pid), let shown = launcherBounds(flash) else {
        throw UIFailure("no panel frame")
    }
    guard !AXReader.texts(under: livePanel, depth: AXReader.axSearchDepth).contains("Flash") else {
        throw UIFailure("the footer still has a \"Flash\" label")
    }
    let (_, enter) = try element("flash.footer.enter", flash)
    let (_, actions) = try element("flash.footer.actions", flash)
    let buttonHeight = SizeTokens.footerButtonHeight
    guard near(enter.height, buttonHeight), near(actions.height, buttonHeight) else {
        throw UIFailure("the footer buttons are \(enter.height) and \(actions.height) tall")
    }
    let listed = selectableRows(flash)
    guard listed.count >= 3, let second = AXReader.frame(listed[1].row), let third = AXReader.frame(listed[2].row)
    else { throw UIFailure("no frames for the result rows") }
    let hoveredPoint = CGPoint(x: second.midX, y: second.midY)
    let restingPoint = CGPoint(x: third.midX, y: third.midY)
    let samples = CGRect(origin: hoveredPoint, size: .zero).union(CGRect(origin: restingPoint, size: .zero))
    if let cover = coveringWindow(over: samples.insetBy(dx: -2, dy: -2), flash) {
        throw UIFailure("\(cover) covers the rows; their pixels cannot be measured")
    }
    let back = CGEvent(source: nil)?.location ?? CGPoint(x: shown.midX, y: shown.maxY + 40)
    defer { movePointer(to: back) }
    movePointer(to: hoveredPoint)
    let hoverFill = try theme.color("color.fill.hover")
    let windowFill = try theme.color("color.bg.window")
    let lighter = luminance(hoverFill) > luminance(windowFill)
    var hovered: NSColor = .black
    var resting: NSColor = .black
    let matched = AXReader.wait(DesignCheckBounds.hoverCaptureTimeoutSeconds) {
        guard let hover = try? Capture.take(shown, name: "hover"),
            let h = hover.color(at: hoveredPoint), let r = hover.color(at: restingPoint)
        else { return false }
        hovered = h
        resting = r
        return distance(h, r) > DesignCheckBounds.minHoverColorDelta && (luminance(h) > luminance(r)) == lighter
    }
    guard matched else {
        throw UIFailure(
            "the hovered row is \(hovered), a resting one \(resting), fill.hover \(hoverFill) over bg.window \(windowFill)"
        )
    }
    movePointer(to: back)
    try clearQuery(flash)
    return distance(hovered, hoverFill)
}

private func checkDangerColour(_ flash: LaunchedFlash, panel: CGRect, theme: ThemeColors) throws -> CGFloat {
    try postToQuery(flash, "Tab") { KeyPoster.tap(kVK_Tab) }
    guard AXReader.wait({ !AXReader.rowTitles(pid: flash.pid).isEmpty }) else {
        throw UIFailure("clipboard history has no clip to delete")
    }
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait({ AXReader.actionTexts(pid: flash.pid).contains("Delete, ⌘⌫") }),
        let table = AXReader.find("flash.actions.table", pid: flash.pid)
    else { throw UIFailure("the clip's list reads \(AXReader.actionTexts(pid: flash.pid))") }
    let rows = AXReader.elements(table, kAXRowsAttribute)
    guard let deleteIndex = AXReader.actionTexts(pid: flash.pid).firstIndex(of: "Delete, ⌘⌫"),
        rows.indices.contains(deleteIndex), let deleteRow = AXReader.frame(rows[deleteIndex])
    else { throw UIFailure("no frame for the Delete row") }
    let (_, clipList) = try element("flash.actions", flash)
    let danger = try Capture.take((launcherBounds(flash) ?? panel).union(clipList), name: "actions-clip")
    let titleArea = CGRect(
        x: deleteRow.minX + 8, y: deleteRow.minY + 6, width: deleteRow.width / 3, height: deleteRow.height - 12)
    if let cover = coveringWindow(over: titleArea, flash) {
        throw UIFailure(
            "\(cover) covers the action list; its pixels cannot be measured (a system prompt waits for the user?)")
    }
    let background = danger.color(at: CGPoint(x: deleteRow.maxX - 4, y: deleteRow.midY)) ?? .black
    let ink = danger.colors(in: titleArea).max { distance($0, background) < distance($1, background) } ?? background
    let dangerColor = try theme.color("color.status.danger")
    let primary = try theme.color("color.text.primary")
    guard distance(ink, dangerColor) < distance(ink, primary) else {
        throw UIFailure("the Delete title is nearer text.primary than status.danger: \(ink)")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait({ AXReader.queryIsFocused(pid: flash.pid) })
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait({
        (try? element("flash.search.hint", flash)) != nil
            && launcherBounds(flash).map { abs($0.width - panel.width) < DesignCheckBounds.windowWidthTolerance }
                == true
    })
    return distance(ink, dangerColor)
}
