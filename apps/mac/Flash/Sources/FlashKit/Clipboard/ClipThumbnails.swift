import AppKit
import ImageIO

/// Small thumbnails of image clips and screenshots, made only for rows on screen and off main.
@MainActor
public final class ClipThumbnails {
    /// "limits are imprecise/not strict": about 200 × 44 × 44 × 4 bytes, 1.5 MB.
    public static let cacheLimit = 200
    private let dataFolder: URL
    private let cache = NSCache<NSString, NSImage>()
    private var pending: Set<String> = []
    private var allowedScreenshotPaths: Set<String> = []
    private var screenshotKeys: Set<String> = []
    private let decode: @Sendable (URL, Int) -> CGImage?
    /// A thumbnail became ready for `key`: the table reloads the rows that show it.
    public var onReady: (@MainActor (String) -> Void)?
    /// The rows on screen now; a decode for a key no longer shown is dropped.
    public var isVisible: @MainActor (String) -> Bool = { _ in true }

    public init(dataFolder: URL, decode: @escaping @Sendable (URL, Int) -> CGImage? = ClipThumbnails.decodeThumbnail) {
        self.dataFolder = dataFolder
        self.decode = decode
        cache.countLimit = Self.cacheLimit
    }

    /// Only `images/<64 lowercase hex>.png` resolves, so a key can never point outside the data folder.
    public static func isImageKey(_ key: String) -> Bool {
        let parts = key.split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2, parts[0] == "images", parts[1].hasSuffix(".png") else { return false }
        let hex = parts[1].dropLast(".png".count)
        return hex.count == Self.clipIDHexLength && hex.allSatisfy { $0.isHexDigit && !$0.isUppercase }
    }

    public static let clipIDHexLength = 64

    /// Updates the exact set of non-dataless screenshot paths permitted to decode thumbnails;
    /// stale entries from an earlier feed are dropped immediately.
    public func setScreenshotFeed(allowedPaths: Set<String>) {
        allowedScreenshotPaths = allowedPaths
        let keepKeys = Set(allowedPaths.map(Self.screenshotCacheKey))
        for key in screenshotKeys where !keepKeys.contains(key) {
            cache.removeObject(forKey: key as NSString)
            pending.remove(key)
        }
        screenshotKeys = keepKeys
    }

    /// Returns a cached thumbnail for `path` if it belongs to the active screenshot feed, or
    /// schedules off-main decoding under `withMaterializationOff` and notifies `onReady?(path)`.
    public func screenshotImage(forPath path: String, pixels: Int) -> NSImage? {
        guard allowedScreenshotPaths.contains(path) else { return nil }
        let cacheKey = Self.screenshotCacheKey(path)
        return cachedOrSchedule(
            cacheKey: cacheKey,
            readyKey: path,
            url: URL(filePath: path),
            pixels: pixels,
            guardStillAllowed: { [weak self] in self?.allowedScreenshotPaths.contains(path) == true },
            trackKey: { [weak self] in self?.screenshotKeys.insert(cacheKey) }
        )
    }

    public func image(forKey key: String, pixels: Int) -> NSImage? {
        guard Self.isImageKey(key) else { return nil }
        let url = dataFolder.appending(path: key, directoryHint: .notDirectory)
        return cachedOrSchedule(
            cacheKey: key,
            readyKey: key,
            url: url,
            pixels: pixels,
            guardStillAllowed: { true },
            trackKey: {}
        )
    }

    private func cachedOrSchedule(
        cacheKey: String,
        readyKey: String,
        url: URL,
        pixels: Int,
        guardStillAllowed: @escaping @MainActor () -> Bool,
        trackKey: () -> Void
    ) -> NSImage? {
        if let cached = cache.object(forKey: cacheKey as NSString) {
            return cached
        }
        guard !pending.contains(cacheKey) else { return nil }
        pending.insert(cacheKey)
        trackKey()
        let decode = self.decode
        DispatchQueue.global(qos: .utility).async {
            // CGImage is Sendable in the SDK (CoreGraphics.swiftinterface), so it crosses to main as is.
            let image = withMaterializationOff { decode(url, pixels) }
            DispatchQueue.main.async {
                MainActor.assumeIsolated { [weak self] in
                    guard let self else { return }
                    self.pending.remove(cacheKey)
                    guard guardStillAllowed(), self.isVisible(readyKey), let image else { return }
                    self.cache.setObject(NSImage(cgImage: image, size: .zero), forKey: cacheKey as NSString)
                    self.onReady?(readyKey)
                }
            }
        }
        return nil
    }

    private static func screenshotCacheKey(_ path: String) -> String {
        "screenshot:" + path
    }

    /// `CGImageSourceCreateThumbnailAtIndex` with a maximum size, from the full image, with its
    /// orientation applied; without a maximum "the image source creates the thumbnail using the
    /// image's full size, which in most cases is not desirable".
    public nonisolated static func decodeThumbnail(_ url: URL, _ pixels: Int) -> CGImage? {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceThumbnailMaxPixelSize: pixels,
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }

    public func hasCached(_ key: String) -> Bool { cache.object(forKey: key as NSString) != nil }
    public func isPending(_ key: String) -> Bool { pending.contains(key) }
}
