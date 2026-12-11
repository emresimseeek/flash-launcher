import CoreGraphics
import Foundation

/// Coordinates `ScrollStitcherModel` and `ScrollStitcherDriver` with strict OOM caps, iCloud
/// dataless safety, zero-idle lifecycle, and numeric-only logging (zero file paths or clipboard text).
@MainActor
public final class ScrollStitcherController {
    public let model: ScrollStitcherModel
    private let driver: any ScrollStitcherDriver
    private let log: LogSink?
    private var workGeneration: UInt64 = 0
    private var autoScrollActiveFlag: AutoScrollCancelFlag?

    /// Invoked whenever visibility, queued frames, overlap metrics, or export state changes.
    public var onStateChange: (@MainActor (ScrollStitcherSnapshot, String) -> Void)?
    /// Invoked with a short privacy-safe status message (never contains paths or clipboard text).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: ScrollStitcherModel = ScrollStitcherModel(),
        driver: any ScrollStitcherDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.log = log

        driver.onAddClipboard = { [weak self] in _ = self?.addFromClipboard() }
        driver.onAddFiles = { [weak self] in _ = self?.chooseAndAddFiles() }
        driver.onDropFilePaths = { [weak self] paths in _ = self?.addFiles(atPaths: paths, source: .drop) }
        driver.onCaptureAreaFrame = { [weak self] in self?.captureAreaFrame() }
        driver.onAutoScrollWindow = { [weak self] in self?.autoScrollActiveWindow() }
        driver.onMoveFrame = { [weak self] idx, up in _ = self?.moveFrame(at: idx, up: up) }
        driver.onDeleteFrame = { [weak self] idx in _ = self?.deleteFrame(at: idx) }
        driver.onSelectIndex = { [weak self] idx in self?.selectIndex(idx) }
        driver.onAdjustOverlap = { [weak self] idx, delta in _ = self?.adjustOverlap(at: idx, deltaPx: delta) }
        driver.onAdjustStickyHeader = { [weak self] delta in
            guard let self else { return }
            self.setStickyHeaderPx(self.model.stickyHeaderPx + delta)
        }
        driver.onAdjustStickyFooter = { [weak self] delta in
            guard let self else { return }
            self.setStickyFooterPx(self.model.stickyFooterPx + delta)
        }
        driver.onCopyStitched = { [weak self] in _ = self?.copyStitchedToClipboard() }
        driver.onSaveStitched = { [weak self] in _ = self?.saveStitchedPNG() }
        driver.onClear = { [weak self] in self?.clearFrames() }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the Scrolling Capture Stitcher HUD open or closed.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Presents the HUD without running any background timers or capture subprocesses.
    public func show() {
        model.setShown(true)
        let snap = model.snapshot()
        driver.showOrUpdate(snapshot: snap)
        emit(snap, action: "open")
    }

    /// Closes the HUD panel and destroys it (`panel == nil`).
    public func hide() {
        cancelAutoScroll()
        driver.hideOverlay()
        model.setShown(false)
        let snap = model.snapshot()
        emit(snap, action: "hide")
    }

    /// Appends an image directly (computing overlap via the driver's off-main overlap seam).
    @discardableResult
    public func appendImage(_ image: CGImage, source: ScrollFrameSourceKind) -> Bool {
        appendSingleImage(image, source: source, action: "add_frame")
    }

    /// Reads an image from the clipboard (respecting concealed/transient markers) and appends it.
    @discardableResult
    public func addFromClipboard() -> Bool {
        model.setShown(true)
        guard let image = driver.readClipboardImage() else {
            model.setStatus("No image available in clipboard")
            broadcast(action: "clipboard_empty")
            return false
        }
        return appendSingleImage(image, source: .clipboard, action: "add_clipboard")
    }

    /// Opens `NSOpenPanel` and appends each selected local image file.
    @discardableResult
    public func chooseAndAddFiles() -> Int {
        let paths = driver.chooseImageFilePaths()
        return addFiles(atPaths: paths, source: .file)
    }

