import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

// The launcher's fixed frame, sections, number keys and Esc chain on screen: a 25 ms bounds sampler
// with the panel's own resize probe, the per-state screenshots for review in both looks, and the
// selection contrast and search mark per look.

/// The limits these steps hold the app to, each with the reason for its value.
private enum UXLimits {
    /// The sampler's period: the resize it guards against lasted 34 ms, so a sample lands inside it.
    static let sampleSeconds = 0.025
    /// Fewer found samples than this means the sampler lost the window, never a pass.
    static let minimumSamples = 200
    /// The share of samples taken while shown that must find the window.
    static let foundShare = 0.95
    /// Samples of one state the compact run waits for, so each rect is seen more than once.
    static let samplesPerState = 4
    /// Periods each shown state is watched for before its screenshot (200 ms), so a resize that
    /// follows a state's block still lands in the sampled time.
    static let samplesPerShot = 8
    /// The selected row against an unselected one (WCAG ratio), matching `checks.json`.
    static let darkContrastFloor = 1.15
    /// A key that must do nothing: a run reaches the recording runner well inside this, as step
    /// 12's two-second wait for a positive shows.
    static let absenceSeconds = 1.0
    /// Rows with a ⌘ digit keycap.
    static let digitRows = 9
}

/// The launcher's two heights: slim search bar and responsive expanded base height.
private enum PanelHeights {
    static var search: CGFloat { SizeTokens.searchHeight }
    static var full: CGFloat { SizeTokens.expectedBaseSize.height }
}

/// Reads the launcher's bounds every 25 ms on its own thread, so a resize shorter than the steps'
/// own waits is still seen. Nil samples count against the run: a matcher that lost the window must
/// never pass by default.
private final class BoundsSampler: @unchecked Sendable {
    struct Sample {
        let label: String
        let rect: CGRect?
    }

    private let lock = NSLock()
    private var samples: [Sample] = []
    private var label = "before"
    private var isRunning = true

    init(_ flash: LaunchedFlash) {
        let thread = Thread { [weak self] in
            // On a fixed clock, not a period after each read: the window-list read itself takes
            // several milliseconds, which would stretch the interval past the defect's length.
            var tick = Date().timeIntervalSince1970
            while let self, self.lock.withLock({ self.isRunning }) {
                let rect = launcherBounds(flash)?.integral
                self.lock.withLock { self.samples.append(Sample(label: self.label, rect: rect)) }
                tick = max(tick + UXLimits.sampleSeconds, Date().timeIntervalSince1970)
                usleep(useconds_t((tick - Date().timeIntervalSince1970).clamped(to: 0...1) * 1_000_000))
            }
        }
        thread.start()
    }

    /// Names the part of the sequence the next samples belong to; "before" and "after" are the
    /// hidden ends, left out of the shown counts.
    func mark(_ name: String) { lock.withLock { label = name } }

    /// Samples taken so far.
    var total: Int { lock.withLock { samples.count } }

    /// Samples so far whose rect has `height`.
    func count(height: CGFloat) -> Int {
        lock.withLock { samples.filter { $0.rect?.height == height }.count }
    }

    func stop() -> [Sample] {
        lock.withLock {
            isRunning = false
            return samples
        }
    }
}

extension Comparable {
    fileprivate func clamped(to range: ClosedRange<Self>) -> Self { min(max(self, range.lowerBound), range.upperBound) }
}

// MARK: settings and waits

/// config.toml with its `[ui]` table replaced by `values`, the rest byte for byte.
private func withUI(_ text: String, _ values: [String]) -> String {
    var kept: [Substring] = []
    var isInUI = false
    for line in text.split(separator: "\n", omittingEmptySubsequences: false) {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        if trimmed.hasPrefix("[") { isInUI = trimmed == "[ui]" }
        if !isInUI { kept.append(line) }
    }
    var out = kept.joined(separator: "\n")
    if !out.hasSuffix("\n") { out += "\n" }
    return values.isEmpty ? out : out + "[ui]\n" + values.joined(separator: "\n") + "\n"
}

/// Sets `[ui]` by a hand edit of config.toml, the way the suite sets every setting, and waits for
/// the app's line that it applied them.
private func setUI(_ flash: LaunchedFlash, appearance: String, mode: String, original: String) throws {
    let before = flash.timing.lines(prefix: "ui ").count
    var values = ["appearance = \"\(appearance)\""]
    if mode != "expanded" { values.append("window_mode = \"\(mode)\"") }
    try flash.writeConfig(withUI(original, values))
    let want = "ui window_mode=\(mode) appearance=\(appearance)"
    guard
        AXReader.wait(
            5,
            {
                flash.timing.lines(prefix: "ui ").dropFirst(before).contains {
                    $0 == want || $0.hasPrefix(want + " ")
                }
            })
    else {
        throw UIFailure(
            "the app did not apply [ui] \(mode)/\(appearance): \(flash.timing.lines(prefix: "ui ").suffix(2))")
    }
}

/// Puts config.toml back to `original` and waits for the app to apply its `[ui]`.
private func restoreConfig(_ flash: LaunchedFlash, _ original: String) {
    let before = flash.timing.lines(prefix: "ui ").count
    try? flash.writeConfig(original)
    _ = AXReader.wait(5) { flash.timing.lines(prefix: "ui ").count > before }
}

