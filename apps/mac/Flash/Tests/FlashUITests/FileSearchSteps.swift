import AppKit
import ApplicationServices
import Carbon.HIToolbox
import CoreGraphics
import Foundation
import Synchronization

/// Maximum number of file rows shown in the root scope.
private let rootFileRowLimit = 5
/// First-scan delay in the app (5 s) plus 2 s margin for no-scan assertions.
private let firstScanDelayS: Double = 5
private let noScanMarginS: Double = 2
private let noScanWindowS = firstScanDelayS + noScanMarginS

private let allFileStepNames = [
    "search_files_row_enters_the_scope",
    "first_scan_progress_and_ready",
    "files_scope_finds_by_fuzzy_name",
    "root_shows_files_from_three_chars",
    "enter_opens_a_folder_in_finder",
    "cmd_enter_reveals_in_finder",
    "quick_look_opens_follows_and_closes",
    "command_k_lists_file_actions_and_copies_path",
    "share_picker_opens_and_closes",
    "live_changes_reach_the_index",
    "restart_resumes_from_history",
    "full_disk_access_step_in_welcome",
    "files_latency",
    "files_idle_on_vs_off",
    "scan_memory_and_search_growth",
]

/// The file steps run on a dedicated Flash instance (combo F11), so the main instance's timed steps
/// never share the machine with a scan.
func fileSteps(_ state: RunState, _ step: (String, () throws -> String) throws -> Void) throws {
    guard allFileStepNames.contains(where: isStepSelected) else { return }
    let made = Date()
    let tree = try ScratchTree.make(in: state.scratch.url)
    let madeIn = Date().timeIntervalSince(made)
    let files = try FilesFlash(launchFilesFlash(state, tree: tree, name: "files"))
    defer { stopSecondFlash(state, files.current) }
    try step("search_files_row_enters_the_scope") { try searchFilesRow(files.current) }
    try step("first_scan_progress_and_ready") { try firstScan(state, files.current, tree: tree, madeIn: madeIn) }
    if !isStepSelected("first_scan_progress_and_ready") {
        guard waitForReadyIndex(files.current, entries: tree.indexed) else {
            throw UIFailure(
                "files instance did not index \(tree.indexed) entries: \(files.current.timing.lines(prefix: "index ").suffix(3))"
            )
        }
    }
    try step("files_scope_finds_by_fuzzy_name") { try fuzzyFind(files.current) }
    try step("root_shows_files_from_three_chars") { try rootFiles(files.current) }
    try step("enter_opens_a_folder_in_finder") { try enterOpensFolder(files.current) }
    try step("cmd_enter_reveals_in_finder") { try commandEnterReveals(files.current) }
    try step("quick_look_opens_follows_and_closes") { try quickLook(files.current, tree: tree) }
    try step("command_k_lists_file_actions_and_copies_path") { try copyPath(files.current, tree: tree) }
    try step("share_picker_opens_and_closes") { try sharePickerOpensAndCloses(files.current) }
    try step("live_changes_reach_the_index") { try liveChanges(files.current, tree: tree) }
    try step("restart_resumes_from_history") { try restartResumes(state, files, tree: tree) }
    try step("full_disk_access_step_in_welcome") { try fullDiskAccessWelcome(state) }
    try step("files_latency") { try filesLatency(files.current) }
    try step("files_idle_on_vs_off") { try filesIdleOnVsOff(state) }
    try step("scan_memory_and_search_growth") { try scanMemory(state, files, tree: tree) }
}

/// The secondary Flash instance driven by file steps; the restart step swaps it.
final class FilesFlash: Sendable {
    let launched: Mutex<LaunchedFlash>
    init(_ flash: LaunchedFlash) { launched = Mutex(flash) }
    var current: LaunchedFlash { launched.withLock { $0 } }
}

struct FilesFlashOptions {
    var combo: String = filesCombo
    var files: String = "on"
    var extra: [String] = []
}

private let filesCombo = "ctrl+alt+shift+cmd+F11"
private let welcomeFilesCombo = "ctrl+alt+shift+cmd+F18"

/// Launches a secondary Flash over one scratch root under `name`'s folders. Config is written only
/// when absent, so a relaunch keeps the index and resume data of the first launch.
func launchFilesFlash(
    _ state: RunState, tree: ScratchTree, name: String, options: FilesFlashOptions = FilesFlashOptions()
) throws -> LaunchedFlash {
    let data = state.scratch.path("\(name)-data")
    try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
    let config = data.appending(path: "config.toml")
    if !FileManager.default.fileExists(atPath: config.path(percentEncoded: false)) {
        try baseConfig(launcher: options.combo, home: filesConfig(tree)).write(
            to: config, atomically: true, encoding: .utf8)
    }
    try? FileManager.default.removeItem(at: state.scratch.path("\(name)-2.log"))
    let secondary = try launchSecondFlash(
        state, name, combo: options.combo,
        extra: ["--files", options.files, "--fda-override", "denied"] + options.extra,
        relaunch: true)
    let roots = options.files == "on" ? "1" : "0"
    guard secondary.ready["files"] == options.files, secondary.ready["files_roots"] == roots,
        secondary.ready["fda"] == "denied"
    else {
        throw UIFailure("the \(name) instance does not index exactly its scratch tree: \(secondary.ready)")
    }
    return secondary
}

func showFiles(_ flash: LaunchedFlash, key: Int = kVK_F11) throws {
    let shown = { AXReader.panel(pid: flash.pid) != nil && AXReader.queryIsFocused(pid: flash.pid) }
    KeyPoster.hyper(key)
    if !AXReader.wait(shown) {
        _ = flash.timing.waitForLine("hotkey status=", seconds: 1)
        KeyPoster.hyper(key)
    }
    guard AXReader.wait(shown) else {
        throw UIFailure("the files instance's combo did not show its panel")
    }
}

