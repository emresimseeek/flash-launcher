import AppKit
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Platform boundary for acquiring frames (clipboard, file picker, drag-drop, interactive capture),
/// exporting stitched PNGs, and presenting the Space Black Matte HUD panel.
@MainActor
public protocol ScrollStitcherDriver: AnyObject {
    var isShown: Bool { get }
    var onAddClipboard: (@MainActor () -> Void)? { get set }
    var onAddFiles: (@MainActor () -> Void)? { get set }
    var onDropFilePaths: (@MainActor ([String]) -> Void)? { get set }
    var onCaptureAreaFrame: (@MainActor () -> Void)? { get set }
    var onAutoScrollWindow: (@MainActor () -> Void)? { get set }
    var onMoveFrame: (@MainActor (Int, Bool) -> Void)? { get set }
    var onDeleteFrame: (@MainActor (Int) -> Void)? { get set }
    var onSelectIndex: (@MainActor (Int) -> Void)? { get set }
    var onAdjustOverlap: (@MainActor (Int, Int) -> Void)? { get set }
    var onAdjustStickyHeader: (@MainActor (Int) -> Void)? { get set }
    var onAdjustStickyFooter: (@MainActor (Int) -> Void)? { get set }
    var onCopyStitched: (@MainActor () -> Void)? { get set }
    var onSaveStitched: (@MainActor () -> Void)? { get set }
    var onClear: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func readClipboardImage() -> CGImage?
    func chooseImageFilePaths() -> [String]
    func loadImage(atPath path: String) -> CGImage?
    func loadImages(atPaths paths: [String], completion: @escaping @MainActor ([CGImage]) -> Void)
    func computeOverlaps(
        for images: [CGImage],
        stickyHeaderPx: Int,
        stickyFooterPx: Int,
        completion: @escaping @MainActor ([ScrollOverlapMatch]) -> Void
    )
    func captureAreaFrame(completion: @escaping @MainActor (CGImage?) -> Void)
    func captureAutoScrollWindow(
        maxFrames: Int,
        shouldContinue: @escaping @Sendable () -> Bool,
        completion: @escaping @MainActor ([CGImage]) -> Void
    )
    func copyPNGToClipboard(_ image: CGImage) -> Bool
    func savePNGWithPanel(_ image: CGImage, suggestedFileName: String) -> Bool
    func showOrUpdate(snapshot: ScrollStitcherSnapshot)
    func hideOverlay()
    func tearDown()
}

/// Live macOS driver using `ImageIO`, `NSPasteboard`, `NSOpenPanel`, `NSSavePanel`, iCloud
/// `withMaterializationOff` protection, and user-initiated `/usr/sbin/screencapture -i -x -t png`.
@MainActor
public final class LiveScrollStitcherDriver: ScrollStitcherDriver {
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let diskStat: any DiskStat
    private let captureQueue = DispatchQueue(label: "com.flash.scroll-stitcher.capture", qos: .userInitiated)
    private var overlay: ScrollStitcherOverlayPanel?

    /// Exposes the HUD panel for zero-resource lifecycle checks (`nil` while hidden).
    public var hudPanel: ScrollStitcherOverlayPanel? {
        overlay
    }

    public var isShown: Bool {
        overlay?.isShown == true
    }

