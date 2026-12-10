import AppKit
import FlashCore
import ImageIO
import UniformTypeIdentifiers

/// Hands accepted copies to the core off the main thread ("call it off the UI thread"), converting a
/// TIFF-only image to PNG on the way. At most one capture runs and one waits: a newer copy replaces
/// the waiting one, which the pasteboard has already lost anyway, so a burst of copies costs at most
/// two captures. Unchecked Sendable: `running` and `waiting` are only touched under `lock`.
public final class ClipCapture: @unchecked Sendable {
    /// How one capture ended, for the timing line and the counts.
    public struct Done: Sendable {
        public var candidate: ClipCandidate
        public var doneAt: UInt64
        /// nil when the core took it; else the kind of what went wrong, or the skip reason.
        public var skipped: ClipSkip?
        public var errorKind: FlashErrorKind?
    }

    private let queue: DispatchQueue
    private let lock = NSLock()
    private var isRunning = false
    private var waiting: ClipCandidate?
    private let box: CoreBox
    private let onDone: @Sendable (Done) -> Void
    private let imageCapBytes: Int

    init(
        core box: CoreBox, queue: DispatchQueue = DispatchQueue(label: "flash.clip", qos: .utility),
        imageCapBytes: Int = PasteboardReader.maxImageBytes, onDone: @escaping @Sendable (Done) -> Void
    ) {
        self.box = box
        self.imageCapBytes = imageCapBytes
        self.queue = queue
        self.onDone = onDone
    }

    public func submit(_ candidate: ClipCandidate) {
        lock.lock()
        if isRunning {
            waiting = candidate
            lock.unlock()
            return
        }
        isRunning = true
        lock.unlock()
        queue.async { [self] in drainLoop(first: candidate) }
    }

    private func drainLoop(first: ClipCandidate) {
        var next: ClipCandidate? = first
        while let candidate = next {
            onDone(capture(candidate))
            lock.lock()
            next = waiting
            waiting = nil
            if next == nil { isRunning = false }
            lock.unlock()
        }
    }

    private func capture(_ candidate: ClipCandidate) -> Done {
        let content: ClipContent
        switch candidate.body {
        case .text(let text, let html, let rtf):
            content = .text(text, html: html, rtf: rtf)
        case .png(let data):
            content = .image(png: data)
        case .tiff(let data):
            guard let png = Self.png(fromTIFF: data) else {
                return Done(candidate: candidate, doneAt: uptimeNanoseconds(), skipped: .unknown)
            }
            guard png.count <= imageCapBytes else {
                return Done(candidate: candidate, doneAt: uptimeNanoseconds(), skipped: .tooBig)
            }
            content = .image(png: png)
        case .files(let paths):
            content = .files(paths)
        }
        do throws(FlashError) {
            guard let core = box.core else {
                return Done(candidate: candidate, doneAt: uptimeNanoseconds(), skipped: nil, errorKind: .cancelled)
            }
            try core.clipboardChanged(content, sourceApp: candidate.sourceApp)
            return Done(candidate: candidate, doneAt: uptimeNanoseconds(), skipped: nil)
        } catch {
            return Done(candidate: candidate, doneAt: uptimeNanoseconds(), skipped: nil, errorKind: error.kind)
        }
    }

    /// Converts TIFF bytes to PNG.
    static func png(fromTIFF data: Data) -> Data? {
        png(fromImageData: data)
    }

    /// Converts TIFF, HEIC, or any system-decodable image data to PNG via `NSBitmapImageRep`,
    /// falling back to ImageIO (`CGImageSource` -> `CGImageDestination`) when AppKit returns nil.
    static func png(fromImageData data: Data) -> Data? {
        if let rep = NSBitmapImageRep(data: data),
            let png = rep.representation(using: .png, properties: [:])
        {
            return png
        }
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
            let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else { return nil }
        let out = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(out, UTType.png.identifier as CFString, 1, nil) else {
            return nil
        }
        CGImageDestinationAddImage(dest, image, nil)
        guard CGImageDestinationFinalize(dest) else { return nil }
        return out as Data
    }

    /// Waits for the running and waiting captures, at most `timeout`; for quit.
    public func drain(timeout: DispatchTime) {
        queue.drain(timeout: timeout)
    }
}