/// The distinct rects of `samples` in the order they first appeared, with that sample's label.
private func distinctRects(_ samples: [BoundsSampler.Sample]) -> [(CGRect, String)] {
    var out: [(CGRect, String)] = []
    for sample in samples {
        guard let rect = sample.rect, out.last?.0 != rect else { continue }
        out.append((rect, sample.label))
    }
    return out
}

private func blocks(_ flash: LaunchedFlash, kind: String) -> Int {
    flash.timing.lines(prefix: "rows ").filter { $0.hasSuffix(" block=\(kind)") }.count
}

private func fieldPlaceholder(_ flash: LaunchedFlash) -> String? {
    AXReader.panel(pid: flash.pid).flatMap { AXReader.find("flash.query", under: $0) }
        .flatMap { AXReader.string($0, kAXDescriptionAttribute) }
}

/// Posts Esc and waits for `outcome`; `failure` names what did not happen.
private func escape(_ flash: LaunchedFlash, until outcome: @escaping () -> Bool, _ failure: String) throws {
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait(outcome) else { throw UIFailure(failure) }
}

private func isAtRoot(_ flash: LaunchedFlash) -> Bool { (try? element("flash.search.hint", flash)) != nil }

/// The title of the row the table has selected, if any.
private func selectedTitle(_ flash: LaunchedFlash) -> String? {
    guard let line = AXReader.selectedRows(pid: flash.pid).first else { return nil }
    let titles = AXReader.rowTitles(pid: flash.pid)
    return titles.indices.contains(line) ? titles[line] : nil
}

/// Presses Down `count` times and waits until the selection reaches the row that many below the
/// first selectable one.
private func moveDown(_ flash: LaunchedFlash, _ count: Int) throws {
    let titles = AXReader.selectableTitles(pid: flash.pid)
    guard titles.count > count else { throw UIFailure("fewer than \(count + 1) rows: \(titles.count)") }
    for _ in 0..<count { try postToQuery(flash, "Down") { KeyPoster.down() } }
    guard AXReader.wait({ selectedTitle(flash) == titles[count] }) else {
        throw UIFailure("\(count) Downs did not reach \(titles[count]): \(selectedTitle(flash) ?? "nothing")")
    }
}

// MARK: the never-resize step

/// The screenshot of one state for review, once the sampler has watched the state for
/// `samplesPerShot` periods; refused when another window lies over Flash.
private func stateShot(_ flash: LaunchedFlash, _ sampler: BoundsSampler, _ name: String, look: String) throws {
    let start = sampler.total
    _ = AXReader.wait { sampler.total >= start + UXLimits.samplesPerShot }
    guard let bounds = launcherBounds(flash) else { return }
    let area = AXReader.find("flash.actions", pid: flash.pid).flatMap(AXReader.frame).map(bounds.union) ?? bounds
    if let cover = coveringWindow(over: area, flash) {
        throw UIFailure("\(cover) lies over the launcher in the \(name) screenshot")
    }
    _ = try? Capture.take(area, name: "state-\(name)-\(look)")
}

/// Show, then "agents" one key at a time, each waiting for its last block (root file rows start
/// at three characters, so the shorter prefixes end with their first block).
private func showAndType(_ flash: LaunchedFlash, _ sampler: BoundsSampler, look: String) throws {
    sampler.mark("show-\(look)")
    let shows = flash.timing.lines(prefix: "show ").count
    _ = try showPanel(flash)
    guard flash.timing.waitForLine("show ", after: shows, seconds: 2) != nil else {
        throw UIFailure("the show drew no frame")
    }
    try stateShot(flash, sampler, "open", look: look)
    sampler.mark("type-\(look)")
    var typed = ""
    for character in "agents" {
        typed.append(character)
        let kind = typed.count >= 3 ? "files" : "fast"
        let before = blocks(flash, kind: kind)
        try typeText(flash, String(character))
        let want = typed
        guard AXReader.wait(3, { AXReader.queryValue(pid: flash.pid) == want && blocks(flash, kind: kind) > before })
        else { throw UIFailure("no \(kind) block for \"\(want)\" within 3 s") }
        try stateShot(flash, sampler, "typed-\(typed)", look: look)
    }
}

/// Backspace to empty, "agents" again with no wait between keys, and Backspace to empty.
private func retype(_ flash: LaunchedFlash, _ sampler: BoundsSampler, look: String) throws {
    sampler.mark("retype-\(look)")
    for _ in 0..<6 { try postToQuery(flash, "Backspace") { KeyPoster.backspace() } }
    _ = AXReader.wait { AXReader.queryValue(pid: flash.pid) == "" }
    let before = blocks(flash, kind: "files")
    try typeText(flash, "agents")
    guard AXReader.wait(3, { AXReader.queryValue(pid: flash.pid) == "agents" && blocks(flash, kind: "files") > before })
    else { throw UIFailure("the fast retype of \"agents\" got no files block") }
    for _ in 0..<6 { try postToQuery(flash, "Backspace") { KeyPoster.backspace() } }
    _ = AXReader.wait { AXReader.queryValue(pid: flash.pid) == "" }
}

