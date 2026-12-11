import CoreGraphics
import Foundation

/// Coordinates the Quick Capture screenshot & annotation flow with privacy-safe logging
/// (logs counts, dimensions, and action names only — never paths, OCR text, or notes).
@MainActor
public final class QuickCaptureController {
    public let model: QuickCaptureModel
    private let driver: any QuickCaptureDriver
    private let log: LogSink?
    private var currentCapture: QuickCaptureDisplayCapture?
    private var captureToken: UInt64 = 0
    private var pendingAction: QuickCaptureActionButton?

    public var onStatus: (@MainActor (String) -> Void)?
    public var onMissingScreenRecording: (@MainActor () -> Void)?
    public var hideLauncher: (@MainActor () -> Void)?

    public var isActive: Bool { model.isActive }

    public init(
        model: QuickCaptureModel = QuickCaptureModel(),
        driver: any QuickCaptureDriver,
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.log = log
        wireDriver()
    }

    /// Pre-warms ScreenCaptureKit display filters in the background when permission is already granted.
    public func warmUp() {
        driver.warmCaptureCache()
    }

    /// Presents the transparent crosshair overlay synchronously (0 ms) and captures the clean desktop
    /// behind Flash in parallel via ScreenCaptureKit so dragging starts instantaneously like macOS ⌘⇧4.
    /// When `instantCopy` is true, releasing a drag selection immediately copies the Retina crop
    /// to the clipboard and closes without showing annotation toolbars.
    public func start(instantCopy: Bool = false) {
        guard !model.isActive else { return }
        hideLauncher?()

        guard driver.hasScreenRecordingPermission() else {
            log?.write(.info, "quick_capture action=missing_permission")
            if let onMissingScreenRecording {
                onMissingScreenRecording()
            } else {
                driver.requestScreenRecordingPermission()
            }
            return
        }

        captureToken &+= 1
        let token = captureToken
        currentCapture = nil
        pendingAction = nil

        if let geometry = driver.activeDisplayGeometry() {
            model.start(canvasSize: geometry.screenFrame.size, instantCopy: instantCopy)
            let snap = model.snapshot()
            driver.showOverlay(screenFrame: geometry.screenFrame, frozenImage: nil, snapshot: snap)
            log?.write(
                .info,
                "quick_capture action=started instant=\(instantCopy ? 1 : 0) w=\(Int(geometry.screenFrame.width)) h=\(Int(geometry.screenFrame.height))"
            )
        }

        driver.captureActiveDisplay { [weak self] capture in
            guard let self, self.captureToken == token else { return }
            guard let capture else {
                self.stop()
                self.log?.write(.error, "quick_capture action=capture_failed")
                self.onStatus?("Couldn't capture the screen.")
                return
            }
            self.currentCapture = capture
            if !self.model.isActive {
                self.model.start(canvasSize: capture.screenFrame.size, instantCopy: instantCopy)
                let snap = self.model.snapshot()
                self.driver.showOverlay(screenFrame: capture.screenFrame, frozenImage: capture.image, snapshot: snap)
                self.log?.write(
                    .info,
                    "quick_capture action=started instant=\(instantCopy ? 1 : 0) w=\(Int(capture.screenFrame.width)) h=\(Int(capture.screenFrame.height))"
                )
            } else {
                self.driver.updateOverlay(frozenImage: capture.image, snapshot: self.model.snapshot())
            }
            if let deferred = self.pendingAction {
                self.pendingAction = nil
                self.perform(deferred)
            }
        }
    }

    /// Cancels the overlay immediately and releases the frozen image buffer and panel.
    public func stop() {
        captureToken &+= 1
        pendingAction = nil
        model.stop()
        currentCapture = nil
        driver.tearDownOverlay()
    }

