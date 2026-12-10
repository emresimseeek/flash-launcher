import AppKit
import Foundation

/// Owns all floating pinned image overlays (up to `PinOverlayMetrics.maxCount`).
/// Allocates zero panels until an image is pinned and releases image memory on close or shutdown.
@MainActor
public final class PinOverlayController {
    public private(set) var model: PinOverlayModel
    private var panels: [UUID: PinOverlayPanel] = [:]
    private var slotCounter = 0
    /// Serial, so pins of files land in the order they were asked for.
    private let loadQueue = DispatchQueue(label: "flash.pinoverlay.load", qos: .userInitiated)
    /// Raised by closeAll, so a file still loading when every pin was closed is not pinned after it.
    private var loadEpoch = 0

    /// Injectable presenter seam; defaults to ordering the panel front without activating Flash.
    public var presentPanel: @MainActor (PinOverlayPanel) -> Void
    /// Injectable dismissal seam; defaults to ordering out and closing the panel.
    public var dismissPanel: @MainActor (PinOverlayPanel) -> Void
    /// Injectable pasteboard copy seam; defaults to writing PNG/TIFF image data to `NSPasteboard.general`.
    public var copyImageHandler: @MainActor (NSImage) -> Bool
    /// Injectable file reader seam for file-backed screenshots, run off the main thread; defaults to
    /// `PinImageFileReader`, which never downloads a cloud-only file.
    public var loadImageHandler: @Sendable (URL) -> PinImageLoad
    /// Injectable visible screen frame provider; defaults to `NSScreen.main?.visibleFrame`.
    public var visibleFrameProvider: @MainActor () -> NSRect
    /// Optional status callback (never receives paths or image contents).
    public var onStatus: (@MainActor (String) -> Void)?

    public init(
        maxCount: Int = PinOverlayMetrics.maxCount,
        presentPanel: (@MainActor (PinOverlayPanel) -> Void)? = nil,
        dismissPanel: (@MainActor (PinOverlayPanel) -> Void)? = nil,
        copyImageHandler: (@MainActor (NSImage) -> Bool)? = nil,
        loadImageHandler: (@Sendable (URL) -> PinImageLoad)? = nil,
        visibleFrameProvider: (@MainActor () -> NSRect)? = nil
    ) {
        self.model = PinOverlayModel(maxCount: maxCount)
        self.presentPanel = presentPanel ?? { panel in panel.orderFrontRegardless() }
        self.dismissPanel = dismissPanel ?? { panel in panel.orderOut(nil) }
        self.copyImageHandler = copyImageHandler ?? Self.defaultCopyImage
        let reader = PinImageFileReader()
        self.loadImageHandler = loadImageHandler ?? { url in reader.load(url) }
        self.visibleFrameProvider = visibleFrameProvider ?? Self.defaultVisibleFrame
    }

    public var count: Int { model.count }
    public var isEmpty: Bool { model.isEmpty }
    public var items: [PinOverlayItem] { model.items }

    public func panel(for id: UUID) -> PinOverlayPanel? {
        panels[id]
    }

    /// Pins `image` in a new floating borderless overlay, evicting the oldest if at `maxCount`.
    @discardableResult
    public func pin(image: NSImage, id: UUID = UUID()) -> UUID {
        let imageSize = Self.pixelOrPointSize(of: image)
        let result = model.add(imageSize: imageSize, id: id)
        if let evicted = result.evictedID {
            teardownPanel(id: evicted)
        }
        let visible = visibleFrameProvider()
        let frame = PinOverlayItem.cascadedFrame(
            size: result.added.scaledSize,
            slotIndex: slotCounter,
            visibleFrame: visible
        )
        slotCounter += 1

        let panel = PinOverlayPanel(id: result.added.id, image: image, contentRect: frame)
        panel.apply(result.added)
        wirePanel(panel)
        panels[result.added.id] = panel
        presentPanel(panel)
        return result.added.id
    }

    /// Loads an image file (such as a screenshot or clipboard image asset) off the main thread and
    /// pins it as `id` when it arrives; a cloud-only file is refused with a status line instead.
    public func pin(fileURL: URL, id: UUID = UUID()) {
        let load = loadImageHandler
        let epoch = loadEpoch
        loadQueue.async {
            let outcome = load(fileURL)
            DispatchQueue.main.async {
                MainActor.assumeIsolated { [weak self] in
                    guard let self else { return }
                    self.finishLoad(outcome, id: id, epoch: epoch)
                }
            }
        }
    }

    /// Closes one pinned overlay and immediately frees its backing image memory.
    public func close(id: UUID) {
        guard model.remove(id: id) else { return }
        teardownPanel(id: id)
    }

