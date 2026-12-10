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
    public var allowCopy: Bool = true
    public var allowSave: Bool = true

    public private(set) var isShown: Bool = false
    public private(set) var copiedImages: [CGImage] = []
    public private(set) var savedImages: [(image: CGImage, fileName: String)] = []
    public private(set) var captureCount: Int = 0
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
