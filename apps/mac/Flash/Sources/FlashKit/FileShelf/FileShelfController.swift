import AppKit
import Foundation

/// Owns the floating drag-and-drop File Shelf panel and its in-memory staged file list.
/// Allocates zero panel state until opened or populated; hiding keeps staged items in memory.
@MainActor
public final class FileShelfController {
    public private(set) var model: FileShelfModel
    public private(set) var panel: FileShelfPanel?
    public private(set) var isVisible = false

    public var presentPanel: @MainActor (FileShelfPanel) -> Void
    public var hidePanel: @MainActor (FileShelfPanel) -> Void
    public var copyTextHandler: @MainActor (String) -> Void
    public var revealHandler: @MainActor ([URL]) -> Void
    public var fileProbe: FileShelfProbe
    public var visibleFrameProvider: @MainActor () -> NSRect
    /// Optional status callback (never receives paths or file names).
    public var onStatus: (@MainActor (String) -> Void)?

    /// Serial, so probe answers reach the main actor in the order they were asked for.
    private let probeQueue = DispatchQueue(label: "flash.fileshelf.probe", qos: .userInitiated)
    /// Raised by every prune pass; an answer from a pass that is no longer the newest is dropped.
    private var pruneGeneration = 0
    /// Raised by clear and shutdown, so an answer probed before either is dropped.
    private var stagingEpoch = 0

    public init(
        maxCount: Int = FileShelfMetrics.maxCount,
        presentPanel: (@MainActor (FileShelfPanel) -> Void)? = nil,
        hidePanel: (@MainActor (FileShelfPanel) -> Void)? = nil,
        copyTextHandler: (@MainActor (String) -> Void)? = nil,
        revealHandler: (@MainActor ([URL]) -> Void)? = nil,
        fileProbe: FileShelfProbe? = nil,
        visibleFrameProvider: (@MainActor () -> NSRect)? = nil
    ) {
        self.model = FileShelfModel(maxCount: maxCount)
        self.presentPanel = presentPanel ?? { panel in panel.orderFrontRegardless() }
        self.hidePanel = hidePanel ?? { panel in panel.orderOut(nil) }
        self.copyTextHandler = copyTextHandler ?? Self.defaultCopyText
        self.revealHandler = revealHandler ?? { urls in NSWorkspace.shared.activateFileViewerSelecting(urls) }
        self.fileProbe =
            fileProbe ?? { url in FileShelfController.readEntry(atPath: url.path(percentEncoded: false)) }
        self.visibleFrameProvider = visibleFrameProvider ?? Self.defaultVisibleFrame
    }

    public var count: Int { model.count }
    public var isEmpty: Bool { model.isEmpty }
    public var items: [FileShelfItem] { model.items }

    /// Shows the floating File Shelf at once, then prunes files deleted on disk while it was hidden
    /// once the off-main probe answers.
    public func show() {
        present()
        pruneMissing()
    }

    /// Hides the floating File Shelf while keeping its staged items in memory.
    public func hide() {
        guard let panel else {
            isVisible = false
            return
        }
        isVisible = false
        hidePanel(panel)
    }

    public func toggle() {
        if isVisible {
            hide()
        } else {
            show()
        }
    }

    /// Adds file URLs to the shelf with dedup and cap enforcement, optionally showing the shelf
    /// first. The files are probed off the main thread and appear when the probe answers.
    public func add(urls: [URL], openShelf: Bool = true) {
        if openShelf {
            show()
        }
        let probe = fileProbe
        let epoch = stagingEpoch
        probeQueue.async {
            let answers = FileShelfController.probeAll(urls, with: probe)
            DispatchQueue.main.async {
                MainActor.assumeIsolated { [weak self] in
                    guard let self else { return }
                    self.finishAdd(urls: urls, answers: answers, epoch: epoch)
                }
            }
        }
    }

    /// Convenience wrapper accepting raw file paths.
    public func add(paths: [String], openShelf: Bool = true) {
        let urls = paths.filter { !$0.isEmpty }.map { URL(filePath: $0) }
        add(urls: urls, openShelf: openShelf)
    }

    /// Removes a single staged item by ID.
    public func remove(id: UUID) {
        guard model.remove(id: id) else { return }
        panel?.render(items: model.items, summary: model.summaryText)
    }

    /// Removes selected indices (or the last item when nothing is selected).
    public func removeSelected(_ indices: IndexSet) {
        if !indices.isEmpty {
            _ = model.remove(indices: indices)
        } else if !model.isEmpty {
            _ = model.remove(at: model.count - 1)
        }
        panel?.render(items: model.items, summary: model.summaryText)
    }

    /// Empties all staged files from the shelf.
    public func clear() {
        stagingEpoch += 1
        _ = model.removeAll()
        panel?.render(items: model.items, summary: model.summaryText)
    }