func enterFilesScope(_ flash: LaunchedFlash) throws {
    try showFiles(flash)
    try typeText(flash, "search files")
    if !AXReader.wait(3, { AXReader.topRowTitle(pid: flash.pid) == "Search Files" }) {
        try searchFiles(flash, "search files")
    }
    try waitForTopRow(flash, "Search Files")
    try postToQuery(flash, "Enter") { KeyPoster.enter() }
    guard AXReader.wait({ AXReader.rowTitles(pid: flash.pid).isEmpty && AXReader.queryValue(pid: flash.pid) == "" })
    else { throw UIFailure("Enter on Search Files did not open an empty files scope") }
}

func leaveFiles(_ flash: LaunchedFlash) throws {
    for _ in 0..<5 where AXReader.panel(pid: flash.pid) != nil {
        try postToQuery(flash, "Esc") { KeyPoster.escape() }
        _ = AXReader.wait(1) { AXReader.panel(pid: flash.pid) == nil }
    }
    guard AXReader.panel(pid: flash.pid) == nil else { throw UIFailure("Esc did not hide the files instance") }
}

func searchFiles(_ flash: LaunchedFlash, _ text: String) throws {
    try clearQuery(flash)
    try typeText(flash, text)
}

private func rowParts(_ flash: LaunchedFlash) -> [[String]] {
    guard let table = AXReader.resultsTable(pid: flash.pid) else { return [] }
    return AXReader.elements(table, kAXRowsAttribute).compactMap { row in
        guard let title = AXReader.find("flash.row.title", under: row, depth: AXReader.rowSearchDepth) else {
            return nil
        }
        let name = AXReader.string(title, kAXValueAttribute) ?? ""
        return [name] + AXReader.texts(under: row, depth: AXReader.rowSearchDepth).filter { $0 != name }
    }
}

private func isFileRow(_ parts: [String]) -> Bool {
    parts.contains("File") || parts.contains("Folder")
}

/// The titles `query` lists once its `rows ` frame lands with `anchor`; nil when `anchor` never shows.
private func listed(_ flash: LaunchedFlash, _ query: String, anchor: String) -> [String]? {
    let rowsBefore = flash.timing.lines(prefix: "rows ").count
    guard (try? searchFiles(flash, query)) != nil,
        AXReader.wait(
            3,
            {
                AXReader.queryValue(pid: flash.pid) == query && AXReader.rowTitles(pid: flash.pid).contains(anchor)
                    && flash.timing.lines(prefix: "rows ").count > rowsBefore
            })
    else { return nil }
    let titles = AXReader.rowTitles(pid: flash.pid)
    return titles.contains(anchor) ? titles : nil
}

