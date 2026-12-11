import AppKit
import CoreGraphics
import FlashCore
import Foundation
import ScreenCaptureKit
import UniformTypeIdentifiers
import Vision

/// Synchronous active display geometry read via `NSScreen` so the transparent crosshair overlay
/// opens on the exact keypress turn (0 ms) before `ScreenCaptureKit` completes its frame capture.
public struct QuickCaptureDisplayGeometry: Sendable, Equatable {
    public let screenFrame: NSRect
    public let scale: CGFloat

    public init(screenFrame: NSRect, scale: CGFloat) {
        self.screenFrame = screenFrame
        self.scale = scale
    }
}

/// Frozen Retina display snapshot returned by `QuickCaptureDriver.captureActiveDisplay`.
public struct QuickCaptureDisplayCapture: @unchecked Sendable {
    public let image: CGImage
    public let screenFrame: NSRect
    public let scale: CGFloat

    public init(image: CGImage, screenFrame: NSRect, scale: CGFloat) {
        self.image = image
        self.screenFrame = screenFrame
        self.scale = scale
    }
}

/// Platform boundary for Screen Recording preflight, ScreenCaptureKit active-display freeze,
/// overlay presentation, clipboard/file/pin/OCR outputs, and zero-resource teardown.
@MainActor
public protocol QuickCaptureDriver: AnyObject {
    var isShown: Bool { get }
    var onBeginSelection: (@MainActor (CGPoint) -> Void)? { get set }
    var onUpdateSelection: (@MainActor (CGPoint) -> Void)? { get set }
    var onEndSelection: (@MainActor () -> Void)? { get set }
    var onSelectFullScreen: (@MainActor () -> Void)? { get set }
    var onMoveSelection: (@MainActor (CGPoint) -> Void)? { get set }
    var onResizeSelection: (@MainActor (QuickCaptureHandle, CGPoint) -> Void)? { get set }
    var onSelectTool: (@MainActor (QuickCaptureTool) -> Void)? { get set }
    var onToggleColorPicker: (@MainActor () -> Void)? { get set }
    var onSelectInk: (@MainActor (QuickCaptureInk) -> Void)? { get set }
    var onCycleInk: (@MainActor () -> Void)? { get set }
    var onAdjustThickness: (@MainActor (CGFloat) -> Void)? { get set }
    var onBeginAnnotation: (@MainActor (CGPoint) -> Void)? { get set }
    var onContinueAnnotation: (@MainActor (CGPoint, Bool) -> Void)? { get set }
    var onEndAnnotation: (@MainActor () -> Void)? { get set }
    var onCommitText: (@MainActor (String, CGPoint) -> Void)? { get set }
    var onUndo: (@MainActor () -> Void)? { get set }
    var onRedo: (@MainActor () -> Void)? { get set }
    var onAction: (@MainActor (QuickCaptureActionButton) -> Void)? { get set }

    func hasScreenRecordingPermission() -> Bool
    func requestScreenRecordingPermission()
    func activeDisplayGeometry() -> QuickCaptureDisplayGeometry?
    func warmCaptureCache()
    func captureActiveDisplay(completion: @escaping @MainActor (QuickCaptureDisplayCapture?) -> Void)
    func showOverlay(screenFrame: NSRect, frozenImage: CGImage?, snapshot: QuickCaptureSnapshot)
    func updateOverlay(frozenImage: CGImage?, snapshot: QuickCaptureSnapshot)
    func tearDownOverlay()
    func copyPNGToClipboard(_ pngData: Data, image: CGImage) -> Bool
    func savePNGWithPanel(_ pngData: Data, suggestedFileName: String) -> Bool
    func recognizeText(image: CGImage, pngData: Data, completion: @escaping @MainActor ([String]) -> Void)
    func copyTextToClipboard(_ text: String) -> Bool
    func pinImage(_ image: CGImage, logicalSize: CGSize)
}

/// Live macOS driver using `ScreenCaptureKit`, `NSPasteboard`, `NSSavePanel`, `VisionTextRecognizer`,
/// and Flash's `PinOverlayController`. Holds zero panels/timers while idle.
@MainActor
public final class LiveQuickCaptureDriver: QuickCaptureDriver {
    private let screenAccess: any ScreenCaptureAccess
    private let recognizer: (any TextRecognizing)?
    private let onPinImageHandler: @MainActor (NSImage) -> Void
    private let ordersOnScreen: Bool
    private let ocrQueue = DispatchQueue(label: "com.flash.quickcapture.ocr", qos: .userInitiated)
    private var panel: QuickCaptureOverlayPanel?
    private let filterCache = DisplayFilterCache()
    private var screenObserver: NSObjectProtocol?