    /// Probes every staged item off the main thread and drops those whose files are gone.
    public func pruneMissing() {
        let staged = model.items
        guard !staged.isEmpty else { return }
        pruneGeneration += 1
        let generation = pruneGeneration
        let epoch = stagingEpoch
        let probe = fileProbe
        probeQueue.async {
            let missing = FileShelfController.missingIDs(of: staged, with: probe)
            DispatchQueue.main.async {
                MainActor.assumeIsolated { [weak self] in
                    guard let self else { return }
                    self.finishPrune(missing: missing, generation: generation, epoch: epoch)
                }
            }
        }
    }

    /// Copies newline-separated paths for `indices` (or all items if none selected).
    @discardableResult
    public func copyPaths(for indices: IndexSet = []) -> Bool {
        let joined = model.joinedPaths(for: indices)
        guard !joined.isEmpty else { return false }
        copyTextHandler(joined)
        onStatus?("Copied paths")
        return true
    }

    /// Reveals selected (or all) staged files in Finder, then prunes the shelf off the main thread.
    /// Finder skips a file that is already gone, so the reveal need not wait for the probe.
    @discardableResult
    public func revealInFinder(for indices: IndexSet = []) -> Bool {
        let urls = model.urls(for: indices)
        guard !urls.isEmpty else { return false }
        revealHandler(urls)
        pruneMissing()
        return true
    }

    /// Closes the panel and releases all staged items and callbacks on app shutdown.
    public func shutdown() {
        if let panel {
            hidePanel(panel)
            panel.releaseCallbacks()
        }
        panel = nil
        isVisible = false
        stagingEpoch += 1
        _ = model.removeAll()
    }

    private func present() {
        let active = ensurePanel()
        active.render(items: model.items, summary: model.summaryText)
        isVisible = true
        presentPanel(active)
    }

    private func finishAdd(urls: [URL], answers: [String: FileShelfProbeResult], epoch: Int) {
        guard epoch == stagingEpoch else { return }
        model.add(urls: urls) { url in
            answers[url.path(percentEncoded: false)] ?? (exists: false, byteSize: 0, isDirectory: false)
        }
        panel?.render(items: model.items, summary: model.summaryText)
    }

    private func finishPrune(missing: Set<UUID>, generation: Int, epoch: Int) {
        guard generation == pruneGeneration, epoch == stagingEpoch, !missing.isEmpty else { return }
        let removed = model.pruneMissing { !missing.contains($0.id) }
        if removed > 0 {
            panel?.render(items: model.items, summary: model.summaryText)
        }
    }

    private func ensurePanel() -> FileShelfPanel {
        if let existing = panel {
            return existing
        }
        let frame = FileShelfModel.initialFrame(visibleFrame: visibleFrameProvider())
        let created = FileShelfPanel(contentRect: frame)
        created.onHide = { [weak self] in self?.hide() }
        created.onDropURLs = { [weak self] urls in self?.add(urls: urls, openShelf: false) }
        created.onRemoveID = { [weak self] id in self?.remove(id: id) }
        created.onRemoveSelected = { [weak self] indices in self?.removeSelected(indices) }
        created.onCopyPaths = { [weak self] indices in _ = self?.copyPaths(for: indices) }
        created.onReveal = { [weak self] indices in _ = self?.revealInFinder(for: indices) }
        created.onClear = { [weak self] in self?.clear() }
        panel = created
        return created
    }

    private static func defaultCopyText(_ text: String) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(text, forType: .string)
    }

    /// Probes `urls` the way the model will look them up: by standardized path. Materialization is
    /// off around the whole batch, so a probe never downloads a cloud-only file or its folder.
    private nonisolated static func probeAll(
        _ urls: [URL], with probe: FileShelfProbe
    ) -> [String: FileShelfProbeResult] {
        withMaterializationOff {
            var answers: [String: FileShelfProbeResult] = [:]
            for url in urls where url.isFileURL {
                let normalized = url.standardizedFileURL
                answers[normalized.path(percentEncoded: false)] = probe(normalized)
            }
            return answers
        }
    }

    private nonisolated static func missingIDs(
        of items: [FileShelfItem], with probe: FileShelfProbe
    ) -> Set<UUID> {
        withMaterializationOff {
            Set(items.filter { !probe($0.url).exists }.map(\.id))
        }
    }

    /// The default probe. It follows a link, as the shelf always has; called with materialization
    /// off, a cloud-only file answers from its metadata alone.
    nonisolated static func readEntry(atPath path: String) -> FileShelfProbeResult {
        var isDir: ObjCBool = false
        guard FileManager.default.fileExists(atPath: path, isDirectory: &isDir) else {
            return (false, 0, false)
        }
        if isDir.boolValue {
            return (true, 0, true)
        }
        let attrs = try? FileManager.default.attributesOfItem(atPath: path)
        let size = (attrs?[.size] as? NSNumber)?.uint64Value ?? 0
        return (true, size, false)
    }

    private static func defaultVisibleFrame() -> NSRect {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            return screen.visibleFrame
        }
        return NSRect(
            x: 0,
            y: 0,
            width: FileShelfMetrics.panelWidth * FileShelfMetrics.halfDivisor,
            height: FileShelfMetrics.panelHeight * FileShelfMetrics.halfDivisor
        )
    }
}