    public func perform(_ action: QuickCaptureActionButton) {
        switch action {
        case .close:
            log?.write(.info, "quick_capture action=cancelled")
            stop()
        case .copy:
            if currentCapture == nil {
                pendingAction = .copy
                return
            }
            exportCopy()
        case .save:
            if currentCapture == nil {
                pendingAction = .save
                return
            }
            exportSave()
        case .pin:
            if currentCapture == nil {
                pendingAction = .pin
                return
            }
            exportPin()
        case .ocr:
            if currentCapture == nil {
                pendingAction = .ocr
                return
            }
            exportOCR()
        }
    }

    public func shutdown() {
        stop()
        clearDriverCallbacks()
        onStatus = nil
        onMissingScreenRecording = nil
        hideLauncher = nil
    }

    // MARK: - Export Actions

    private func renderCurrentSelection(includeAnnotations: Bool = true) -> (
        image: CGImage, png: Data, logicalSize: CGSize
    )? {
        guard let capture = currentCapture,
            let selection = model.selection,
            selection.width >= 1,
            selection.height >= 1
        else { return nil }
        guard
            let rendered = QuickCaptureRenderer.render(
                fullImage: capture.image,
                canvasSize: capture.screenFrame.size,
                selection: selection,
                annotations: includeAnnotations ? model.annotations : []
            ),
            let png = QuickCaptureRenderer.encodePNG(rendered)
        else { return nil }
        return (rendered, png, selection.size)
    }

    private func exportCopy() {
        guard let rendered = renderCurrentSelection() else { return }
        let ok = driver.copyPNGToClipboard(rendered.png, image: rendered.image)
        let w = rendered.image.width
        let h = rendered.image.height
        let count = model.annotations.count
        stop()
        log?.write(.info, "quick_capture action=copy ok=\(ok ? 1 : 0) w=\(w) h=\(h) annotations=\(count)")
        onStatus?(ok ? "Screenshot copied (\(w)×\(h))" : "Couldn't copy screenshot.")
    }

    private func exportSave() {
        guard let rendered = renderCurrentSelection() else { return }
        let w = rendered.image.width
        let h = rendered.image.height
        let count = model.annotations.count
        let fileName = Self.suggestedFileName()
        stop()
        let saved = driver.savePNGWithPanel(rendered.png, suggestedFileName: fileName)
        log?.write(.info, "quick_capture action=save saved=\(saved ? 1 : 0) w=\(w) h=\(h) annotations=\(count)")
        if saved {
            onStatus?("Screenshot saved (\(w)×\(h))")
        }
    }

    private func exportPin() {
        guard let rendered = renderCurrentSelection() else { return }
        let w = rendered.image.width
        let h = rendered.image.height
        let count = model.annotations.count
        stop()
        driver.pinImage(rendered.image, logicalSize: rendered.logicalSize)
        log?.write(.info, "quick_capture action=pin w=\(w) h=\(h) annotations=\(count)")
        onStatus?("Screenshot pinned (\(w)×\(h))")
    }

    private func exportOCR() {
        guard let cleanCrop = renderCurrentSelection(includeAnnotations: false) else { return }
        let w = cleanCrop.image.width
        let h = cleanCrop.image.height
        stop()
        onStatus?("Reading text…")
        driver.recognizeText(image: cleanCrop.image, pngData: cleanCrop.png) { [weak self] lines in
            guard let self else { return }
            guard !lines.isEmpty else {
                self.log?.write(.info, "quick_capture action=ocr lines=0 w=\(w) h=\(h)")
                self.onStatus?("No text found in that area.")
                return
            }
            let joined = lines.joined(separator: "\n")
            let ok = self.driver.copyTextToClipboard(joined)
            self.log?.write(.info, "quick_capture action=ocr ok=\(ok ? 1 : 0) lines=\(lines.count) w=\(w) h=\(h)")
            let noun = lines.count == 1 ? "line" : "lines"
            self.onStatus?(ok ? "Copied \(lines.count) \(noun) of text" : "Couldn't copy text.")
        }
    }