    /// Loads image files off the main actor under `withMaterializationOff` and computes overlaps off-main.
    @discardableResult
    public func addFiles(atPaths paths: [String], source: ScrollFrameSourceKind = .file) -> Int {
        guard !paths.isEmpty else { return 0 }
        model.setShown(true)
        let remaining = max(0, ScrollStitcherMetrics.maxFrames - model.frames.count)
        guard remaining > 0 else {
            model.setStatus("Frame limit reached (\(ScrollStitcherMetrics.maxFrames) max)")
            broadcast(action: "frame_limit")
            return 0
        }
        let cappedPaths = Array(paths.prefix(remaining))
        workGeneration &+= 1
        let gen = workGeneration
        let priorTail = model.frames.last?.image
        let stickyHeader = model.stickyHeaderPx
        let stickyFooter = model.stickyFooterPx

        var syncAdded = 0
        driver.loadImages(atPaths: cappedPaths) { [weak self] loadedImages in
            guard let self, self.workGeneration == gen else { return }
            guard !loadedImages.isEmpty else {
                self.model.setStatus("No readable local images were added")
                self.broadcast(action: "add_files_empty")
                return
            }
            var pairInput: [CGImage] = []
            if let priorTail {
                pairInput.append(priorTail)
            }
            pairInput.append(contentsOf: loadedImages)
            self.driver.computeOverlaps(
                for: pairInput,
                stickyHeaderPx: stickyHeader,
                stickyFooterPx: stickyFooter
            ) { [weak self] matches in
                guard let self, self.workGeneration == gen else { return }
                let matchOffset = priorTail == nil ? 0 : 1
                var addedCount = 0
                for (idx, image) in loadedImages.enumerated() {
                    let matchIdx = idx + matchOffset
                    let match =
                        matchIdx < matches.count
                        ? matches[matchIdx]
                        : ScrollOverlapMatch(overlapPx: 0, confidencePercent: 0)
                    if self.model.appendFrame(image, source: source, precomputedMatch: match) {
                        addedCount += 1
                    } else {
                        break
                    }
                }
                syncAdded = addedCount
                if addedCount == 0 {
                    self.model.setStatus("No readable local images were added")
                    self.broadcast(action: "add_files_empty")
                } else {
                    self.broadcast(action: "add_files")
                }
            }
        }
        return syncAdded
    }

    /// Starts one user-initiated interactive area capture and appends the resulting frame.
    public func captureAreaFrame() {
        driver.captureAreaFrame { [weak self] image in
            guard let self else { return }
            guard let image else {
                self.model.setStatus("Capture canceled")
                self.broadcast(action: "capture_canceled")
                return
            }
            _ = self.appendSingleImage(image, source: .capture, action: "capture_frame")
        }
    }

    /// One-click auto-scroll capture of the active window behind Flash (or stops an in-flight run).
    public func autoScrollActiveWindow() {
        if model.isAutoScrolling {
            cancelAutoScroll()
            model.setStatus("Auto-scroll stopped")
            broadcast(action: "auto_scroll_stopped")
            return
        }
        model.setShown(true)
        model.clearFrames()
        model.setAutoScrolling(true)
        model.setStatus("Auto-scrolling active window\u{2026}")
        broadcast(action: "auto_scroll_start")

        workGeneration &+= 1
        let gen = workGeneration
        let flag = AutoScrollCancelFlag()
        autoScrollActiveFlag = flag
        let stickyHeader = model.stickyHeaderPx
        let stickyFooter = model.stickyFooterPx

        driver.captureAutoScrollWindow(
            maxFrames: ScrollStitcherMetrics.autoScrollMaxFrames,
            shouldContinue: { flag.shouldContinue },
            completion: { [weak self] captured in
                guard let self, self.workGeneration == gen else { return }
                self.autoScrollActiveFlag = nil
                self.model.setAutoScrolling(false)
                guard !captured.isEmpty else {
                    self.model.setStatus("No active window could be captured (check Screen Recording permission)")
                    self.broadcast(action: "auto_scroll_empty")
                    return
                }
                self.driver.computeOverlaps(
                    for: captured,
                    stickyHeaderPx: stickyHeader,
                    stickyFooterPx: stickyFooter
                ) { [weak self] matches in
                    guard let self, self.workGeneration == gen else { return }
                    for (idx, image) in captured.enumerated() {
                        let match =
                            idx < matches.count
                            ? matches[idx]
                            : ScrollOverlapMatch(overlapPx: 0, confidencePercent: 0)
                        if !self.model.appendFrame(image, source: .autoScroll, precomputedMatch: match) {
                            break
                        }
                    }
                    let snap = self.model.snapshot()
                    let noun = snap.frames.count == 1 ? "frame" : "frames"
                    self.model.setStatus(
                        "Captured \(snap.frames.count) \(noun) (\(snap.estimatedWidth)\u{00D7}\(snap.estimatedHeight) px) \u{00B7} ready to Copy or Save"
                    )
                    self.broadcast(action: "auto_scroll_done")
                }
            }
        )
    }