private func searchFilesRow(_ flash: LaunchedFlash) throws -> String {
    try enterFilesScope(flash)
    guard AXReader.showsHeader("Files", pid: flash.pid) else {
        throw UIFailure("the files scope shows no Files header: \(AXReader.rowTexts(pid: flash.pid).prefix(6))")
    }
    let placeholder = AXReader.panel(pid: flash.pid).flatMap { AXReader.find("flash.query", under: $0) }
        .flatMap { AXReader.string($0, kAXDescriptionAttribute) }
    guard placeholder == "Search files" else {
        throw UIFailure("the files scope's field reads \(placeholder ?? "no placeholder"), not Search files")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait({ AXReader.panel(pid: flash.pid) != nil }) else {
        throw UIFailure("the first Esc hid the panel instead of leaving the scope")
    }
    try leaveFiles(flash)
    return ""
}

private func fuzzyFind(_ flash: LaunchedFlash) throws -> String {
    try enterFilesScope(flash)
    try typeText(flash, "bdgt")
    try waitForTopRow(flash, "budget-2026.xlsx")
    let top = rowParts(flash).first ?? []
    guard top.contains("File"), top.contains(where: { $0.hasSuffix("tree") }) else {
        throw UIFailure("row 0 for bdgt is not a File row in the tree folder: \(top)")
    }
    try searchFiles(flash, "ozet")
    try waitForTopRow(flash, "Özet-flash.txt")
    guard let titles = listed(flash, "flash-ui-", anchor: "flash-ui-note.txt") else {
        throw UIFailure("\"flash-ui-\" never listed the note: \(AXReader.rowTitles(pid: flash.pid))")
    }
    for skipped in ["flash-ui-secret", "flash-ui-module"] where titles.contains(where: { $0.hasPrefix(skipped) }) {
        throw UIFailure("a skipped file was found: \(skipped)")
    }
    try leaveFiles(flash)
    return ""
}

private func rootFiles(_ flash: LaunchedFlash) throws -> String {
    try showFiles(flash)
    let rowsBefore = flash.timing.lines(prefix: "rows ").count
    try typeText(flash, "bu")
    _ = AXReader.wait(3) {
        AXReader.queryValue(pid: flash.pid) == "bu" && flash.timing.lines(prefix: "rows ").count > rowsBefore
    }
    guard !rowParts(flash).contains(where: isFileRow) else {
        throw UIFailure("two characters already listed files: \(AXReader.rowTitles(pid: flash.pid))")
    }
    let fastBlocks = flash.timing.lines(prefix: "rows ").filter { $0.hasSuffix(" block=fast") }.count
    try typeText(flash, "d")
    guard
        AXReader.wait(
            3, { flash.timing.lines(prefix: "rows ").filter { $0.hasSuffix(" block=fast") }.count > fastBlocks })
    else { throw UIFailure("\"bud\" drew no first block") }
    let first = rowParts(flash).filter { !isFileRow($0) }.map { $0.first ?? "" }
    guard AXReader.wait(3, { AXReader.rowTitles(pid: flash.pid).contains("budget-2026.xlsx") }) else {
        throw UIFailure("three characters did not list the file: \(AXReader.rowTitles(pid: flash.pid))")
    }
    let parts = rowParts(flash)
    let fileRows = parts.filter(isFileRow).count
    guard fileRows <= rootFileRowLimit else {
        throw UIFailure("the root listed \(fileRows) file rows, more than \(rootFileRowLimit)")
    }
    let kept = parts.filter { !isFileRow($0) }.map { $0.first ?? "" }
    guard kept == first else {
        throw UIFailure("the files block changed the first block's rows: \(first) became \(kept)")
    }
    try leaveFiles(flash)
    return "root_file_rows=\(fileRows)"
}

private func settleAfterFinder(_ flash: LaunchedFlash) throws {
    if !AXReader.wait(2, { AXReader.panel(pid: flash.pid) == nil }) { try leaveFiles(flash) }
}

private func enterOpensFolder(_ flash: LaunchedFlash) throws -> String {
    let finder = try FinderDriver()
    defer { finder.closeOpened() }
    try enterFilesScope(flash)
    try typeText(flash, "flash-ui-folder")
    try waitForTopRow(flash, "flash-ui-folder")
    let (_, took) = try openInFinder(flash, finder: finder, title: "flash-ui-folder", postName: "Enter") {
        KeyPoster.enter()
    }
    try settleAfterFinder(flash)
    return "finder_s=\(fmt(took))"
}

private func commandEnterReveals(_ flash: LaunchedFlash) throws -> String {
    let finder = try FinderDriver()
    defer { finder.closeOpened() }
    try enterFilesScope(flash)
    try typeText(flash, "flash-ui-note")
    try waitForTopRow(flash, "flash-ui-note.txt")
    let (window, took) = try openInFinder(flash, finder: finder, title: "tree", postName: "Cmd+Enter") {
        KeyPoster.command(kVK_Return)
    }
    _ = AXReader.wait(1) { finder.selects("flash-ui-note.txt", in: window) == true }
    let selected = finder.selects("flash-ui-note.txt", in: window).map { $0 ? "1" : "0" } ?? "unknown"
    try settleAfterFinder(flash)
    try showFiles(flash)
    try typeText(flash, "safari")
    try waitForTopRow(flash, "Safari")
    let (apps, _) = try openInFinder(flash, finder: finder, title: "Applications", postName: "Cmd+Enter") {
        KeyPoster.command(kVK_Return)
    }
    let safari = { finder.selects("Safari.app", in: apps) ?? finder.selects("Safari", in: apps) }
    _ = AXReader.wait(1) { safari() == true }
    let app = safari().map { $0 ? "1" : "0" } ?? "unknown"
    try settleAfterFinder(flash)
    return "finder_s=\(fmt(took)) note_selected=\(selected) app_selected=\(app)"
}

private func previewTitles(_ flash: LaunchedFlash) -> [String] {
    AXReader.windows(pid: flash.pid).filter { AXReader.identifier($0) != "flash.panel" }
        .compactMap { AXReader.string($0, kAXTitleAttribute) }.filter { !$0.isEmpty }
}

private func quickLook(_ flash: LaunchedFlash, tree: ScratchTree) throws -> String {
    try enterFilesScope(flash)
    try typeText(flash, "flash-ui")
    var titles: [String] = []
    guard
        AXReader.wait(
            3,
            {
                titles = AXReader.rowTitles(pid: flash.pid)
                return titles.contains("flash-ui-note.txt") && titles.contains("flash-ui.rtfd")
            }),
        let note = titles.firstIndex(of: "flash-ui-note.txt"), let package = titles.firstIndex(of: "flash-ui.rtfd")
    else { throw UIFailure("\"flash-ui\" does not list the note and the package: \(titles)") }
    try selectRow(flash, index: note)
    try postToQuery(flash, "Cmd+Y") { KeyPoster.command(kVK_ANSI_Y) }
    guard AXReader.wait(2, { WindowList.previewWindow(flash) != nil }) else {
        let own = WindowList.flashWindows(pid: flash.pid).map { "\($0.layer)/\($0.bounds)" }
        throw UIFailure("Cmd+Y showed no preview of the note; windows: \(own) ql: \(flash.timing.lines(prefix: "ql "))")
    }
    guard
        AXReader.wait(
            2,
            {
                flash.timing.lines(prefix: "ql shown=1 ").last?.hasSuffix(
                    " row=\(AXReader.rowNumber(ofLine: note, titles: titles))") == true
            })
    else {
        throw UIFailure("the preview does not show the note's row: \(flash.timing.lines(prefix: "ql ").suffix(3))")
    }
    let noteTitle = previewTitles(flash).contains { $0.contains("flash-ui-note") }
    guard AXReader.panel(pid: flash.pid) != nil else { throw UIFailure("the preview hid the launcher") }
    guard AXReader.wait(2, { AXReader.queryIsFocused(pid: flash.pid) }) else {
        throw UIFailure("the launcher's field lost the keyboard to the preview")
    }
    let follows = flash.timing.lines(prefix: "ql follow row=").count
    try selectRow(flash, index: package)
    guard
        AXReader.wait(
            2,
            {
                flash.timing.lines(prefix: "ql follow row=").dropFirst(follows).last
                    == "ql follow row=\(AXReader.rowNumber(ofLine: package, titles: titles))"
            })
    else {
        throw UIFailure("the preview did not follow onto the package: \(flash.timing.lines(prefix: "ql ").suffix(3))")
    }
    guard WindowList.previewWindow(flash) != nil else { throw UIFailure("moving onto the package closed the preview") }
    let packageTitle = previewTitles(flash).contains { $0.contains("flash-ui.rtfd") || $0 == "flash-ui" }
    try postToQuery(flash, "Cmd+Y") { KeyPoster.command(kVK_ANSI_Y) }
    guard AXReader.wait(3, { WindowList.previewWindow(flash) == nil }) else {
        throw UIFailure("Cmd+Y did not close the preview")
    }
    try postToQuery(flash, "Cmd+Y") { KeyPoster.command(kVK_ANSI_Y) }
    guard AXReader.wait(3, { WindowList.previewWindow(flash) != nil }) else {
        throw UIFailure("the preview did not open again")
    }
    try postToQuery(flash, "Esc") { KeyPoster.escape() }
    guard AXReader.wait(3, { WindowList.previewWindow(flash) == nil }), AXReader.panel(pid: flash.pid) != nil else {
        throw UIFailure("Esc did not close only the preview")
    }
    try leaveFiles(flash)
    let keyed = try previewClicks(flash, tree: tree)
    return
        "ql=\(flash.ready["ql"] ?? "?") \(keyed) title_note=\(noteTitle ? 1 : 0) title_package=\(packageTitle ? 1 : 0)"
}

private enum QuickLookClicks {
    static var searchRowHeight: CGFloat { SizeTokens.searchHeight }
    static var gapBelowSearchRow: CGFloat { SizeTokens.value("space.s") }
    static let stillSeconds = 0.3
    static let settleSeconds = 2.0
    static let finderGridStep: CGFloat = 32
    static let finderCornerInset: CGFloat = 40
    static let finderToolbarHeight: CGFloat = 80
    static let finderSidebarWidth: CGFloat = 200
}

private func previewClicks(_ flash: LaunchedFlash, tree: ScratchTree) throws -> String {
    let finder = try FinderDriver()
    defer { finder.closeOpened() }
    let finderFrame = try openTreeInFinder(finder, tree: tree)
    let controller = try clickPreviewTakesKey(flash)
    let followsBeforeDown = try arrowsMoveLauncherRows(flash)
    try waitForStillPreview(
        flash, row: try AXReader.selectedRowNumber(pid: flash.pid), followsBefore: followsBeforeDown)
    let launcherFrame = try clickLauncherKeepsBoth(flash)
    try clickFinderClosesBoth(flash, finder: finder, finderFrame: finderFrame, launcherFrame: launcherFrame)
    return "ql_controller=\(controller) ql_moved=1"
}

private func openTreeInFinder(_ finder: FinderDriver, tree: ScratchTree) throws -> CGRect {
    try runOpen(["-a", "Finder", tree.path])
    let window =
        finder.waitForWindow(titled: "tree", seconds: 5)
        ?? AXReader.windows(pid: finder.pid).first { AXReader.string($0, kAXTitleAttribute) == "tree" }
    guard let window else {
        throw UIFailure("no Finder window of the tree within 5 s; new windows: \(finder.openedTitles())")
    }
    let screen = NSScreen.screens.first?.frame ?? .zero
    try finder.place(window, at: CGRect(x: 40, y: screen.height - 420, width: 420, height: 300))
    guard let frame = AXReader.frame(window) else { throw UIFailure("the Finder window has no frame") }
    return frame
}

private func clickPreviewTakesKey(_ flash: LaunchedFlash) throws -> String {
    try enterFilesScope(flash)
    try typeText(flash, "flash-ui")
    guard AXReader.wait(3, { AXReader.rowTitles(pid: flash.pid).count >= 2 }) else {
        throw UIFailure("\"flash-ui\" lists fewer than two rows: \(AXReader.rowTitles(pid: flash.pid))")
    }
    try postToQuery(flash, "Cmd+Y") { KeyPoster.command(kVK_ANSI_Y) }
    guard AXReader.wait(3, { WindowList.previewWindow(flash) != nil }), let preview = WindowList.previewFrame(flash)
    else { throw UIFailure("Cmd+Y showed no preview for the click check") }
    let lines = flash.timing.lines(prefix: "ql controller=").count
    let previewNumber = WindowList.previewWindow(flash)
    let previewSpots = stride(from: preview.minY + 24, to: preview.maxY - 24, by: 32).flatMap { y in
        stride(from: preview.minX + 24, to: preview.maxX - 24, by: 32).map { CGPoint(x: $0, y: y) }
    }
    let previewSpot =
        previewSpots.first { WindowList.frontWindow(at: $0)?.number == previewNumber }
        ?? CGPoint(x: preview.midX, y: preview.midY)
    try WindowList.click(previewSpot, owner: flash.pid, what: "the preview", window: previewNumber)
    var line: String?
    _ = AXReader.wait(3) {
        line = flash.timing.lines(prefix: "ql controller=").dropFirst(lines).first
        return line != nil
    }
    guard let line else { throw UIFailure("the click did not move the key to the preview (no ql controller line)") }
    let fields = TimingLog.fields(line)
    guard fields["key"] == "1" else { throw UIFailure("the preview did not take the key: \(line)") }
    guard fields["controller"] == "launcher" || fields["controller"] == "app" else {
        throw UIFailure("nobody answers for the preview once it is key: \(line)")
    }
    guard fields["launcher"] == "1", AXReader.wait(1, { AXReader.panel(pid: flash.pid) != nil }) else {
        throw UIFailure("the launcher hid when the preview took the key: \(line)")
    }
    return fields["controller"] ?? "?"
}

private func arrowsMoveLauncherRows(_ flash: LaunchedFlash) throws -> Int {
    let before = AXReader.selectedRows(pid: flash.pid)
    let followsBeforeDown = flash.timing.lines(prefix: "ql follow row=").count
    KeyPoster.down()
    guard
        AXReader.wait(
            2,
            {
                let now = AXReader.selectedRows(pid: flash.pid)
                return !now.isEmpty && now != before
            })
    else { throw UIFailure("Down on the key preview did not move the selection: \(before)") }
    guard WindowList.previewWindow(flash) != nil else { throw UIFailure("Down on the key preview closed it") }
    return followsBeforeDown
}

private func waitForStillPreview(_ flash: LaunchedFlash, row: Int, followsBefore: Int) throws {
    let followed = {
        flash.timing.lines(prefix: "ql follow row=").dropFirst(followsBefore).contains("ql follow row=\(row)")
    }
    var frames: [CGRect] = []
    var stillSince: Date?
    let isStill = AXReader.wait(QuickLookClicks.settleSeconds) {
        let frame = WindowList.previewFrame(flash)
        if let frame, frames.last != frame {
            frames.append(frame)
            stillSince = nil
        }
        guard followed(), frame != nil else {
            stillSince = nil
            return false
        }
        let since = stillSince ?? Date()
        stillSince = since
        return Date().timeIntervalSince(since) >= QuickLookClicks.stillSeconds
    }
    guard isStill else {
        throw UIFailure(
            "the preview did not follow row \(row) and hold still within \(QuickLookClicks.settleSeconds) s: frames \(frames), lines \(flash.timing.lines(prefix: "ql ").suffix(3))"
        )
    }
}

private func clickLauncherKeepsBoth(_ flash: LaunchedFlash) throws -> CGRect {
    guard let panelBefore = AXReader.panel(pid: flash.pid), let launcherTop = AXReader.frame(panelBefore)?.minY else {
        throw UIFailure("the launcher has no AX frame")
    }
    let windows = {
        AXReader.elements(AXUIElementCreateApplication(flash.pid), kAXWindowsAttribute).compactMap(AXReader.frame)
    }
    guard
        WindowList.movePreview(
            flash, toTop: launcherTop + QuickLookClicks.searchRowHeight + QuickLookClicks.gapBelowSearchRow)
    else {
        throw UIFailure(
            "Quick Look's window could not be moved through AX: preview \(WindowList.previewFrame(flash) ?? .zero), Flash windows \(windows())"
        )
    }
    guard let panel = AXReader.panel(pid: flash.pid), let field = AXReader.find("flash.query", under: panel),
        let fieldFrame = AXReader.frame(field)
    else { throw UIFailure("the launcher's field has no frame") }
    let keyLines = flash.timing.lines(prefix: "ql launcher_key=").count
    let launcherNumber = WindowList.launcherWindow(flash)
    let launcherFrame = AXReader.frame(panel) ?? fieldFrame
    let fieldSpots = stride(from: fieldFrame.minX + 12, to: fieldFrame.maxX - 12, by: 24).map {
        CGPoint(x: $0, y: fieldFrame.midY)
    }
    let barSpots = stride(from: launcherFrame.minY + 8, to: fieldFrame.maxY + 16, by: 8).flatMap { y in
        stride(from: launcherFrame.minX + 8, to: launcherFrame.maxX - 8, by: 24).map { CGPoint(x: $0, y: y) }
    }
    let found =
        launcherNumber == nil
        ? nil : (fieldSpots + barSpots).first(where: { WindowList.frontWindow(at: $0)?.number == launcherNumber })
    guard let launcherNumber, let spot = found else {
        throw UIFailure(
            "no point of the search row has the launcher in front (launcher \(launcherNumber.map(String.init) ?? "-") \(launcherFrame), field \(fieldFrame), preview \(WindowList.previewFrame(flash) ?? .zero), Flash windows \(windows()))"
        )
    }
    try WindowList.click(spot, owner: flash.pid, what: "the launcher's field", window: launcherNumber)
    guard AXReader.wait(2, { flash.timing.lines(prefix: "ql launcher_key=").count > keyLines }) else {
        throw UIFailure(
            "a click on the launcher's field did not give it the key: panel=\(AXReader.panel(pid: flash.pid) != nil) preview=\(WindowList.previewWindow(flash) != nil) focused=\(AXReader.focusedIdentifier(pid: flash.pid) ?? "-") front=\(AXReader.frontmostPID() == flash.pid) ql=\(flash.timing.lines(prefix: "ql ").suffix(3))"
        )
    }
    guard WindowList.previewWindow(flash) != nil, AXReader.panel(pid: flash.pid) != nil else {
        throw UIFailure("a click on the launcher closed the preview or the launcher")
    }
    return launcherFrame
}

private func clickFinderClosesBoth(
    _ flash: LaunchedFlash, finder: FinderDriver, finderFrame: CGRect, launcherFrame: CGRect
) throws {
    let step = QuickLookClicks.finderGridStep
    let inset = QuickLookClicks.finderCornerInset
    let spots = stride(
        from: finderFrame.maxY - inset, to: finderFrame.minY + QuickLookClicks.finderToolbarHeight, by: -step
    )
    .flatMap { y in
        stride(from: finderFrame.maxX - inset, to: finderFrame.minX + QuickLookClicks.finderSidebarWidth, by: -step)
            .map { CGPoint(x: $0, y: y) }
    }
    guard let spot = spots.first(where: { WindowList.frontWindow(at: $0)?.pid == finder.pid }) else {
        throw UIFailure(
            "no point of the Finder window has Finder in front (finder \(finderFrame), launcher \(launcherFrame), preview \(WindowList.previewFrame(flash) ?? .zero))"
        )
    }
    try WindowList.click(spot, owner: finder.pid, what: "the Finder window")
    guard AXReader.wait(3, { WindowList.previewWindow(flash) == nil && AXReader.panel(pid: flash.pid) == nil }) else {
        throw UIFailure(
            "a click in Finder did not close both: preview=\(WindowList.previewWindow(flash) != nil) launcher=\(AXReader.panel(pid: flash.pid) != nil) front=\(frontBundle()) at=\(WindowList.frontWindow(at: spot).map { "\($0.pid == finder.pid ? "finder" : "\($0.pid)")/\($0.number)" } ?? "none") ql=\(flash.timing.lines(prefix: "ql ").suffix(4))"
        )
    }
}

private func actionNames(_ flash: LaunchedFlash) -> [String] {
    AXReader.actionTexts(pid: flash.pid).map { $0.split(separator: ",").first.map(String.init) ?? $0 }
}

private func pickAction(_ flash: LaunchedFlash, titled title: String) throws {
    let names = actionNames(flash)
    guard let targetIndex = names.firstIndex(of: title) else {
        throw UIFailure("action \"\(title)\" not in \(names)")
    }
    for _ in 0..<targetIndex {
        try postToFlashField(flash, "Down") { KeyPoster.down() }
    }
    try postToFlashField(flash, "Enter") { KeyPoster.enter() }
}

private func copyPath(_ flash: LaunchedFlash, tree: ScratchTree) throws -> String {
    try enterFilesScope(flash)
    try typeText(flash, "flash-ui-note")
    try waitForTopRow(flash, "flash-ui-note.txt")
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    let fileExpected = [
        "Open File", "Show in Finder", "Open With\u{2026}", "Quick Look", "Copy Path",
        "Duplicate", "Share\u{2026}", "Move to Trash", "Exclude from Index",
    ]
    guard
        AXReader.wait(
            3,
            {
                let names = actionNames(flash)
                return fileExpected.allSatisfy(names.contains) && !names.contains("Open in Terminal")
            })
    else {
        throw UIFailure("the action list of a file: \(AXReader.actionTexts(pid: flash.pid))")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait(2) { AXReader.queryIsFocused(pid: flash.pid) }
    try postToQuery(flash, "Cmd+Shift+C") { KeyPoster.command(kVK_ANSI_C, shift: true) }
    let want = tree.path + "/flash-ui-note.txt"
    guard AXReader.wait(3, { NSPasteboard.general.string(forType: .string) == want }) else {
        throw UIFailure("Copy Path did not write the note's path in the configured spelling")
    }
    try verifyRecordedFileActions(flash)
    try verifyFolderOpenInTerminal(flash)
    try verifyExcludeFromIndex(flash, path: tree.path + "/area-199/plan-199-7.txt")
    try leaveFiles(flash)
    return ""
}

private func verifyRecordedFileActions(_ flash: LaunchedFlash) throws {
    let openWithBefore = flash.timing.count(exactly: "file_action open_with")
    try postToQuery(flash, "Cmd+Opt+O") {
        KeyPoster.combo(kVK_ANSI_O, modifiers: [(kVK_Command, .maskCommand), (kVK_Option, .maskAlternate)])
    }
    guard AXReader.wait(3, { actionNames(flash).contains("TextEdit") }) else {
        throw UIFailure("Open With did not list TextEdit: \(actionNames(flash))")
    }
    try pickAction(flash, titled: "TextEdit")
    guard flash.timing.waitForExactLine("file_action open_with", after: openWithBefore, seconds: 2) else {
        throw UIFailure("Open With did not record file_action open_with")
    }
    try enterFilesScope(flash)
    try typeText(flash, "flash-ui-note")
    try waitForTopRow(flash, "flash-ui-note.txt")
    let duplicateBefore = flash.timing.count(exactly: "file_action duplicate")
    try postToQuery(flash, "Cmd+D") { KeyPoster.command(kVK_ANSI_D) }
    guard flash.timing.waitForExactLine("file_action duplicate", after: duplicateBefore, seconds: 2) else {
        throw UIFailure("Cmd+D did not record file_action duplicate")
    }
    // Use a throwaway file for Move to Trash so flash-ui-note.txt stays alive in the index for Share.
    try leaveFiles(flash)
    try enterFilesScope(flash)
    try typeText(flash, "plan-199-8")
    try waitForTopRow(flash, "plan-199-8.txt")
    let trashBefore = flash.timing.count(exactly: "file_action trash")
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait(2, { actionNames(flash).contains("Move to Trash") }) else {
        throw UIFailure("Move to Trash not listed")
    }
    try pickAction(flash, titled: "Move to Trash")
    guard flash.timing.waitForExactLine("file_action trash", after: trashBefore, seconds: 2) else {
        throw UIFailure("Move to Trash did not record file_action trash")
    }
}

private func verifyFolderOpenInTerminal(_ flash: LaunchedFlash) throws {
    try leaveFiles(flash)
    try enterFilesScope(flash)
    try typeText(flash, "flash-ui-folder")
    try waitForTopRow(flash, "flash-ui-folder")
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait(3, { actionNames(flash).contains("Open in Terminal") }) else {
        throw UIFailure("folder row did not list Open in Terminal: \(actionNames(flash))")
    }
    try postToFlashField(flash, "Esc") { KeyPoster.escape() }
    _ = AXReader.wait(2) { AXReader.queryIsFocused(pid: flash.pid) }
}

private func verifyExcludeFromIndex(_ flash: LaunchedFlash, path: String) throws {
    let original = flash.configText
    defer { try? flash.writeConfig(original) }
    try leaveFiles(flash)
    try enterFilesScope(flash)
    try typeText(flash, "plan-199-7")
    try waitForTopRow(flash, "plan-199-7.txt")
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait(2, { actionNames(flash).contains("Exclude from Index") }) else {
        throw UIFailure("Exclude from Index not listed")
    }
    try pickAction(flash, titled: "Exclude from Index")
    guard AXReader.wait(3, { !AXReader.rowTitles(pid: flash.pid).contains("plan-199-7.txt") }) else {
        throw UIFailure("excluded row stayed in the list")
    }
    guard flash.configArray("exclude").contains(path) else {
        throw UIFailure("exclude config did not record \(path): \(flash.configArray("exclude"))")
    }
}

private func sharePickerOpensAndCloses(_ flash: LaunchedFlash) throws -> String {
    try enterFilesScope(flash)
    try typeText(flash, "flash-ui-note")
    try waitForTopRow(flash, "flash-ui-note.txt")
    let beforeOnScreen = Set(WindowList.onScreen().map(\.number))
    try postToQuery(flash, "Cmd+K") { KeyPoster.command(kVK_ANSI_K) }
    guard AXReader.wait(2, { actionNames(flash).contains("Share\u{2026}") }) else {
        throw UIFailure("Share action not listed")
    }
    try pickAction(flash, titled: "Share\u{2026}")
    guard
        AXReader.wait(
            3,
            {
                guard AXReader.actionTexts(pid: flash.pid).isEmpty else { return false }
                let opened = Set(WindowList.onScreen().map(\.number)).subtracting(beforeOnScreen)
                return !opened.isEmpty || AXReader.windows(pid: flash.pid).count > 1
            })
    else {
        throw UIFailure("Share picker popover did not appear")
    }
    // Share picker popover/menu holds key focus, so post Escape directly.
    KeyPoster.escape()
    guard
        AXReader.wait(
            3,
            {
                AXReader.panel(pid: flash.pid) != nil && AXReader.queryIsFocused(pid: flash.pid)
                    && AXReader.topRowTitle(pid: flash.pid) == "flash-ui-note.txt"
            })
    else {
        throw UIFailure("Esc did not close only the Share picker and keep the launcher row selected")
    }
    try leaveFiles(flash)
    return ""
}

private func liveChanges(_ flash: LaunchedFlash, tree: ScratchTree) throws -> String {
    let live = tree.root.appending(path: "flash-ui-live.txt")
    let moved = tree.root.appending(path: "flash-ui-moved.txt")
    try enterFilesScope(flash)
    let created = Date()
    FileManager.default.createFile(atPath: live.path(percentEncoded: false), contents: nil)
    try typeText(flash, "flash-ui-live")
    guard AXReader.wait(filesLiveWaitS, { refreshTop(flash, "flash-ui-live", "flash-ui-live.txt") }) else {
        throw UIFailure("a new file was not found within \(Int(filesLiveWaitS)) s")
    }
    let found = Date().timeIntervalSince(created)
    guard found <= filesLiveChangeBudgetS else {
        throw UIFailure("a new file was found after \(fmt(found)) s (budget \(fmt(filesLiveChangeBudgetS)) s)")
    }
    try FileManager.default.moveItem(at: live, to: moved)
    let renamed = Date()
    let foundMoved = heldWithin(filesLiveWaitS, since: renamed) {
        refreshTop(flash, "flash-ui-moved", "flash-ui-moved.txt")
    }
    guard foundMoved != nil else {
        throw UIFailure("a renamed file was not found under its new name within \(Int(filesLiveWaitS)) s")
    }
    guard
        heldWithin(
            filesLiveWaitS, since: renamed,
            {
                listed(flash, "flash-ui-", anchor: "flash-ui-note.txt").map {
                    $0.contains("flash-ui-moved.txt") && !$0.contains("flash-ui-live.txt")
                } == true
            }) != nil
    else { throw UIFailure("within 5 s of the rename the old name was still listed, or the new one was not") }
    try FileManager.default.removeItem(at: moved)
    let removed = Date()
    guard
        heldWithin(
            filesLiveWaitS, since: removed,
            {
                listed(flash, "flash-ui-", anchor: "flash-ui-note.txt").map { !$0.contains("flash-ui-moved.txt") }
                    == true
            }) != nil
    else { throw UIFailure("a removed file was still listed 5 s after the remove") }
    FileManager.default.createFile(
        atPath: tree.root.appending(path: ".hidden-dir/flash-ui-later.txt").path(percentEncoded: false), contents: nil)
    let deep = tree.root.appending(path: "area-0/node_modules")
    try FileManager.default.createDirectory(at: deep, withIntermediateDirectories: true)
    FileManager.default.createFile(
        atPath: deep.appending(path: "flash-ui-later.js").path(percentEncoded: false), contents: nil)
    let skipped = AXReader.wait(filesLiveWaitS) {
        flash.timing.lines(prefix: "files events ").contains { line in
            line.split(separator: " ").contains { $0.hasPrefix("dropped_skip=") && $0 != "dropped_skip=0" }
        }
    }
    guard skipped else { throw UIFailure("the skipped folder's event was not dropped by the prefilter") }
    guard let titles = listed(flash, "flash-ui-", anchor: "flash-ui-note.txt") else {
        throw UIFailure("\"flash-ui-\" never listed the note after the skipped files were made")
    }
    guard !titles.contains("flash-ui-later.txt"), !titles.contains("flash-ui-later.js") else {
        throw UIFailure("a file in a skipped folder was indexed")
    }
    try leaveFiles(flash)
    return "found_s=\(fmt(found))"
}

private func heldWithin(_ seconds: Double, since start: Date, _ check: () -> Bool) -> Double? {
    while Date().timeIntervalSince(start) <= seconds {
        let held = check()
        let at = Date().timeIntervalSince(start)
        if held { return at <= seconds ? at : nil }
    }
    return nil
}

private func refreshTop(_ flash: LaunchedFlash, _ query: String, _ title: String) -> Bool {
    (try? searchFiles(flash, query)) != nil && AXReader.wait(0.6, { AXReader.topRowTitle(pid: flash.pid) == title })
}

private func restartResumes(_ state: RunState, _ files: FilesFlash, tree: ScratchTree) throws -> String {
    let old = files.current
    _ = old.timing.waitForLine("files stream", seconds: 5)
    stopSecondFlash(state, old)
    FileManager.default.createFile(
        atPath: tree.root.appending(path: "flash-ui-while-away.txt").path(percentEncoded: false), contents: nil)
    let again = try launchFilesFlash(state, tree: tree, name: "files")
    let launched = Date()
    files.launched.withLock { $0 = again }
    guard again.timing.waitForLine("files stream history=1", seconds: 15) != nil else {
        throw UIFailure(
            "the restarted instance did not resume its stream: \(again.timing.lines(prefix: "files stream"))")
    }
    try enterFilesScope(again)
    guard AXReader.wait(filesLiveWaitS, { refreshTop(again, "flash-ui-while-away", "flash-ui-while-away.txt") })
    else { throw UIFailure("a file made while Flash was away was not found within \(Int(filesLiveWaitS)) s") }
    try leaveFiles(again)
    guard again.timing.waitForLine("files stream history_done", seconds: 5) != nil else {
        throw UIFailure("the restarted stream never reported history_done")
    }
    let remaining = noScanWindowS - Date().timeIntervalSince(launched)
    if remaining > 0 { usleep(UInt32(remaining * 1_000_000)) }
    guard again.timing.lines(prefix: "index state=2").isEmpty else {
        throw UIFailure("the restart scanned everything again instead of replaying the history")
    }
    let done = again.timing.lines(prefix: "files stream history_done").count
    return "history_done=\(done)"
}

private func fullDiskAccessWelcome(_ state: RunState) throws -> String {
    let root = try ScratchTree.make(in: state.scratch.path("welcome-files-tree"), areas: 0)
    let settingsBefore = Set(RunningProcess.pids(ofExecutable: systemSettingsExecutable))
    defer { quitNewSystemSettings(before: settingsBefore) }
    let secondary = try launchFilesFlash(
        state, tree: root, name: "welcome-files",
        options: FilesFlashOptions(combo: welcomeFilesCombo, extra: ["--welcome", "show"]))
    defer { stopSecondFlash(state, secondary) }
    let launched = Date()
    var window: AXUIElement?
    guard
        AXReader.wait(
            3,
            {
                window = AXReader.window(pid: secondary.pid, identifier: "flash.welcome")
                return window != nil
            }), let window
    else { throw UIFailure("the welcome window is not visible within 3 s") }
    try advanceWelcomeToPermissions(in: window, depth: 32)
    guard let row = AXReader.find("flash.welcome.files", under: window, depth: 32) else {
        throw UIFailure("the welcome window has no files row: \(AXReader.axTree(under: window))")
    }
    let skipAll = AXReader.find("flash.welcome.skipall", under: window, depth: 32)
    guard let skipAll, buttonLabel(skipAll).contains("Skip") else {
        throw UIFailure("the permissions step has no Skip for now button: \(skipAll.map(buttonLabel) ?? "none")")
    }
    guard let allow = AXReader.find("flash.welcome.files.allow", under: row, depth: SettingsDriver.settingsSearchDepth),
        buttonLabel(allow).hasPrefix("Allow")
    else {
        throw UIFailure(
            "the files card has no Allow button: \(AXReader.texts(under: row, depth: SettingsDriver.settingsSearchDepth))"
        )
    }
    guard AXReader.press(allow) else { throw UIFailure("Allow could not be pressed") }
    guard waitFrontmost(bundleID: "com.apple.systempreferences", seconds: 5) else {
        throw UIFailure("System Settings did not come to the front within 5 s (front: \(frontBundle()))")
    }
    let settingsPID = AXReader.frontmostPID() ?? 0
    var title = "?"
    _ = AXReader.wait(3) {
        title = AXReader.focusedWindow(ofPID: settingsPID).flatMap { AXReader.string($0, kAXTitleAttribute) } ?? "?"
        return title == "Full Disk Access"
    }
    let version = ProcessInfo.processInfo.operatingSystemVersion
    if version.majorVersion == 27, version.minorVersion <= 2, title != "Full Disk Access" {
        throw UIFailure("the pane that opened is titled \(title), not Full Disk Access")
    }
    let remaining = noScanWindowS - Date().timeIntervalSince(launched)
    if remaining > 0 { usleep(UInt32(remaining * 1_000_000)) }
    guard secondary.timing.lines(prefix: "scan start").isEmpty else {
        throw UIFailure("the scan started while the files row was unanswered")
    }
    let waiting = AXReader.texts(under: row, depth: SettingsDriver.settingsSearchDepth).contains {
        $0.hasPrefix("Waiting")
    }
    return
        "pane_title=\(title.replacingOccurrences(of: " ", with: "_")) os=\(version.majorVersion).\(version.minorVersion) fda=\(secondary.ready["fda"] ?? "?") blocked=\(secondary.ready["blocked"] ?? "?") row_waiting=\(waiting ? 1 : 0) scan_started=0"
}

private func buttonLabel(_ button: AXUIElement) -> String {
    if let title = AXReader.string(button, kAXTitleAttribute), !title.isEmpty { return title }
    return AXReader.description(under: button, depth: AXReader.rowSearchDepth)
        ?? AXReader.texts(under: button, depth: AXReader.rowSearchDepth).first ?? ""
}