    public static func suggestedFileName(date: Date = Date()) -> String {
        let fmt = DateFormatter()
        fmt.locale = Locale(identifier: "en_US_POSIX")
        fmt.dateFormat = "yyyy-MM-dd 'at' HH.mm.ss"
        return "Screenshot \(fmt.string(from: date)).png"
    }

    // MARK: - Driver Wiring

    private func pushUpdate() {
        guard model.isActive else { return }
        driver.updateOverlay(frozenImage: currentCapture?.image, snapshot: model.snapshot())
    }

    private func wireDriver() {
        driver.onBeginSelection = { [weak self] pt in
            self?.model.beginSelection(at: pt)
            self?.pushUpdate()
        }
        driver.onUpdateSelection = { [weak self] pt in
            self?.model.updateSelection(to: pt)
            self?.pushUpdate()
        }
        driver.onEndSelection = { [weak self] in
            guard let self else { return }
            self.model.endSelection()
            if self.model.instantCopy, self.model.selection != nil {
                self.perform(.copy)
                return
            }
            self.pushUpdate()
        }
        driver.onSelectFullScreen = { [weak self] in
            guard let self else { return }
            self.model.selectFullScreen()
            if self.model.instantCopy, self.model.selection != nil {
                self.perform(.copy)
                return
            }
            self.pushUpdate()
        }
        driver.onMoveSelection = { [weak self] delta in
            self?.model.moveSelection(by: delta)
            self?.pushUpdate()
        }
        driver.onResizeSelection = { [weak self] handle, pt in
            self?.model.resizeSelection(handle: handle, to: pt)
            self?.pushUpdate()
        }
        driver.onSelectTool = { [weak self] tool in
            self?.model.selectTool(tool)
            self?.pushUpdate()
        }
        driver.onToggleColorPicker = { [weak self] in
            self?.model.toggleColorPicker()
            self?.pushUpdate()
        }
        driver.onSelectInk = { [weak self] ink in
            self?.model.selectInk(ink)
            self?.pushUpdate()
        }
        driver.onCycleInk = { [weak self] in
            guard let self else { return }
            self.model.selectInk(self.model.ink.next())
            self.pushUpdate()
        }
        driver.onAdjustThickness = { [weak self] delta in
            _ = self?.model.adjustThickness(delta: delta)
            self?.pushUpdate()
        }
        driver.onBeginAnnotation = { [weak self] pt in
            self?.model.beginAnnotation(at: pt)
            self?.pushUpdate()
        }
        driver.onContinueAnnotation = { [weak self] pt, snap in
            self?.model.continueAnnotation(to: pt, snapAngle: snap)
            self?.pushUpdate()
        }
        driver.onEndAnnotation = { [weak self] in
            self?.model.endAnnotation()
            self?.pushUpdate()
        }
        driver.onCommitText = { [weak self] text, pt in
            self?.model.addTextAnnotation(text, at: pt)
            self?.pushUpdate()
        }
        driver.onUndo = { [weak self] in
            _ = self?.model.undo()
            self?.pushUpdate()
        }
        driver.onRedo = { [weak self] in
            _ = self?.model.redo()
            self?.pushUpdate()
        }
        driver.onAction = { [weak self] action in
            self?.perform(action)
        }
    }

    private func clearDriverCallbacks() {
        driver.onBeginSelection = nil
        driver.onUpdateSelection = nil
        driver.onEndSelection = nil
        driver.onSelectFullScreen = nil
        driver.onMoveSelection = nil
        driver.onResizeSelection = nil
        driver.onSelectTool = nil
        driver.onToggleColorPicker = nil
        driver.onSelectInk = nil
        driver.onCycleInk = nil
        driver.onAdjustThickness = nil
        driver.onBeginAnnotation = nil
        driver.onContinueAnnotation = nil
        driver.onEndAnnotation = nil
        driver.onCommitText = nil
        driver.onUndo = nil
        driver.onRedo = nil
        driver.onAction = nil
    }
}