/// A few-result and a zero-result query, Esc, then a long list scrolled to its twelfth row.
private func fewZeroAndScroll(_ flash: LaunchedFlash, _ sampler: BoundsSampler, look: String) throws {
    sampler.mark("few-zero-\(look)")
    try typeText(flash, "safari")
    try waitForTopRow(flash, "Safari")
    try stateShot(flash, sampler, "few", look: look)
    try clearQuery(flash)
    try typeText(flash, "xqzvjk")
    try waitForTopRow(flash, "Search Files")
    try stateShot(flash, sampler, "zero", look: look)
    try escape(
        flash, until: { AXReader.queryValue(pid: flash.pid) == "" && AXReader.panel(pid: flash.pid) != nil },
        "the first Esc did not clear the text and keep the panel")
    sampler.mark("scroll-\(look)")
    try typeText(flash, "s")
    guard AXReader.wait({ AXReader.selectableTitles(pid: flash.pid).count >= 12 }) else {
        throw UIFailure("\"s\" found fewer than 12 rows: \(AXReader.selectableTitles(pid: flash.pid).count)")
    }
    try moveDown(flash, 11)
    try stateShot(flash, sampler, "scroll", look: look)
    try escape(flash, until: { AXReader.queryValue(pid: flash.pid) == "" }, "Esc did not clear \"s\"")
}

/// Tab on the empty field to the clipboard scope, ⌘K on its clip, and Esc back to root.
private func clipboardScope(_ flash: LaunchedFlash, _ sampler: BoundsSampler, look: String) throws {
    sampler.mark("clipboard-\(look)")
    try postToQuery(flash, "Tab") { KeyPoster.tap(kVK_Tab) }
    guard
        AXReader.wait({
            AXReader.showsHeader("Clipboard History", pid: flash.pid)
                && !AXReader.rowTitles(pid: flash.pid).isEmpty
        })
    else { throw UIFailure("Tab did not open the clipboard scope with its clip") }
    try stateShot(flash, sampler, "clipboard-scope", look: look)
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait({ !AXReader.actionTexts(pid: flash.pid).isEmpty }) else { throw UIFailure("⌘K on a clip") }
    try stateShot(flash, sampler, "command-k-clip", look: look)
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait { AXReader.queryIsFocused(pid: flash.pid) }
    try escape(flash, until: { isAtRoot(flash) }, "Esc did not leave the clipboard scope")
}

/// How long the main instance's index may take to list the tree's plan files: its first scan starts
/// five seconds after the launch settles and reads the 2 000 entries in well under one.
private let filesFoundSeconds = 10.0

/// The zero-result query again, Enter on Search Files (the files scope opens with the text), Esc
/// clears and Esc goes back to root.
private func fallbackToFiles(_ flash: LaunchedFlash, _ sampler: BoundsSampler, look: String) throws {
    sampler.mark("fallback-\(look)")
    try typeText(flash, "xqzvjk")
    try waitForTopRow(flash, "Search Files")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard
        AXReader.wait({ AXReader.queryValue(pid: flash.pid) == "xqzvjk" && fieldPlaceholder(flash) == "Search files" })
    else { throw UIFailure("Enter on Search Files did not open the files scope with the text") }
    try stateShot(flash, sampler, "files-scope-query", look: look)
    try escape(
        flash, until: { AXReader.queryValue(pid: flash.pid) == "" && AXReader.panel(pid: flash.pid) != nil },
        "Esc in the files scope did not clear the text")
    try stateShot(flash, sampler, "files-scope-empty", look: look)
    // The scope with results: its rows under the "Files" header line, which scrolls with them.
    try typeText(flash, "plan")
    guard
        AXReader.wait(
            filesFoundSeconds,
            {
                AXReader.topRowTitle(pid: flash.pid)?.hasPrefix("plan-") == true
                    && AXReader.rowTexts(pid: flash.pid).first == "Files"
            })
    else {
        throw UIFailure("the files scope lists no plan file under its header: \(AXReader.rowTexts(pid: flash.pid))")
    }
    try stateShot(flash, sampler, "files-scope-results", look: look)
    try escape(
        flash, until: { AXReader.queryValue(pid: flash.pid) == "" && AXReader.panel(pid: flash.pid) != nil },
        "Esc in the files scope did not clear \"plan\"")
    try escape(flash, until: { isAtRoot(flash) }, "the second Esc did not leave the files scope")
}