    /// Closes all pinned overlays and releases all backing images and panels.
    public func closeAll() {
        loadEpoch += 1
        let ids = model.removeAll()
        for id in ids {
            teardownPanel(id: id)
        }
        panels.removeAll()
    }

    /// Sets the zoom scale for overlay `id`, clamped to `[minScale, maxScale]`, keeping its center fixed.
    public func setScale(_ scale: CGFloat, for id: UUID) {
        guard let updated = model.update(id: id, { $0.setScale(scale) }) else { return }
        applyLayoutAndVisuals(for: updated)
    }

    /// Adjusts zoom scale for overlay `id` by `delta`.
    public func zoom(id: UUID, by delta: CGFloat) {
        guard let updated = model.update(id: id, { $0.zoom(by: delta) }) else { return }
        applyLayoutAndVisuals(for: updated)
    }

    /// Resets overlay `id` back to 1.0x scale.
    public func resetScale(for id: UUID) {
        guard let updated = model.update(id: id, { $0.resetScale() }) else { return }
        applyLayoutAndVisuals(for: updated)
    }

    /// Sets opacity for overlay `id`, clamped to `[minOpacity, maxOpacity]`.
    public func setOpacity(_ opacity: CGFloat, for id: UUID) {
        guard let updated = model.update(id: id, { $0.setOpacity(opacity) }) else { return }
        panels[id]?.apply(updated)
    }

    /// Adjusts opacity for overlay `id` by `delta`.
    public func adjustOpacity(id: UUID, by delta: CGFloat) {
        guard let updated = model.update(id: id, { $0.adjustOpacity(by: delta) }) else { return }
        panels[id]?.apply(updated)
    }

    /// Copies the pinned overlay's image to the system clipboard.
    @discardableResult
    public func copyImage(for id: UUID) -> Bool {
        guard let image = panels[id]?.overlayView.currentImage else { return false }
        let ok = copyImageHandler(image)
        if ok {
            onStatus?("Copied pinned image")
        }
        return ok
    }

    private func finishLoad(_ outcome: PinImageLoad, id: UUID, epoch: Int) {
        guard epoch == loadEpoch else { return }
        switch outcome {
        case .loaded(let data):
            // Decoding stays lazy: NSImage reads the bytes in memory, never the file again.
            guard let image = NSImage(data: data) else { return }
            pin(image: image, id: id)
        case .notDownloaded:
            onStatus?(FileActionText.notDownloaded)
        case .unreadable:
            return
        }
    }

    private func wirePanel(_ panel: PinOverlayPanel) {
        let id = panel.overlayID
        panel.onClose = { [weak self] in self?.close(id: id) }
        panel.onCopy = { [weak self] in _ = self?.copyImage(for: id) }
        panel.onZoomDelta = { [weak self] delta in self?.zoom(id: id, by: delta) }
        panel.onResetScale = { [weak self] in self?.resetScale(for: id) }
        panel.onOpacityDelta = { [weak self] delta in self?.adjustOpacity(id: id, by: delta) }
    }

    private func applyLayoutAndVisuals(for item: PinOverlayItem) {
        guard let panel = panels[item.id] else { return }
        let visible = visibleFrameProvider()
        let nextFrame = PinOverlayItem.resizedFrame(
            from: panel.frame,
            newSize: item.scaledSize,
            visibleFrame: visible
        )
        panel.setFrame(nextFrame, display: true)
        panel.apply(item)
    }

    private func teardownPanel(id: UUID) {
        guard let panel = panels.removeValue(forKey: id) else { return }
        dismissPanel(panel)
        panel.releaseResources()
    }

    private static func pixelOrPointSize(of image: NSImage) -> NSSize {
        if image.size.width > 0 && image.size.height > 0 {
            return image.size
        }
        if let rep = image.representations.first, rep.pixelsWide > 0, rep.pixelsHigh > 0 {
            return NSSize(width: rep.pixelsWide, height: rep.pixelsHigh)
        }
        return NSSize(width: PinOverlayMetrics.fallbackWidth, height: PinOverlayMetrics.fallbackHeight)
    }

    private static func defaultVisibleFrame() -> NSRect {
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            return screen.visibleFrame
        }
        return NSRect(
            x: 0,
            y: 0,
            width: PinOverlayMetrics.defaultMaxEdge * PinOverlayMetrics.halfDivisor,
            height: PinOverlayMetrics.defaultMaxEdge * PinOverlayMetrics.halfDivisor
        )
    }

    private static func defaultCopyImage(_ image: NSImage) -> Bool {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        if let tiff = image.tiffRepresentation,
            let bitmap = NSBitmapImageRep(data: tiff),
            let png = bitmap.representation(using: .png, properties: [:])
        {
            pasteboard.setData(png, forType: .png)
            return true
        }
        return pasteboard.writeObjects([image])
    }
}