    public var onAddClipboard: (@MainActor () -> Void)?
    public var onAddFiles: (@MainActor () -> Void)?
    public var onDropFilePaths: (@MainActor ([String]) -> Void)?
    public var onCaptureAreaFrame: (@MainActor () -> Void)?
    public var onAutoScrollWindow: (@MainActor () -> Void)?
    public var onMoveFrame: (@MainActor (Int, Bool) -> Void)?
    public var onDeleteFrame: (@MainActor (Int) -> Void)?
    public var onSelectIndex: (@MainActor (Int) -> Void)?
    public var onAdjustOverlap: (@MainActor (Int, Int) -> Void)?
    public var onAdjustStickyHeader: (@MainActor (Int) -> Void)?
    public var onAdjustStickyFooter: (@MainActor (Int) -> Void)?
    public var onCopyStitched: (@MainActor () -> Void)?
    public var onSaveStitched: (@MainActor () -> Void)?
    public var onClear: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        diskStat: any DiskStat = SystemDiskStat()
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.diskStat = diskStat
    }

    /// Reads a non-concealed, non-transient image from the system pasteboard.
    public func readClipboardImage() -> CGImage? {
        let pasteboard = NSPasteboard.general
        let types = Set((pasteboard.types ?? []).map(\.rawValue))
        if types.contains(ClipMarkers.concealed) || types.contains(ClipMarkers.transient) {
            return nil
        }
        if let pngData = pasteboard.data(forType: .png),
            let image = Self.decodeImage(from: pngData)
        {
            return image
        }
        if let tiffData = pasteboard.data(forType: .tiff),
            let image = Self.decodeImage(from: tiffData)
        {
            return image
        }
        return nil
    }

    public func chooseImageFilePaths() -> [String] {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = true
        panel.allowedContentTypes = [.png, .jpeg, .tiff, .heic]
        panel.prompt = "Add Frames"
        guard panel.runModal() == .OK else { return [] }
        return panel.urls.map { $0.path(percentEncoded: false) }
    }

    /// Loads an image file under `withMaterializationOff` so iCloud dataless stubs are never downloaded.
    public func loadImage(atPath path: String) -> CGImage? {
        Self.loadLocalImage(atPath: path, diskStat: diskStat)
    }

    /// Loads image files off the main actor under `withMaterializationOff` so neither disk I/O nor
    /// iCloud dataless downloads ever stall the UI thread.
    public func loadImages(atPaths paths: [String], completion: @escaping @MainActor ([CGImage]) -> Void) {
        guard !paths.isEmpty else {
            completion([])
            return
        }
        let stat = diskStat
        let requestedPaths = paths
        captureQueue.async {
            let loaded: [CGImage] = withMaterializationOff {
                var images: [CGImage] = []
                images.reserveCapacity(requestedPaths.count)
                for path in requestedPaths {
                    if let image = Self.loadLocalImage(atPath: path, diskStat: stat) {
                        images.append(image)
                    }
                }
                return images
            }
            Task { @MainActor in
                completion(loaded)
            }
        }
    }

    /// Runs `O(H^2)` vertical overlap detection for adjacent frame pairs off the main actor.
    public func computeOverlaps(
        for images: [CGImage],
        stickyHeaderPx: Int,
        stickyFooterPx: Int,
        completion: @escaping @MainActor ([ScrollOverlapMatch]) -> Void
    ) {
        guard images.count > 1 else {
            let single =
                images.isEmpty
                ? []
                : [ScrollOverlapMatch(overlapPx: 0, confidencePercent: ScrollStitcherMetrics.percentScale)]
            completion(single)
            return
        }
        let capturedImages = images
        captureQueue.async {
            let matches = Self.detectAllAdjacentOverlaps(
                images: capturedImages,
                stickyHeaderPx: stickyHeaderPx,
                stickyFooterPx: stickyFooterPx
            )
            Task { @MainActor in
                completion(matches)
            }
        }
    }

    /// Runs interactive `/usr/sbin/screencapture -i -x -t png` to a temporary file, decodes the
    /// resulting `CGImage` under `withMaterializationOff`, and deletes the temporary file immediately.
    public func captureAreaFrame(completion: @escaping @MainActor (CGImage?) -> Void) {
        let tempDir = FileManager.default.temporaryDirectory
        let tempURL = tempDir.appending(path: "flash-stitch-capture-\(UUID().uuidString).png")
        let tempPath = tempURL.path(percentEncoded: false)
        captureQueue.async {
            defer { try? FileManager.default.removeItem(at: tempURL) }
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
            proc.arguments = ["-i", "-x", "-t", "png", tempPath]
            do {
                try proc.run()
                proc.waitUntilExit()
            } catch {
                Task { @MainActor in completion(nil) }
                return
            }
            let image: CGImage? = withMaterializationOff {
                guard proc.terminationStatus == 0,
                    FileManager.default.fileExists(atPath: tempPath),
                    let source = CGImageSourceCreateWithURL(tempURL as CFURL, nil)
                else {
                    return nil
                }
                return CGImageSourceCreateImageAtIndex(source, 0, nil)
            }
            Task { @MainActor in completion(image) }
        }
    }

    /// Hides the HUD briefly, captures the frontmost non-Flash onscreen window while posting
    /// vertical wheel events until the page stops moving or `maxFrames` is reached, then restores
    /// the pointer and hands back the captured frames.
    public func captureAutoScrollWindow(
        maxFrames: Int,
        shouldContinue: @escaping @Sendable () -> Bool,
        completion: @escaping @MainActor ([CGImage]) -> Void
    ) {
        let wasOrdered = ordersOnScreen && overlay?.isShown == true
        if wasOrdered {
            overlay?.orderOut(nil)
        }
        let ownPID = ProcessInfo.processInfo.processIdentifier
        let limit = max(1, min(maxFrames, ScrollStitcherMetrics.maxFrames))
        captureQueue.async {
            usleep(ScrollStitcherMetrics.autoScrollHideDelayUs)
            guard shouldContinue(), let target = Self.frontmostExternalWindow(excludingPID: ownPID) else {
                Task { @MainActor in completion([]) }
                return
            }
            let savedCursor = CGEvent(source: nil)?.location
            let centerPoint = CGPoint(x: target.bounds.midX, y: target.bounds.midY)
            defer {
                if let savedCursor {
                    CGWarpMouseCursorPosition(savedCursor)
                }
            }
            CGWarpMouseCursorPosition(centerPoint)

            var frames: [CGImage] = []
            frames.reserveCapacity(limit)
            for idx in 0..<limit {
                guard shouldContinue() else { break }
                guard let frame = Self.captureSingleWindow(windowID: target.windowID) else {
                    break
                }
                if let previous = frames.last, Self.imagesEffectivelyIdentical(previous, frame) {
                    break
                }
                frames.append(frame)
                if idx + 1 >= limit || !shouldContinue() {
                    break
                }
                Self.postVerticalScroll(deltaPixels: ScrollStitcherMetrics.autoScrollStepPixels)
                usleep(ScrollStitcherMetrics.autoScrollSettleUs)
            }
            Task { @MainActor in completion(frames) }
        }
    }

    private nonisolated static func frontmostExternalWindow(
        excludingPID ownPID: Int32
    ) -> (windowID: CGWindowID, bounds: CGRect)? {
        guard
            let list = CGWindowListCopyWindowInfo(
                [.optionOnScreenOnly, .excludeDesktopElements],
                kCGNullWindowID
            ) as? [[String: Any]]
        else {
            return nil
        }
        let minSide = ScrollStitcherMetrics.autoScrollMinWindowSide
        for info in list {
            guard let layer = info[kCGWindowLayer as String] as? Int, layer == 0,
                let pid = info[kCGWindowOwnerPID as String] as? Int32, pid != ownPID,
                let windowID = info[kCGWindowNumber as String] as? CGWindowID,
                let boundsDict = info[kCGWindowBounds as String] as? NSDictionary,
                let bounds = CGRect(dictionaryRepresentation: boundsDict),
                bounds.width >= minSide, bounds.height >= minSide
            else {
                continue
            }
            return (windowID, bounds)
        }
        return nil
    }

    private nonisolated static func captureSingleWindow(windowID: CGWindowID) -> CGImage? {
        let tempURL = FileManager.default.temporaryDirectory
            .appending(path: "flash-autoscroll-\(UUID().uuidString).png")
        let tempPath = tempURL.path(percentEncoded: false)
        defer { try? FileManager.default.removeItem(at: tempURL) }
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
        proc.arguments = ["-l", "\(windowID)", "-x", "-o", "-t", "png", tempPath]
        do {
            try proc.run()
            proc.waitUntilExit()
        } catch {
            return nil
        }
        return withMaterializationOff {
            guard proc.terminationStatus == 0,
                FileManager.default.fileExists(atPath: tempPath),
                let source = CGImageSourceCreateWithURL(tempURL as CFURL, nil)
            else {
                return nil
            }
            return CGImageSourceCreateImageAtIndex(source, 0, nil)
        }
    }

    private nonisolated static func postVerticalScroll(deltaPixels: Int32) {
        if let event = CGEvent(
            scrollWheelEvent2Source: nil,
            units: .pixel,
            wheelCount: 1,
            wheel1: deltaPixels,
            wheel2: 0,
            wheel3: 0
        ) {
            event.post(tap: .cghidEventTap)
        }
    }

    internal nonisolated static func imagesEffectivelyIdentical(_ lhs: CGImage, _ rhs: CGImage) -> Bool {
        guard lhs.width == rhs.width, lhs.height == rhs.height, lhs.width > 0, lhs.height > 0 else {
            return false
        }
        let grid = ScrollStitcherMetrics.autoScrollSampleGrid
        guard let a = sampleCenterRGBA(lhs, grid: grid),
            let b = sampleCenterRGBA(rhs, grid: grid),
            a.count == b.count, !a.isEmpty
        else {
            return false
        }
        var totalDelta: Double = 0
        let channels = ScrollStitcherMetrics.rgbChannelCount
        let strideBytes = ScrollStitcherMetrics.bytesPerPixel
        let pixelCount = a.count / strideBytes
        for px in 0..<pixelCount {
            let base = px * strideBytes
            for c in 0..<channels {
                totalDelta += abs(Double(a[base + c]) - Double(b[base + c]))
            }
        }
        let meanDelta = totalDelta / Double(max(1, pixelCount * channels))
        return meanDelta <= ScrollStitcherMetrics.autoScrollBottomMatchMaxDelta
    }

    private nonisolated static func sampleCenterRGBA(_ image: CGImage, grid: Int) -> [UInt8]? {
        let inset = ScrollStitcherMetrics.autoScrollBandInsetFraction
        let cropRect = CGRect(
            x: Double(image.width) * inset,
            y: Double(image.height) * inset,
            width: max(1, Double(image.width) * (1.0 - inset * 2.0)),
            height: max(1, Double(image.height) * (1.0 - inset * 2.0))
        ).integral
        let target = image.cropping(to: cropRect) ?? image
        let bytesPerRow = grid * ScrollStitcherMetrics.bytesPerPixel
        var buffer = [UInt8](repeating: 0, count: grid * bytesPerRow)
        guard
            let ctx = CGContext(
                data: &buffer,
                width: grid,
                height: grid,
                bitsPerComponent: ScrollStitcherMetrics.bitsPerComponent,
                bytesPerRow: bytesPerRow,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )
        else {
            return nil
        }
        ctx.interpolationQuality = .low
        ctx.draw(target, in: CGRect(x: 0, y: 0, width: grid, height: grid))
        return buffer
    }

    public func copyPNGToClipboard(_ image: CGImage) -> Bool {
        guard let pngData = ScrollStitcherEngine.encodePNGData(image) else {
            return false
        }
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        return pasteboard.setData(pngData, forType: .png)
    }

    public func savePNGWithPanel(_ image: CGImage, suggestedFileName: String) -> Bool {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.png]
        panel.canCreateDirectories = true
        panel.nameFieldStringValue = suggestedFileName
        panel.prompt = "Save Stitched PNG"
        guard panel.runModal() == .OK, let destinationURL = panel.url else {
            return false
        }
        return ScrollStitcherEngine.writePNG(image, to: destinationURL)
    }

    public func showOrUpdate(snapshot: ScrollStitcherSnapshot) {
        let hud: ScrollStitcherOverlayPanel
        if let existing = overlay {
            hud = existing
        } else {
            let created = ScrollStitcherOverlayPanel(
                screenFrameProvider: screenFrameProvider,
                ordersOnScreen: ordersOnScreen
            )
            created.onAddClipboard = { [weak self] in self?.onAddClipboard?() }
            created.onAddFiles = { [weak self] in self?.onAddFiles?() }
            created.onDropFilePaths = { [weak self] paths in self?.onDropFilePaths?(paths) }
            created.onCaptureAreaFrame = { [weak self] in self?.onCaptureAreaFrame?() }
            created.onAutoScrollWindow = { [weak self] in self?.onAutoScrollWindow?() }
            created.onMoveFrame = { [weak self] idx, up in self?.onMoveFrame?(idx, up) }
            created.onDeleteFrame = { [weak self] idx in self?.onDeleteFrame?(idx) }
            created.onSelectIndex = { [weak self] idx in self?.onSelectIndex?(idx) }
            created.onAdjustOverlap = { [weak self] idx, delta in self?.onAdjustOverlap?(idx, delta) }
            created.onAdjustStickyHeader = { [weak self] delta in self?.onAdjustStickyHeader?(delta) }
            created.onAdjustStickyFooter = { [weak self] delta in self?.onAdjustStickyFooter?(delta) }
            created.onCopyStitched = { [weak self] in self?.onCopyStitched?() }
            created.onSaveStitched = { [weak self] in self?.onSaveStitched?() }
            created.onClear = { [weak self] in self?.onClear?() }
            created.onClose = { [weak self] in self?.onClose?() }
            overlay = created
            hud = created
        }
        hud.showOrUpdate(snapshot: snapshot)
    }

    public func hideOverlay() {
        overlay?.hidePanel()
        overlay?.close()
        overlay = nil
    }

    public func tearDown() {
        hideOverlay()
    }

    private nonisolated static func loadLocalImage(atPath path: String, diskStat: any DiskStat) -> CGImage? {
        withMaterializationOff {
            guard let stat = diskStat.lstat(path),
                !stat.isDataless,
                !stat.isDirectory
            else {
                return nil
            }
            let url = URL(fileURLWithPath: path)
            guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else {
                return nil
            }
            return CGImageSourceCreateImageAtIndex(source, 0, nil)
        }
    }

    internal nonisolated static func detectAllAdjacentOverlaps(
        images: [CGImage],
        stickyHeaderPx: Int,
        stickyFooterPx: Int
    ) -> [ScrollOverlapMatch] {
        guard !images.isEmpty else { return [] }
        var matches: [ScrollOverlapMatch] = [
            ScrollOverlapMatch(overlapPx: 0, confidencePercent: ScrollStitcherMetrics.percentScale)
        ]
        matches.reserveCapacity(images.count)
        for idx in 1..<images.count {
            matches.append(
                ScrollStitcherEngine.detectVerticalOverlap(
                    top: images[idx - 1],
                    bottom: images[idx],
                    stickyHeaderPx: stickyHeaderPx,
                    stickyFooterPx: stickyFooterPx
                )
            )
        }
        return matches
    }

    private static func decodeImage(from data: Data) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else {
            return nil
        }
        return CGImageSourceCreateImageAtIndex(source, 0, nil)
    }
}