/// ⌘K on a few-result query, a filter key, close; then Esc clears and Esc hides.
private func actionsAndHide(_ flash: LaunchedFlash, _ sampler: BoundsSampler, look: String) throws {
    sampler.mark("actions-\(look)")
    try typeText(flash, "safari")
    try waitForTopRow(flash, "Safari")
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait({ AXReader.focusedIdentifier(pid: flash.pid) == "flash.actions.query" }) else {
        throw UIFailure("Cmd+K did not focus the action list's field")
    }
    try stateShot(flash, sampler, "command-k-app", look: look)
    let unfiltered = AXReader.actionTexts(pid: flash.pid)
    try postToFlashField(flash, "text") { try KeyPoster.text("o") }
    guard AXReader.wait({ AXReader.actionTexts(pid: flash.pid) != unfiltered }) else {
        throw UIFailure("the ⌘K filter did not change the list: \(unfiltered)")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait({ AXReader.queryIsFocused(pid: flash.pid) }) else { throw UIFailure("Esc did not close ⌘K") }
    sampler.mark("hide-\(look)")
    try escape(
        flash, until: { AXReader.queryValue(pid: flash.pid) == "" && AXReader.panel(pid: flash.pid) != nil },
        "Esc after ⌘K did not clear the text")
    try escape(flash, until: { AXReader.panel(pid: flash.pid) == nil }, "the last Esc did not hide")
    sampler.mark("after")
}

/// One look's expanded run: base launcher flows keep one exact frame with zero resizes, while
/// Clipboard Studio expands to the studio preset and returns to the base frame on Esc.
private func expandedRun(_ flash: LaunchedFlash, look: String, original: String) throws -> String {
    try setUI(flash, appearance: look, mode: "expanded", original: original)
    let resizesBefore = flash.timing.lines(prefix: "resize ").count
    let sampler = BoundsSampler(flash)
    do {
        for part in [showAndType, retype, fewZeroAndScroll, fallbackToFiles, actionsAndHide] {
            try part(flash, sampler, look)
        }
    } catch {
        _ = sampler.stop()
        throw error
    }
    let shown = sampler.stop().filter { $0.label != "before" && $0.label != "after" }
    let resizes = Array(flash.timing.lines(prefix: "resize ").dropFirst(resizesBefore))
    let found = shown.compactMap(\.rect)
    let rects = distinctRects(shown)
    let line = "\(look): samples=\(shown.count) found=\(found.count) rects=\(rects.count) resizes=\(resizes.count)"
    guard resizes.isEmpty else { throw UIFailure("the panel resized while shown: \(resizes) \(line)") }
    guard found.count >= UXLimits.minimumSamples, Double(found.count) >= UXLimits.foundShare * Double(shown.count)
    else { throw UIFailure("the sampler lost the window: \(line)") }
    guard Set(found.map { "\($0)" }).count == 1, let rect = found.first, rect.height == PanelHeights.full else {
        throw UIFailure("more than one frame: \(rects.map { "\($0.0) first at \($0.1)" }) \(line)")
    }
    // Verify Clipboard Studio expands cleanly and restores the base frame on Esc.
    let studioSampler = BoundsSampler(flash)
    do {
        _ = try showPanel(flash)
        try clipboardScope(flash, studioSampler, look: look)
        try escape(flash, until: { AXReader.panel(pid: flash.pid) == nil }, "Esc did not hide after clipboard")
    } catch {
        _ = studioSampler.stop()
        throw error
    }
    _ = studioSampler.stop()
    return line
}

/// The Fallbacks settings page in the current look, for review.
private func settingsShot(_ flash: LaunchedFlash, look: String) throws {
    let window = try openSettings(flash)
    try showSettingsPage("fallbacks", in: window)
    if let frame = AXReader.frame(window) {
        // The window comes to the front with its activation, a moment after AX lists its page.
        guard AXReader.wait({ coveringWindow(over: frame, flash) == nil }) else {
            throw UIFailure("\(coveringWindow(over: frame, flash) ?? "a window") lies over the settings window")
        }
        _ = try? Capture.take(frame, name: "state-settings-fallbacks-\(look)")
    }
    // Cmd+W goes only to Flash in front; the window's activation can trail its page.
    guard AXReader.wait({ AXReader.frontmostPID() == flash.pid }) else {
        throw UIFailure("Flash did not come to the front with its settings window (front: \(frontBundle()))")
    }
    try closeSettings(flash)
}

/// One compact show: 66 at show and, when `grows`, H once a query needs the list, never back; one
/// resize line per grow. Returns "<heights>/<resize lines>".
private func compactShow(_ flash: LaunchedFlash, grows: Bool) throws -> String {
    let resizesBefore = flash.timing.lines(prefix: "resize ").count
    let sampler = BoundsSampler(flash)
    sampler.mark("compact")
    _ = try showPanel(flash)
    _ = AXReader.wait { sampler.count(height: PanelHeights.search) >= UXLimits.samplesPerState }
    if grows {
        try typeText(flash, "safari")
        try waitForTopRow(flash, "Safari")
        _ = AXReader.wait { sampler.count(height: PanelHeights.full) >= UXLimits.samplesPerState }
        let seen = sampler.count(height: PanelHeights.full)
        try escape(flash, until: { AXReader.queryValue(pid: flash.pid) == "" }, "Esc did not clear the text")
        _ = AXReader.wait { sampler.count(height: PanelHeights.full) >= seen + UXLimits.samplesPerState }
    } else if let bounds = launcherBounds(flash) {
        if let cover = coveringWindow(over: bounds, flash) {
            throw UIFailure("\(cover) lies over the compact launcher in its screenshot")
        }
        _ = try? Capture.take(bounds, name: "state-open-compact")
    }
    try escape(flash, until: { AXReader.panel(pid: flash.pid) == nil }, "Esc did not hide")
    sampler.mark("after")
    let heights = distinctRects(sampler.stop().filter { $0.label == "compact" }).map { $0.0.height }
    let resizes = flash.timing.lines(prefix: "resize ").dropFirst(resizesBefore).count
    let want = grows ? [PanelHeights.search, PanelHeights.full] : [PanelHeights.search]
    guard heights == want, resizes == (grows ? 1 : 0) else {
        throw UIFailure("compact (\(grows ? "grows" : "stays")): heights \(heights), resize lines \(resizes)")
    }
    return "\(heights.map { String(Int($0)) }.joined(separator: ">"))/\(resizes)"
}

/// The window keeps one frame from show to hide in expanded mode, by a 25 ms sampler and the
/// panel's own resize probe, once per appearance, which also takes the per-state review
/// screenshots; then compact mode grows once per show that needs it.
func launcherKeepsOneFrame(_ flash: LaunchedFlash) throws -> String {
    let original = try String(contentsOf: flash.config, encoding: .utf8)
    defer { restoreConfig(flash, original) }
    // Clipboard history needs a clip for the ⌘K-on-a-clip state; the suite restores the user's
    // clipboard when it ends.
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString("flash-ui-frame-clip", forType: .string)
    var report: [String] = []
    report.append(try expandedRun(flash, look: "dark", original: original))
    try settingsShot(flash, look: "dark")
    try setUI(flash, appearance: "dark", mode: "compact", original: original)
    let compact = try [true, false].map { try compactShow(flash, grows: $0) }
    report.append("compact=\(compact.joined(separator: ","))")
    return " " + report.joined(separator: "; ")
}

// MARK: sections, keycaps, the ⌘K clamp, contrast and the mark

/// The per-channel median of `colors`: the fill a row or plate is painted with, whatever text or
/// icon pixels lie over part of it.
private func median(_ colors: [NSColor]) -> NSColor? {
    guard !colors.isEmpty else { return nil }
    func mid(_ values: [CGFloat]) -> CGFloat { values.sorted()[values.count / 2] }
    return NSColor(
        srgbRed: mid(colors.map(\.redComponent)), green: mid(colors.map(\.greenComponent)),
        blue: mid(colors.map(\.blueComponent)), alpha: 1)
}

/// WCAG relative luminance of an sRGB colour.
func luminance(_ c: NSColor) -> CGFloat {
    func linear(_ v: CGFloat) -> CGFloat { v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4) }
    return 0.2126 * linear(c.redComponent) + 0.7152 * linear(c.greenComponent) + 0.0722 * linear(c.blueComponent)
}

