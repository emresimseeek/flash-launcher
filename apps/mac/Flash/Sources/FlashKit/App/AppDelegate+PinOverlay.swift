import AppKit
import Foundation

extension AppDelegate {
    /// Exposes the on-demand floating Pin Overlay controller stored on `model`.
    public var pinOverlay: PinOverlayController? {
        get { model.pinOverlay }
        set { model.pinOverlay = newValue }
    }

    /// Wires the floating Pin Overlay controller into `LauncherController`.
    func wirePinOverlay(controller: LauncherController) {
        let overlay = PinOverlayController()
        if paths?.switches.recordsSystemCommands == true {
            overlay.presentPanel = { [weak self] _ in
                self?.probe.write("pin_overlay shown")
            }
            overlay.dismissPanel = { [weak self] _ in
                self?.probe.write("pin_overlay closed")
            }
        }
        // A pin of a cloud-only screenshot is refused after the launcher has hidden, so the refusal
        // goes the way the screenshot rows report it: the panel shows again with the line. The copy
        // status is not forwarded; it would sit unseen in the hidden launcher until its next open.
        overlay.onStatus = { [weak self] text in
            guard text == FileActionText.notDownloaded else { return }
            self?.executor?.onStatus?(text, .file, .panel)
        }
        pinOverlay = overlay

        controller.onPinImageToScreen = { [weak self] image in
            self?.pinOverlay?.pin(image: image)
        }
        controller.onPinFileToScreen = { [weak self] url in
            self?.pinOverlay?.pin(fileURL: url)
        }
    }

    /// Pins an image currently on the general pasteboard, or reports a brief status if none is present.
    public func pinClipboardImage() {
        let pb = NSPasteboard.general
        if let image = NSImage(pasteboard: pb) {
            _ = pinOverlay?.pin(image: image)
            return
        }
        if let urls = pb.readObjects(forClasses: [NSURL.self]) as? [URL],
            let first = urls.first(where: { $0.isFileURL })
        {
            pinOverlay?.pin(fileURL: first)
            return
        }
        executor?.onStatus?("Copy an image to pin it to the screen", .file, .panel)
    }

    /// Closes all floating pinned overlays and releases their backing images on shutdown.
    func shutdownPinOverlay() {
        pinOverlay?.closeAll()
        pinOverlay = nil
    }
}
