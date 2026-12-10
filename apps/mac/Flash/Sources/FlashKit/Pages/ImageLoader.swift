import AppKit
import FlashCore
import ImageIO

/// Background image loader and bounded cache for plugin grids, list row icons, and documents.
/// Never decodes on the main thread; decodes thumbnails at the cell's pixel size via ImageIO.
@MainActor
public final class PluginImageLoader {
    /// Maximum cached decoded image bytes (32 MiB).
    public static let maxCacheBytes: Int = 33_554_432

    public typealias OpenHandler = @Sendable (String, String) -> ImageOpenResult?

    private struct CacheKey: Hashable {
        let plugin: String
        let imageRef: String
        let maxPixelSize: Int
        let animated: Bool
    }

    private struct CacheEntry {
        let image: NSImage
        let bytes: Int
    }

    private let openImage: OpenHandler
    private let queue = DispatchQueue(label: "flash.plugin.images", qos: .userInitiated)
    private var cache: [CacheKey: CacheEntry] = [:]
    private var order: [CacheKey] = []
    private var totalBytes = 0
    private var inFlight: [CacheKey: [@MainActor (NSImage?) -> Void]] = [:]

    public init(openImage: @escaping OpenHandler) {
        self.openImage = openImage
    }

    /// Number of decoded images currently held in the bounded cache.
    public var cachedCount: Int { cache.count }

    /// Clears the cache (called when leaving a plugin scope or closing its page stack).
    public func clear() {
        cache.removeAll()
        order.removeAll()
        totalBytes = 0
        inFlight.removeAll()
    }

    /// Removes cached entries for `(plugin, imageRef)` so the next load re-opens from disk.
    public func invalidate(plugin: String, imageRef: String) {
        let matching = cache.keys.filter { $0.plugin == plugin && $0.imageRef == imageRef }
        for key in matching {
            if let entry = cache.removeValue(forKey: key) {
                totalBytes -= entry.bytes
            }
            order.removeAll { $0 == key }
        }
    }

    /// Loads an image off the main thread and delivers it on `@MainActor` when ready.
    public func load(
        plugin: String,
        imageRef: String,
        maxPixelSize: Int,
        animated: Bool = false,
        completion: @escaping @MainActor (NSImage?) -> Void
    ) {
        let key = CacheKey(
            plugin: plugin, imageRef: imageRef, maxPixelSize: maxPixelSize, animated: animated)
        if let hit = cache[key] {
            completion(hit.image)
            return
        }
        if inFlight[key] != nil {
            inFlight[key]?.append(completion)
            return
        }
        inFlight[key] = [completion]
        let opener = openImage
        queue.async { [weak self] in
            let decoded = Self.decodeOffMain(
                opener: opener, plugin: plugin, imageRef: imageRef,
                maxPixelSize: maxPixelSize, animated: animated)
            DispatchQueue.main.async { [weak self] in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    let waiters = self.inFlight.removeValue(forKey: key) ?? []
                    if let decoded {
                        self.store(key: key, entry: decoded)
                        for waiter in waiters {
                            waiter(decoded.image)
                        }
                    } else {
                        for waiter in waiters {
                            waiter(nil)
                        }
                    }
                }
            }
        }
    }

    private func store(key: CacheKey, entry: CacheEntry) {
        if let old = cache.removeValue(forKey: key) {
            totalBytes -= old.bytes
            order.removeAll { $0 == key }
        }
        cache[key] = entry
        order.append(key)
        totalBytes += entry.bytes
        while totalBytes > Self.maxCacheBytes, let oldest = order.first {
            order.removeFirst()
            if let evicted = cache.removeValue(forKey: oldest) {
                totalBytes -= evicted.bytes
            }
        }
    }

    private nonisolated static func decodeOffMain(
        opener: OpenHandler,
        plugin: String,
        imageRef: String,
        maxPixelSize: Int,
        animated: Bool
    ) -> CacheEntry? {
        guard let info = opener(plugin, imageRef), info.state == .ready, !info.path.isEmpty else {
            return nil
        }
        let url = URL(fileURLWithPath: info.path)
        if animated && info.imageType == .gif {
            guard let img = NSImage(contentsOf: url) else { return nil }
            let est = max(Int(info.sizeBytes), 1024)
            return CacheEntry(image: img, bytes: est)
        }
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil) else { return nil }
        let opts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: max(16, maxPixelSize),
        ]
        guard let cg = CGImageSourceCreateThumbnailAtIndex(source, 0, opts as CFDictionary) else {
            return nil
        }
        let bytes = cg.bytesPerRow * cg.height
        let img = NSImage(cgImage: cg, size: NSSize(width: cg.width, height: cg.height))
        return CacheEntry(image: img, bytes: max(bytes, 1024))
    }
}