private func contrast(_ a: NSColor, _ b: NSColor) -> CGFloat {
    let (x, y) = (luminance(a), luminance(b))
    return (max(x, y) + 0.05) / (min(x, y) + 0.05)
}

/// The rows of the results table that are rows, not headers, as (row, title, kind) elements; a
/// row whose view is not built (scrolled out) is left out.
func selectableRows(_ flash: LaunchedFlash) -> [(row: AXUIElement, title: AXUIElement, kind: AXUIElement?)] {
    guard let panel = AXReader.panel(pid: flash.pid), let table = AXReader.find("flash.results", under: panel) else {
        return []
    }
    return AXReader.elements(table, kAXRowsAttribute).compactMap { row in
        guard let title = AXReader.find("flash.row.title", under: row, depth: 4) else { return nil }
        return (row, title, AXReader.find("flash.row.kind", under: row, depth: 4))
    }
}

/// Results, then Files, then `Use "…" with…` with the fallback rows last.
private func checkSections(_ flash: LaunchedFlash) throws -> String {
    try typeText(flash, "note")
    let useHeader = "Use \u{201C}note\u{201D} with\u{2026}"
    let headers = ["Results", "Files", useHeader]
    guard AXReader.wait(5, { Set(headers).isSubset(of: AXReader.rowTexts(pid: flash.pid)) }) else {
        throw UIFailure("\"note\" does not show \(headers): \(AXReader.rowTexts(pid: flash.pid))")
    }
    let texts = AXReader.rowTexts(pid: flash.pid)
    let places = headers.compactMap { texts.firstIndex(of: $0) }
    guard places == places.sorted(), let use = places.last, texts[(use + 1)...].contains("Search Files"),
        !texts[(use + 1)...].contains(where: { ["Results", "Files", "Pinned"].contains($0) })
    else { throw UIFailure("the sections are out of order: \(texts)") }
    try clearQuery(flash)
    return "sections=ok"
}