    private func cancelAutoScroll() {
        autoScrollActiveFlag?.cancel()
        autoScrollActiveFlag = nil
        if model.isAutoScrolling {
            model.setAutoScrolling(false)
            workGeneration &+= 1
        }
    }

    @discardableResult
    public func moveFrame(at index: Int, up: Bool) -> Bool {
        guard model.moveFrameDeferringOverlap(at: index, up: up) else { return false }
        recomputeOverlapsOffMain(resetManualDeltas: true, action: "reorder")
        return true
    }

    @discardableResult
    public func deleteFrame(at index: Int) -> Bool {
        guard model.removeFrameDeferringOverlap(at: index) else { return false }
        recomputeOverlapsOffMain(resetManualDeltas: false, action: "delete_frame")
        return true
    }

    public func selectIndex(_ index: Int) {
        guard model.selectIndex(index) else { return }
        broadcast(action: "select")
    }

    @discardableResult
    public func adjustOverlap(at index: Int, deltaPx: Int) -> Bool {
        guard model.adjustOverlap(at: index, deltaPx: deltaPx) else { return false }
        broadcast(action: "adjust_overlap")
        return true
    }

    public func setStickyHeaderPx(_ pixels: Int) {
        guard model.setStickyHeaderDeferringOverlap(pixels) else { return }
        recomputeOverlapsOffMain(resetManualDeltas: false, action: "sticky_header")
    }

    public func setStickyFooterPx(_ pixels: Int) {
        guard model.setStickyFooterDeferringOverlap(pixels) else { return }
        recomputeOverlapsOffMain(resetManualDeltas: false, action: "sticky_footer")
    }

    /// Stitches all queued frames and copies the resulting PNG to the clipboard.
    @discardableResult
    public func copyStitchedToClipboard() -> Bool {
        guard let output = model.buildStitchedOutput() else {
            model.setStatus("Add at least one frame to stitch")
            broadcast(action: "copy_empty")
            return false
        }
        let ok = driver.copyPNGToClipboard(output.image)
        model.setStatus(
            ok
                ? "Copied stitched PNG (\(output.width)\u{00D7}\(output.height) px)"
                : "Could not copy stitched PNG"
        )
        broadcast(action: ok ? "copy_png" : "copy_failed")
        return ok
    }

    /// Stitches all queued frames and saves the resulting PNG via `NSSavePanel`.
    @discardableResult
    public func saveStitchedPNG(now: Date = Date()) -> Bool {
        guard let output = model.buildStitchedOutput() else {
            model.setStatus("Add at least one frame to stitch")
            broadcast(action: "save_empty")
            return false
        }
        let suggested = ScrollStitcherEngine.uniqueExportURL(
            in: URL(fileURLWithPath: "/"),
            now: now,
            fileExists: { _ in false }
        ).lastPathComponent
        let ok = driver.savePNGWithPanel(output.image, suggestedFileName: suggested)
        model.setStatus(
            ok
                ? "Saved stitched PNG (\(output.width)\u{00D7}\(output.height) px)"
                : "Save canceled"
        )
        broadcast(action: ok ? "save_png" : "save_canceled")
        return ok
    }

    public func clearFrames() {
        workGeneration &+= 1
        model.clearFrames()
        broadcast(action: "clear")
    }