/// Deterministic headless driver for tests and `--system-runner record` runs.
/// Never touches `screencapture`, `NSPasteboard`, `NSOpenPanel`, `NSSavePanel`, or disk.
@MainActor
public final class RecordingScrollStitcherDriver: ScrollStitcherDriver {
    public var stubClipboardImage: CGImage?
    public var stubChosenPaths: [String] = []
    public var stubImagesByPath: [String: CGImage] = [:]
    public var stubCapturedImage: CGImage?
    public var stubAutoScrollImages: [CGImage] = []
    public var allowCopy: Bool = true
    public var allowSave: Bool = true

    public private(set) var isShown: Bool = false
    public private(set) var copiedImages: [CGImage] = []
    public private(set) var savedImages: [(image: CGImage, fileName: String)] = []
    public private(set) var captureCount: Int = 0
    public private(set) var autoScrollCount: Int = 0
    public private(set) var loadBatchCount: Int = 0
    public private(set) var overlapComputeCount: Int = 0
    public private(set) var showCount: Int = 0
    public private(set) var hideCount: Int = 0
    public private(set) var tearDownCount: Int = 0
    public private(set) var lastSnapshot: ScrollStitcherSnapshot?

    public var onAddClipboard: (@MainActor () -> Void)?
    public var onAddFiles: (@MainActor () -> Void)?
    public var onDropFilePaths: (@MainActor ([String]) -> Void)?
    public var onCaptureAreaFrame: (@MainActor () -> Void)?
    public var onAutoScrollWindow: (@MainActor () -> Void)?
    public var onMoveFrame: (@MainActor (Int, Bool) -> Void)?
    public var onDeleteFrame: (@MainActor (Int) -> Void)?
    public var onSelectIndex: (@MainActor (Int) -> Void)?
    public var onAdjustOverlap: (@MainActor (Int, Int) -> Void)?
    public var onAdjustStickyHeader: (@MainActor (Int) -> Void)?
    public var onAdjustStickyFooter: (@MainActor (Int) -> Void)?
    public var onCopyStitched: (@MainActor () -> Void)?
    public var onSaveStitched: (@MainActor () -> Void)?
    public var onClear: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init() {}