/// Digits on the first nine rows, none on the tenth, and the kind labels lined up on both.
private func checkKeycaps(_ flash: LaunchedFlash) throws -> String {
    try typeText(flash, "s")
    guard AXReader.wait(3, { AXReader.selectableTitles(pid: flash.pid).count > UXLimits.digitRows }) else {
        throw UIFailure("\"s\" found fewer than ten rows")
    }
    let first = selectableRows(flash)
    for (index, entry) in first.prefix(UXLimits.digitRows).enumerated() {
        let title = AXReader.string(entry.title, kAXValueAttribute) ?? ""
        let label = AXReader.string(entry.title, kAXDescriptionAttribute) ?? ""
        let expected = "\(title), Command \(index + 1)"
        let kindText = entry.kind.flatMap { AXReader.string($0, kAXValueAttribute) } ?? ""
        let withAccessory = kindText.isEmpty ? expected : "\(expected), \(kindText)"
        guard label == expected || label == withAccessory else {
            throw UIFailure("row \(index + 1) reads \"\(label)\", not \"\(expected)\"")
        }
    }
    guard let kindOne = first.first?.kind.flatMap(AXReader.frame) else { throw UIFailure("row 1 has no kind label") }
    try moveDown(flash, UXLimits.digitRows)
    guard let line = AXReader.selectedRows(pid: flash.pid).first,
        let table = AXReader.panel(pid: flash.pid).flatMap({ AXReader.find("flash.results", under: $0) }),
        AXReader.elements(table, kAXRowsAttribute).indices.contains(line)
    else { throw UIFailure("no selected row after nine Downs") }
    let tenth = AXReader.elements(table, kAXRowsAttribute)[line]
    guard let title = AXReader.find("flash.row.title", under: tenth, depth: 4),
        let kindElement = AXReader.find("flash.row.kind", under: tenth, depth: 4),
        let kind = AXReader.frame(kindElement)
    else { throw UIFailure("row 10 has no title or kind label") }
    let label = AXReader.string(title, kAXDescriptionAttribute) ?? ""
    let tenthTitle = AXReader.string(title, kAXValueAttribute) ?? ""
    let tenthKind = AXReader.string(kindElement, kAXValueAttribute) ?? ""
    let tenthWithAccessory = tenthKind.isEmpty ? tenthTitle : "\(tenthTitle), \(tenthKind)"
    guard label == tenthTitle || label == tenthWithAccessory else {
        throw UIFailure("row 10 has a keycap: \(label)")
    }
    guard abs(kindOne.maxX - kind.maxX) < 1 else {
        throw UIFailure("the kind labels end at \(kindOne.maxX) on row 1 and \(kind.maxX) on row 10")
    }
    try escape(flash, until: { AXReader.queryValue(pid: flash.pid) == "" }, "Esc did not clear \"s\"")
    return "keycaps=1-9 kind_x=\(Int(kindOne.maxX))"
}