    /// Unconditionally releases all in-memory frames, destroys the HUD panel, and clears callbacks.
    public func shutdown() {
        cancelAutoScroll()
        workGeneration &+= 1
        driver.onAddClipboard = nil
        driver.onAddFiles = nil
        driver.onDropFilePaths = nil
        driver.onCaptureAreaFrame = nil
        driver.onAutoScrollWindow = nil
        driver.onMoveFrame = nil
        driver.onDeleteFrame = nil
        driver.onSelectIndex = nil
        driver.onAdjustOverlap = nil
        driver.onAdjustStickyHeader = nil
        driver.onAdjustStickyFooter = nil
        driver.onCopyStitched = nil
        driver.onSaveStitched = nil
        driver.onClear = nil
        driver.onClose = nil
        driver.tearDown()
        model.clearForShutdown()
        onStateChange = nil
        onStatus = nil
    }

    private func appendSingleImage(_ image: CGImage, source: ScrollFrameSourceKind, action: String) -> Bool {
        guard model.frames.count < ScrollStitcherMetrics.maxFrames else {
            model.setStatus("Frame limit reached (\(ScrollStitcherMetrics.maxFrames) max)")
            broadcast(action: "frame_limit")
            return false
        }
        guard let priorTail = model.frames.last?.image else {
            let match = ScrollOverlapMatch(overlapPx: 0, confidencePercent: ScrollStitcherMetrics.percentScale)
            let added = model.appendFrame(image, source: source, precomputedMatch: match)
            broadcast(action: added ? action : "frame_limit")
            return added
        }
        workGeneration &+= 1
        let gen = workGeneration
        var syncAdded = true
        driver.computeOverlaps(
            for: [priorTail, image],
            stickyHeaderPx: model.stickyHeaderPx,
            stickyFooterPx: model.stickyFooterPx
        ) { [weak self] matches in
            guard let self, self.workGeneration == gen else { return }
            let match = matches.count > 1 ? matches[1] : ScrollOverlapMatch(overlapPx: 0, confidencePercent: 0)
            syncAdded = self.model.appendFrame(image, source: source, precomputedMatch: match)
            self.broadcast(action: syncAdded ? action : "frame_limit")
        }
        return syncAdded
    }

    private func recomputeOverlapsOffMain(resetManualDeltas: Bool, action: String) {
        workGeneration &+= 1
        let gen = workGeneration
        let images = model.frames.map(\.image)
        guard images.count > 1 else {
            model.applyComputedOverlaps(
                images.isEmpty
                    ? []
                    : [ScrollOverlapMatch(overlapPx: 0, confidencePercent: ScrollStitcherMetrics.percentScale)],
                resetManualDeltas: resetManualDeltas
            )
            broadcast(action: action)
            return
        }
        driver.computeOverlaps(
            for: images,
            stickyHeaderPx: model.stickyHeaderPx,
            stickyFooterPx: model.stickyFooterPx
        ) { [weak self] matches in
            guard let self, self.workGeneration == gen else { return }
            self.model.applyComputedOverlaps(matches, resetManualDeltas: resetManualDeltas)
            self.broadcast(action: action)
        }
    }

    private func broadcast(action: String) {
        let snap = model.snapshot()
        if model.isShown || driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        emit(snap, action: action)
    }

    private func emit(_ snap: ScrollStitcherSnapshot, action: String) {
        let shownFlag = snap.isShown ? 1 : 0
        log?.write(
            .info,
            "scroll_stitcher shown=\(shownFlag) frames=\(snap.frames.count) height=\(snap.estimatedHeight) overlap=\(snap.totalOverlapPx) action=\(action)"
        )
        onStateChange?(snap, action)
    }
}

/// Thread-safe cancellation token shared with the background auto-scroll capture loop.
private final class AutoScrollCancelFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var cancelled = false

    var shouldContinue: Bool {
        lock.lock()
        defer { lock.unlock() }
        return !cancelled
    }

    func cancel() {
        lock.lock()
        cancelled = true
        lock.unlock()
    }
}