    public func readClipboardImage() -> CGImage? {
        stubClipboardImage
    }

    public func chooseImageFilePaths() -> [String] {
        stubChosenPaths
    }

    public func loadImage(atPath path: String) -> CGImage? {
        stubImagesByPath[path]
    }

    public func loadImages(atPaths paths: [String], completion: @escaping @MainActor ([CGImage]) -> Void) {
        loadBatchCount += 1
        let loaded = paths.compactMap { stubImagesByPath[$0] }
        completion(loaded)
    }

    public func computeOverlaps(
        for images: [CGImage],
        stickyHeaderPx: Int,
        stickyFooterPx: Int,
        completion: @escaping @MainActor ([ScrollOverlapMatch]) -> Void
    ) {
        overlapComputeCount += 1
        let matches = LiveScrollStitcherDriver.detectAllAdjacentOverlaps(
            images: images,
            stickyHeaderPx: stickyHeaderPx,
            stickyFooterPx: stickyFooterPx
        )
        completion(matches)
    }

    public func captureAreaFrame(completion: @escaping @MainActor (CGImage?) -> Void) {
        captureCount += 1
        completion(stubCapturedImage)
    }

    public func captureAutoScrollWindow(
        maxFrames: Int,
        shouldContinue: @escaping @Sendable () -> Bool,
        completion: @escaping @MainActor ([CGImage]) -> Void
    ) {
        autoScrollCount += 1
        guard shouldContinue() else {
            completion([])
            return
        }
        completion(Array(stubAutoScrollImages.prefix(max(0, maxFrames))))
    }

    public func copyPNGToClipboard(_ image: CGImage) -> Bool {
        guard allowCopy else { return false }
        copiedImages.append(image)
        return true
    }

    public func savePNGWithPanel(_ image: CGImage, suggestedFileName: String) -> Bool {
        guard allowSave else { return false }
        savedImages.append((image, suggestedFileName))
        return true
    }

    public func showOrUpdate(snapshot: ScrollStitcherSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func hideOverlay() {
        isShown = false
        hideCount += 1
    }

    public func tearDown() {
        isShown = false
        tearDownCount += 1
    }
}