    public var isShown: Bool { panel?.isShown == true }

    public var onBeginSelection: (@MainActor (CGPoint) -> Void)?
    public var onUpdateSelection: (@MainActor (CGPoint) -> Void)?
    public var onEndSelection: (@MainActor () -> Void)?
    public var onSelectFullScreen: (@MainActor () -> Void)?
    public var onMoveSelection: (@MainActor (CGPoint) -> Void)?
    public var onResizeSelection: (@MainActor (QuickCaptureHandle, CGPoint) -> Void)?
    public var onSelectTool: (@MainActor (QuickCaptureTool) -> Void)?
    public var onToggleColorPicker: (@MainActor () -> Void)?
    public var onSelectInk: (@MainActor (QuickCaptureInk) -> Void)?
    public var onCycleInk: (@MainActor () -> Void)?
    public var onAdjustThickness: (@MainActor (CGFloat) -> Void)?
    public var onBeginAnnotation: (@MainActor (CGPoint) -> Void)?
    public var onContinueAnnotation: (@MainActor (CGPoint, Bool) -> Void)?
    public var onEndAnnotation: (@MainActor () -> Void)?
    public var onCommitText: (@MainActor (String, CGPoint) -> Void)?
    public var onUndo: (@MainActor () -> Void)?
    public var onRedo: (@MainActor () -> Void)?
    public var onAction: (@MainActor (QuickCaptureActionButton) -> Void)?