/// ⌘K on the row titled `select` of `query` ("" for the empty window; nil keeps the top row): its
/// bottom the actions offset above the footer, its top never higher than that offset below the
/// search row's divider, eight items before it scrolls, and its first item the footer's Enter
/// words.
private func checkActionsClamp(_ flash: LaunchedFlash, query: String, top: String, select: String? = nil)
    throws -> String
{
    if !query.isEmpty {
        try typeText(flash, query)
        try waitForTopRow(flash, top)
    }
    if let select {
        try selectRow(flash, titled: select)
    }
    guard let enter = try? element("flash.footer.enter", flash).0,
        let words = AXReader.string(enter, kAXDescriptionAttribute)?.components(separatedBy: ", ").first,
        !words.isEmpty
    else { throw UIFailure("the footer has no Enter words") }
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait({ !AXReader.actionTexts(pid: flash.pid).isEmpty }) else {
        throw UIFailure("Cmd+K shows nothing")
    }
    let items = AXReader.actionTexts(pid: flash.pid)
    let (_, list) = try element("flash.actions", flash)
    guard let launcher = launcherBounds(flash) else { throw UIFailure("no launcher under ⌘K") }
    let want = SizeTokens.actionsChrome + CGFloat(min(items.count, SizeTokens.actionsShown)) * SizeTokens.actionItem
    // Window-list points, y down: the room between the divider and the footer, an offset in from each.
    let ceiling = launcher.minY + SizeTokens.searchHeight + SizeTokens.dividerWidth + SizeTokens.actionsOffset
    let floor = launcher.maxY - SizeTokens.footerHeight - SizeTokens.actionsOffset
    guard list.minX >= launcher.minX, list.maxX <= launcher.maxX, list.minY >= ceiling - 1, abs(list.maxY - floor) < 2,
        abs(list.height - want) < 2
    else { throw UIFailure("⌘K with \(items.count) items is \(list) in a launcher at \(launcher); want \(want) tall") }
    guard items.first?.components(separatedBy: ", ").first == words else {
        throw UIFailure("the first ⌘K item is \(items.first ?? "") but the footer says \(words)")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait { AXReader.queryIsFocused(pid: flash.pid) }
    if !query.isEmpty {
        let homesBefore = flash.timing.lines(prefix: "home ").count
        try clearQuery(flash)
        _ = AXReader.wait(2) {
            AXReader.queryValue(pid: flash.pid) == "" && flash.timing.lines(prefix: "home ").count > homesBefore
        }
    }
    return "cmdk_\(query.isEmpty ? "home" : query)=\(items.count)/\(Int(list.height))"
}

/// Moves the selection down to the row titled `title` (at most one press per row).
private func selectRow(_ flash: LaunchedFlash, titled title: String) throws {
    let titles = AXReader.rowTitles(pid: flash.pid)
    guard let target = titles.firstIndex(of: title) else {
        throw UIFailure("no row titled \(title): \(titles)")
    }
    for _ in 0..<titles.count where AXReader.selectedRows(pid: flash.pid) != [target] {
        try postToQuery(flash, "Down") { KeyPoster.down() }
        _ = AXReader.wait(0.5) { AXReader.selectedRows(pid: flash.pid).first.map { $0 >= target } ?? false }
    }
    guard AXReader.selectedRows(pid: flash.pid) == [target] else {
        throw UIFailure("Down did not reach \(title): selected \(AXReader.selectedRows(pid: flash.pid))")
    }
}

/// A capture of the launcher with the pointer off it, once no row shows the hover fill (rows 2
/// and 3, both unselected, read alike).
private func unhoveredShot(_ flash: LaunchedFlash, look: String) throws -> (Capture, [CGRect]) {
    guard let launcher = launcherBounds(flash) else { throw UIFailure("no launcher") }
    let rows = selectableRows(flash).prefix(3).compactMap { AXReader.frame($0.row) }
    guard rows.count == 3 else { throw UIFailure("fewer than 3 row frames") }
    if let cover = coveringWindow(over: rows[0].union(rows[1]), flash) { throw UIFailure("\(cover) covers the rows") }
    let back = CGEvent(source: nil)?.location ?? .zero
    defer { movePointer(to: back) }
    movePointer(to: CGPoint(x: launcher.midX, y: launcher.maxY + 60))
    var shot: Capture?
    var lastDelta: CGFloat = .nan
    // The Midnight Sapphire top sheen fades down across the first few rows, so adjacent resting
    // rows differ slightly in the blue channel (~0.01–0.02) even with no hover fill.
    let isUnhovered = AXReader.wait {
        shot = try? Capture.take(launcher, name: "selection-\(look)")
        guard let shot, let two = rowFill(shot, rows[1]), let three = rowFill(shot, rows[2]) else { return false }
        lastDelta = distance(two, three)
        return lastDelta < 0.035
    }
    guard isUnhovered, let shot else {
        throw UIFailure("a row kept the hover fill after the pointer left (delta=\(String(format: "%.3f", lastDelta)))")
    }
    return (shot, rows)
}

/// A band across the row's middle fifth, between the title and the kind label: the fill shows
/// there, and the median drops any letters of a long title.
private func rowFill(_ shot: Capture, _ row: CGRect) -> NSColor? {
    median(shot.colors(in: CGRect(x: row.minX + row.width * 0.4, y: row.midY - 1, width: row.width * 0.2, height: 2)))
}

/// In `look`: the selected row against an unselected one (a miss is returned, so both looks are
/// measured in one run), and the mark's plate in the look's own colour.
private func checkLook(
    _ flash: LaunchedFlash, look: String, original: String
) throws -> (line: String, miss: String?, plate: NSColor) {
    try setUI(flash, appearance: look, mode: "expanded", original: original)
    _ = try showPanel(flash)
    try typeText(flash, "s")
    guard AXReader.wait(3, { selectableRows(flash).count >= 3 }) else {
        throw UIFailure("\"s\" found fewer than 3 rows")
    }
    let (shot, rows) = try unhoveredShot(flash, look: look)
    guard let selected = rowFill(shot, rows[0]), let resting = rowFill(shot, rows[1]) else {
        throw UIFailure("no row pixels")
    }
    let ratio = contrast(selected, resting)
    let floor = UXLimits.darkContrastFloor
    let text = String(format: "%.2f", ratio)
    let miss = ratio < floor ? "\(look): the selected row is \(text):1 against an unselected one, under \(floor)" : nil
    let (_, mark) = try element("flash.search.mark", flash)
    // A quarter in from the mark's left edge: the mark is a translucent glyph with no plate, so
    // this point is the smoked glass behind it, which must stay dark whatever the appearance.
    let probe = CGRect(x: mark.minX + mark.width / 4 - 1, y: mark.midY - 1, width: 2, height: 2)
    guard let plate = median(shot.colors(in: probe)) else { throw UIFailure("no mark pixels") }
    try hidePanel(flash)
    return ("\(look)_ratio=\(text)", miss, plate)
}

/// The sections, keycaps, kind labels, the ⌘K window's clamp, selection contrast, and verification
/// that Flash stays locked to Obsidian Dark even if `appearance = "light"` is written to config.
func measureLauncherUX(_ flash: LaunchedFlash) throws -> String {
    _ = try showPanel(flash)
    var out = [try checkSections(flash), try checkKeycaps(flash)]
    out.append(try checkActionsClamp(flash, query: "safari", top: "Safari"))
    out.append(try checkActionsClamp(flash, query: "", top: ""))
    // The pinned app's list has eight entries: the most the window shows before it scrolls.
    out.append(try checkActionsClamp(flash, query: "", top: "", select: "Safari"))
    try hidePanel(flash)
    let original = try String(contentsOf: flash.config, encoding: .utf8)
    defer { restoreConfig(flash, original) }
    var misses: [String] = []
    var plates: [String: NSColor] = [:]
    for look in ["dark", "light"] {
        let (line, miss, plate) = try checkLook(flash, look: look, original: original)
        out.append(line)
        plates[look] = plate
        if let miss { misses.append(miss) }
    }
    if let darkPlate = plates["dark"], let lightPlate = plates["light"] {
        let plateDelta = distance(darkPlate, lightPlate)
        if plateDelta >= 0.05 || luminance(lightPlate) >= 0.25 {
            misses.append(
                "single Obsidian Dark theme did not hold under appearance=light: dark=\(darkPlate) light=\(lightPlate) delta=\(String(format: "%.3f", plateDelta))"
            )
        }
    }
    guard misses.isEmpty else {
        throw UIFailure(misses.joined(separator: "; ") + " (" + out.joined(separator: " ") + ")")
    }
    return out.joined(separator: " ")
}

// MARK: keys

/// "xqzvjk" has no match; Enter on its Search Files row opens the files scope with the text.
func fallbackOpensFilesWithText(_ flash: LaunchedFlash) throws -> String {
    _ = try showPanel(flash)
    try typeText(flash, "xqzvjk")
    try waitForTopRow(flash, "Search Files")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard
        AXReader.wait({
            AXReader.panel(pid: flash.pid) != nil && AXReader.queryValue(pid: flash.pid) == "xqzvjk"
                && fieldPlaceholder(flash) == "Search files"
        })
    else {
        throw UIFailure(
            "Enter on Search Files did not open the files scope with the text: field \(AXReader.queryValue(pid: flash.pid) ?? "-")"
        )
    }
    try escape(flash, until: { AXReader.queryValue(pid: flash.pid) == "" }, "Esc did not clear the files scope")
    try escape(flash, until: { isAtRoot(flash) }, "Esc did not leave the files scope")
    try hidePanel(flash)
    return ""
}

/// ⌘2 opens the second row (a system command, so the recording runner takes it), and ⌘2 with ⌘K
/// open opens nothing.
func commandDigitOpensRow(_ flash: LaunchedFlash) throws -> String {
    guard flash.ready["runner"] == "record" else {
        throw UIFailure("Flash does not record system commands (runner=\(flash.ready["runner"] ?? "none")); refusing")
    }
    let names = [
        "Sleep": "sleep", "Sleep Displays": "sleep_displays", "Lock Screen": "lock",
        "Start Screen Saver": "screen_saver",
    ]
    _ = try showPanel(flash)
    try typeText(flash, "sleep")
    guard AXReader.wait(3, { AXReader.selectableTitles(pid: flash.pid).count >= 2 }) else {
        throw UIFailure("\"sleep\" has no second row")
    }
    let titles = AXReader.selectableTitles(pid: flash.pid)
    guard let name = names[titles[1]] else {
        throw UIFailure("row 2 of \"sleep\" is not a recorded system command: \(titles.prefix(3))")
    }
    let seen = flash.timing.count(exactly: "system \(name)")
    let runs = flash.timing.lines(prefix: "system ").count
    try postToQuery(flash, "Cmd+2") { KeyPoster.command(kVK_ANSI_2) }
    guard flash.timing.waitForExactLine("system \(name)", after: seen, seconds: 2) else {
        throw UIFailure("⌘2 did not run row 2 (\(titles[1])) within 2 s")
    }
    guard flash.timing.lines(prefix: "system ").count == runs + 1 else { throw UIFailure("⌘2 ran more than row 2") }
    _ = AXReader.wait { AXReader.panel(pid: flash.pid) == nil }

    _ = try showPanel(flash)
    try typeText(flash, "sleep")
    _ = AXReader.wait(3) { AXReader.selectableTitles(pid: flash.pid).count >= 2 }
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait({ AXReader.focusedIdentifier(pid: flash.pid) == "flash.actions.query" }) else {
        throw UIFailure("Cmd+K did not open")
    }
    let before = flash.timing.lines(prefix: "system ").count
    try postToFlashField(flash, "Cmd+2") { KeyPoster.command(kVK_ANSI_2) }
    let didRun = AXReader.wait(UXLimits.absenceSeconds) { flash.timing.lines(prefix: "system ").count > before }
    guard !didRun, AXReader.panel(pid: flash.pid) != nil,
        AXReader.focusedIdentifier(pid: flash.pid) == "flash.actions.query"
    else { throw UIFailure("⌘2 with ⌘K open did something: \(flash.timing.lines(prefix: "system ").suffix(1))") }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait { AXReader.queryIsFocused(pid: flash.pid) }
    try hidePanel(flash)
    return "row2=\(name)"
}

/// Esc clears typed text before anything else: at root, then in the clipboard scope with carried
/// text, where the next Esc leaves the scope and the one after hides.
func escClearsBeforeHiding(_ flash: LaunchedFlash) throws -> String {
    _ = try showPanel(flash)
    try typeText(flash, "safari")
    try waitForTopRow(flash, "Safari")
    try escape(
        flash, until: { AXReader.queryValue(pid: flash.pid) == "" && AXReader.panel(pid: flash.pid) != nil },
        "Esc with text did not clear it and keep the panel")
    try typeText(flash, "ab")
    try postToQuery(flash, "Tab") { KeyPoster.tap(kVK_Tab) }
    guard AXReader.wait({ !isAtRoot(flash) && AXReader.queryValue(pid: flash.pid) == "ab" }) else {
        throw UIFailure("Tab did not carry \"ab\" into the clipboard scope")
    }
    try escape(
        flash,
        until: {
            AXReader.queryValue(pid: flash.pid) == "" && !isAtRoot(flash) && AXReader.panel(pid: flash.pid) != nil
        },
        "Esc in the scope did not clear the carried text first")
    try escape(
        flash, until: { isAtRoot(flash) && AXReader.panel(pid: flash.pid) != nil },
        "the second Esc did not go back to root")
    try escape(flash, until: { AXReader.panel(pid: flash.pid) == nil }, "the last Esc did not hide")
    return ""
}