    public init(
        screenAccess: any ScreenCaptureAccess = SystemScreenCaptureAccess(),
        recognizer: (any TextRecognizing)? = nil,
        ordersOnScreen: Bool = true,
        onPinImage: @escaping @MainActor (NSImage) -> Void = { _ in }
    ) {
        self.screenAccess = screenAccess
        self.recognizer = recognizer
        self.ordersOnScreen = ordersOnScreen
        self.onPinImageHandler = onPinImage
        let cache = self.filterCache
        self.screenObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: .main
        ) { _ in
            Task { await cache.invalidateAll() }
        }
    }

    public func hasScreenRecordingPermission() -> Bool {
        screenAccess.isGranted
    }

    public func requestScreenRecordingPermission() {
        _ = screenAccess.request()
        _ = NSWorkspace.shared.open(QuickCaptureMetrics.screenRecordingSettingsURL)
    }

    public func activeDisplayGeometry() -> QuickCaptureDisplayGeometry? {
        guard let screen = Self.activeScreen() else { return nil }
        return QuickCaptureDisplayGeometry(
            screenFrame: screen.frame,
            scale: max(1.0, screen.backingScaleFactor)
        )
    }

    /// Pre-warms the `SCContentFilter` cache off the main thread when Screen Recording is already
    /// granted, removing the ~200 ms cold `SCShareableContent` enumeration from the first capture.
    public func warmCaptureCache() {
        guard screenAccess.isGranted else { return }
        let selfPID = ProcessInfo.processInfo.processIdentifier
        let cache = self.filterCache
        Task.detached(priority: .utility) {
            await cache.warm(selfPID: selfPID)
        }
    }

    public func captureActiveDisplay(completion: @escaping @MainActor (QuickCaptureDisplayCapture?) -> Void) {
        let screen = Self.activeScreen()
        guard let screen else {
            completion(nil)
            return
        }
        let frame = screen.frame
        let scale = max(1.0, screen.backingScaleFactor)
        let displayID = (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
        let selfPID = ProcessInfo.processInfo.processIdentifier
        let cache = self.filterCache

        Task(priority: .userInitiated) {
            let captured = await Self.captureDisplayImage(
                displayID: displayID,
                logicalSize: frame.size,
                scale: scale,
                selfPID: selfPID,
                cache: cache
            )
            await MainActor.run {
                guard let image = captured else {
                    completion(nil)
                    return
                }
                completion(QuickCaptureDisplayCapture(image: image, screenFrame: frame, scale: scale))
            }
        }
    }

    public func showOverlay(screenFrame: NSRect, frozenImage: CGImage?, snapshot: QuickCaptureSnapshot) {
        tearDownOverlay()
        let overlay = QuickCaptureOverlayPanel(
            contentRect: screenFrame,
            frozenImage: frozenImage,
            snapshot: snapshot,
            ordersOnScreen: ordersOnScreen
        )
        wireCallbacks(on: overlay)
        panel = overlay
        overlay.present(frozenImage: frozenImage, snapshot: snapshot)
    }

    public func updateOverlay(frozenImage: CGImage?, snapshot: QuickCaptureSnapshot) {
        panel?.refresh(frozenImage: frozenImage, snapshot: snapshot)
    }

    public func tearDownOverlay() {
        panel?.tearDown()
        panel = nil
    }

    public func copyPNGToClipboard(_ pngData: Data, image: CGImage) -> Bool {
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.declareTypes([.png, .tiff], owner: nil)
        let pngOK = pb.setData(pngData, forType: .png)
        if let tiff = NSBitmapImageRep(cgImage: image).tiffRepresentation {
            _ = pb.setData(tiff, forType: .tiff)
        }
        return pngOK
    }

    public func savePNGWithPanel(_ pngData: Data, suggestedFileName: String) -> Bool {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.png]
        panel.nameFieldStringValue = suggestedFileName
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        if let desktop = FileManager.default.urls(for: .desktopDirectory, in: .userDomainMask).first {
            panel.directoryURL = desktop
        }
        NSApp.activate(ignoringOtherApps: true)
        guard panel.runModal() == .OK, let url = panel.url else { return false }
        do {
            try pngData.write(to: url, options: .atomic)
            return true
        } catch {
            return false
        }
    }

    public func recognizeText(image: CGImage, pngData: Data, completion: @escaping @MainActor ([String]) -> Void) {
        let customRecognizer = self.recognizer
        ocrQueue.async {
            if let customRecognizer {
                let tempURL = FileManager.default.temporaryDirectory
                    .appendingPathComponent("flash-quickcapture-ocr-\(UUID().uuidString).png")
                defer { try? FileManager.default.removeItem(at: tempURL) }
                guard (try? pngData.write(to: tempURL, options: .atomic)) != nil else {
                    Task { @MainActor in completion([]) }
                    return
                }
                _ = chmod(tempURL.path(percentEncoded: false), 0o600)
                let result = customRecognizer.recognize(tempURL, level: .accurate)
                let lines: [String]
                switch result {
                case .read(let recognized): lines = recognized
                case .notRead: lines = []
                }
                Task { @MainActor in completion(lines) }
                return
            }

            let lines = Self.recognizeTextInMemory(cgImage: image)
            Task { @MainActor in completion(lines) }
        }
    }

    private nonisolated static func recognizeTextInMemory(cgImage: CGImage) -> [String] {
        let request = VNRecognizeTextRequest()
        request.recognitionLevel = .accurate
        request.usesLanguageCorrection = true
        // Explicit preferred languages avoid macOS Vision's 30-50s all-language auto-detection stall
        // while keeping full Turkish + English diacritic accuracy (~80 ms on Retina crops).
        request.automaticallyDetectsLanguage = false
        let supported = (try? request.supportedRecognitionLanguages()) ?? []
        var preferred = Locale.preferredLanguages
        if !preferred.contains(where: { $0.lowercased().hasPrefix("tr") }) {
            preferred.append("tr-TR")
        }
        if !preferred.contains(where: { $0.lowercased().hasPrefix("en") }) {
            preferred.append("en-US")
        }
        let chosen = VisionTextRecognizer.preferredSupportedLanguages(
            preferred: preferred,
            supported: supported
        )
        if !chosen.isEmpty {
            request.recognitionLanguages = chosen
        }
        let handler = VNImageRequestHandler(cgImage: cgImage, orientation: .up, options: [:])
        do {
            try handler.perform([request])
        } catch {
            return []
        }
        let boxes: [TextObservationBox] = (request.results ?? []).compactMap { obs in
            guard let text = obs.topCandidates(1).first?.string else { return nil }
            return TextObservationBox(text: text, boundingBox: obs.boundingBox)
        }
        return VisionTextRecognizer.orderObservations(boxes)
    }

    public func copyTextToClipboard(_ text: String) -> Bool {
        let pb = NSPasteboard.general
        pb.clearContents()
        return pb.setString(text, forType: .string)
    }

    public func pinImage(_ image: CGImage, logicalSize: CGSize) {
        let nsImage = NSImage(cgImage: image, size: logicalSize)
        onPinImageHandler(nsImage)
    }

    private func wireCallbacks(on overlay: QuickCaptureOverlayPanel) {
        overlay.onSelectFullScreen = { [weak self] in self?.onSelectFullScreen?() }
        overlay.onNudgeSelection = { [weak self] d in self?.onMoveSelection?(d) }
        overlay.onSelectTool = { [weak self] t in self?.onSelectTool?(t) }
        overlay.onCycleInk = { [weak self] in self?.onCycleInk?() }
        overlay.onAdjustThickness = { [weak self] d in self?.onAdjustThickness?(d) }
        overlay.onUndo = { [weak self] in self?.onUndo?() }
        overlay.onRedo = { [weak self] in self?.onRedo?() }
        overlay.onAction = { [weak self] a in self?.onAction?(a) }

        let view = overlay.canvasView
        view.onBeginSelection = { [weak self] p in self?.onBeginSelection?(p) }
        view.onUpdateSelection = { [weak self] p in self?.onUpdateSelection?(p) }
        view.onEndSelection = { [weak self] in self?.onEndSelection?() }
        view.onMoveSelection = { [weak self] d in self?.onMoveSelection?(d) }
        view.onResizeSelection = { [weak self] h, p in self?.onResizeSelection?(h, p) }
        view.onSelectTool = { [weak self] t in self?.onSelectTool?(t) }
        view.onToggleColorPicker = { [weak self] in self?.onToggleColorPicker?() }
        view.onSelectInk = { [weak self] i in self?.onSelectInk?(i) }
        view.onAdjustThickness = { [weak self] d in self?.onAdjustThickness?(d) }
        view.onBeginAnnotation = { [weak self] p in self?.onBeginAnnotation?(p) }
        view.onContinueAnnotation = { [weak self] p, snap in self?.onContinueAnnotation?(p, snap) }
        view.onEndAnnotation = { [weak self] in self?.onEndAnnotation?() }
        view.onCommitText = { [weak self] t, p in self?.onCommitText?(t, p) }
        view.onUndo = { [weak self] in self?.onUndo?() }
        view.onRedo = { [weak self] in self?.onRedo?() }
        view.onAction = { [weak self] a in self?.onAction?(a) }
    }

    private static func activeScreen() -> NSScreen? {
        let mouse = NSEvent.mouseLocation
        return NSScreen.screens.first(where: { $0.frame.contains(mouse) }) ?? NSScreen.main ?? NSScreen.screens.first
    }

    private nonisolated static func captureDisplayImage(
        displayID: CGDirectDisplayID?,
        logicalSize: CGSize,
        scale: CGFloat,
        selfPID: pid_t,
        cache: DisplayFilterCache
    ) async -> CGImage? {
        await cache.captureImage(
            displayID: displayID,
            width: max(1, Int((logicalSize.width * scale).rounded())),
            height: max(1, Int((logicalSize.height * scale).rounded())),
            selfPID: selfPID
        )
    }
}

/// Actor caching per-display `SCContentFilter` objects so repeated captures bypass the slow
/// `SCShareableContent` XPC enumeration; invalidated automatically on display configuration changes.
private actor DisplayFilterCache {
    private var filters: [CGDirectDisplayID: SCContentFilter] = [:]
    private var defaultFilter: SCContentFilter?

    func invalidateAll() {
        filters.removeAll()
        defaultFilter = nil
    }

    func warm(selfPID: pid_t) async {
        _ = await refreshFilter(for: nil, selfPID: selfPID)
    }

    func captureImage(
        displayID: CGDirectDisplayID?,
        width: Int,
        height: Int,
        selfPID: pid_t
    ) async -> CGImage? {
        let config = SCStreamConfiguration()
        config.showsCursor = false
        config.width = width
        config.height = height

        // Fast path: reuse cached SCContentFilter (skips ~200 ms SCShareableContent enumeration).
        if let cached = filter(for: displayID),
            let img = try? await SCScreenshotManager.captureImage(contentFilter: cached, configuration: config)
        {
            return img
        }

        // Fallback / cold path: enumerate once, refresh cache, and capture.
        guard let fresh = await refreshFilter(for: displayID, selfPID: selfPID) else {
            return nil
        }
        return try? await SCScreenshotManager.captureImage(contentFilter: fresh, configuration: config)
    }

    private func filter(for displayID: CGDirectDisplayID?) -> SCContentFilter? {
        if let displayID {
            return filters[displayID] ?? defaultFilter
        }
        return defaultFilter
    }

    private func refreshFilter(for displayID: CGDirectDisplayID?, selfPID: pid_t) async -> SCContentFilter? {
        guard let content = try? await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        else { return nil }
        let flashApps = content.applications.filter { $0.processID == selfPID }
        filters.removeAll()
        for display in content.displays {
            filters[display.displayID] = SCContentFilter(
                display: display,
                excludingApplications: flashApps,
                exceptingWindows: []
            )
        }
        defaultFilter = content.displays.first.flatMap { filters[$0.displayID] }
        return filter(for: displayID)
    }
}

/// Recording/test driver that touches zero displays, pasteboards, or TCC dialogs.
@MainActor
public final class RecordingQuickCaptureDriver: QuickCaptureDriver {
    public var permissionGranted = true
    public var syntheticCapture: QuickCaptureDisplayCapture?
    /// When true, `captureActiveDisplay` holds its completion until `deliverPendingCapture()` runs,
    /// allowing tests to verify 0 ms instant overlay presentation while capture is still in flight.
    public var defersCaptureCompletion = false
    private var pendingCaptureCompletion: (@MainActor (QuickCaptureDisplayCapture?) -> Void)?
    public private(set) var isShown = false
    public private(set) var lastShownFrozenImageIsNil = false
    public private(set) var lastSnapshot: QuickCaptureSnapshot?
    public private(set) var copiedPNGBytes = 0
    public private(set) var savedFileNames: [String] = []
    public private(set) var pinnedSizes: [CGSize] = []
    public private(set) var copiedTexts: [String] = []
    public var stubbedOCRLines: [String] = []

    public var onBeginSelection: (@MainActor (CGPoint) -> Void)?
    public var onUpdateSelection: (@MainActor (CGPoint) -> Void)?
    public var onEndSelection: (@MainActor () -> Void)?
    public var onSelectFullScreen: (@MainActor () -> Void)?
    public var onMoveSelection: (@MainActor (CGPoint) -> Void)?
    public var onResizeSelection: (@MainActor (QuickCaptureHandle, CGPoint) -> Void)?
    public var onSelectTool: (@MainActor (QuickCaptureTool) -> Void)?
    public var onToggleColorPicker: (@MainActor () -> Void)?
    public var onSelectInk: (@MainActor (QuickCaptureInk) -> Void)?
    public var onCycleInk: (@MainActor () -> Void)?
    public var onAdjustThickness: (@MainActor (CGFloat) -> Void)?
    public var onBeginAnnotation: (@MainActor (CGPoint) -> Void)?
    public var onContinueAnnotation: (@MainActor (CGPoint, Bool) -> Void)?
    public var onEndAnnotation: (@MainActor () -> Void)?
    public var onCommitText: (@MainActor (String, CGPoint) -> Void)?
    public var onUndo: (@MainActor () -> Void)?
    public var onRedo: (@MainActor () -> Void)?
    public var onAction: (@MainActor (QuickCaptureActionButton) -> Void)?

    public init() {}

    public func hasScreenRecordingPermission() -> Bool { permissionGranted }
    public func requestScreenRecordingPermission() {}
    public func warmCaptureCache() {}

    public func activeDisplayGeometry() -> QuickCaptureDisplayGeometry? {
        guard let synthetic = syntheticCapture else { return nil }
        return QuickCaptureDisplayGeometry(screenFrame: synthetic.screenFrame, scale: synthetic.scale)
    }

    public func captureActiveDisplay(completion: @escaping @MainActor (QuickCaptureDisplayCapture?) -> Void) {
        if defersCaptureCompletion {
            pendingCaptureCompletion = completion
        } else {
            completion(syntheticCapture)
        }
    }

    public func deliverPendingCapture(_ capture: QuickCaptureDisplayCapture? = nil) {
        let cb = pendingCaptureCompletion
        pendingCaptureCompletion = nil
        cb?(capture ?? syntheticCapture)
    }

    public func showOverlay(screenFrame: NSRect, frozenImage: CGImage?, snapshot: QuickCaptureSnapshot) {
        isShown = true
        lastShownFrozenImageIsNil = (frozenImage == nil)
        lastSnapshot = snapshot
    }

    public func updateOverlay(frozenImage: CGImage?, snapshot: QuickCaptureSnapshot) {
        lastSnapshot = snapshot
    }

    public func tearDownOverlay() {
        isShown = false
    }

    public func copyPNGToClipboard(_ pngData: Data, image: CGImage) -> Bool {
        copiedPNGBytes = pngData.count
        return true
    }

    public func savePNGWithPanel(_ pngData: Data, suggestedFileName: String) -> Bool {
        savedFileNames.append(suggestedFileName)
        return true
    }

    public func recognizeText(image: CGImage, pngData: Data, completion: @escaping @MainActor ([String]) -> Void) {
        completion(stubbedOCRLines)
    }

    public func copyTextToClipboard(_ text: String) -> Bool {
        copiedTexts.append(text)
        return true
    }

    public func pinImage(_ image: CGImage, logicalSize: CGSize) {
        pinnedSizes.append(logicalSize)
    }
}
