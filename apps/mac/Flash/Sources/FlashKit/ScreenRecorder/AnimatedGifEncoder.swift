import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Pure native `CoreGraphics` + `ImageIO` animated `GIF89a` encoder with automatic `<= 960 px`
/// aspect-preserving downscaling (both width and height) and collision-free `.gif` output naming.
/// Uses zero external tools.
public enum AnimatedGifEncoder {
    /// Downscales `image` proportionally so neither width nor height exceeds `maxWidth` (`960 px`).
    public static func downscaleIfNeeded(
        _ image: CGImage,
        maxWidth: Int = ScreenRecorderMetrics.maxGifWidthPx
    ) -> CGImage {
        let maxSide = max(image.width, image.height)
        guard maxWidth > 0, maxSide > maxWidth, image.width > 0, image.height > 0 else {
            return image
        }
        let scale = Double(maxWidth) / Double(maxSide)
        let targetWidth = max(1, Int((Double(image.width) * scale).rounded()))
        let targetHeight = max(1, Int((Double(image.height) * scale).rounded()))
        let rowBytes = targetWidth * ScreenRecorderMetrics.bytesPerPixel
        let bitmapInfo = CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
        let colorSpace = CGColorSpaceCreateDeviceRGB()

        guard
            let ctx = CGContext(
                data: nil,
                width: targetWidth,
                height: targetHeight,
                bitsPerComponent: ScreenRecorderMetrics.bitsPerComponent,
                bytesPerRow: rowBytes,
                space: colorSpace,
                bitmapInfo: bitmapInfo
            )
        else {
            return image
        }
        ctx.interpolationQuality = .medium
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: targetWidth, height: targetHeight))
        return ctx.makeImage() ?? image
    }

    /// Encodes up to `maxFrames` (`300`) `CGImage` frames into an infinite-loop animated `GIF89a`
    /// byte stream with per-frame `kCGImagePropertyGIFUnclampedDelayTime`.
    public static func encode(
        frames: [CGImage],
        fps: Int,
        maxWidth: Int = ScreenRecorderMetrics.maxGifWidthPx
    ) -> Data? {
        let limited = Array(frames.prefix(ScreenRecorderMetrics.maxFrames))
        guard !limited.isEmpty else { return nil }

        let safeFPS = max(1, fps)
        let frameDelay = ScreenRecorderMetrics.oneSecondDouble / Double(safeFPS)

        let mutableData = NSMutableData()
        guard
            let destination = CGImageDestinationCreateWithData(
                mutableData,
                UTType.gif.identifier as CFString,
                limited.count,
                nil
            )
        else {
            return nil
        }

        let fileProperties: [CFString: Any] = [
            kCGImagePropertyGIFDictionary: [
                kCGImagePropertyGIFLoopCount: 0
            ]
        ]
        CGImageDestinationSetProperties(destination, fileProperties as CFDictionary)

        let frameProperties: [CFString: Any] = [
            kCGImagePropertyGIFDictionary: [
                kCGImagePropertyGIFUnclampedDelayTime: frameDelay,
                kCGImagePropertyGIFDelayTime: frameDelay,
            ]
        ]
        let frameDict = frameProperties as CFDictionary

        for frame in limited {
            let scaled = downscaleIfNeeded(frame, maxWidth: maxWidth)
            CGImageDestinationAddImage(destination, scaled, frameDict)
        }

        guard CGImageDestinationFinalize(destination) else {
            return nil
        }
        var data = mutableData as Data
        // Apple's ImageIO emits GIF89a animation blocks (NETSCAPE2.0 + Graphic Control Extension)
        // while occasionally leaving the 6-byte version tag as `GIF87a`; normalize to `GIF89a`.
        let legacyHeader = Data("GIF87a".utf8)
        let standardHeader = Data("GIF89a".utf8)
        if data.starts(with: legacyHeader) {
            data.replaceSubrange(0..<standardHeader.count, with: standardHeader)
        }
        return data
    }

    /// Generates a collision-free GIF destination URL (`flash-recording-YYYYMMDD-HHmmss.gif`).
    /// Never overwrites an existing file in `directory`.
    public static func uniqueExportURL(
        in directory: URL,
        now: Date = Date(),
        fileExists: (URL) -> Bool = { FileManager.default.fileExists(atPath: $0.path(percentEncoded: false)) }
    ) -> URL {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyyMMdd-HHmmss"
        let stamp = formatter.string(from: now)
        let baseName = "\(ScreenRecorderMetrics.exportFilePrefix)\(stamp)"
        let ext = ScreenRecorderMetrics.exportFileExtension

        let first = directory.appending(path: "\(baseName).\(ext)")
        if !fileExists(first) {
            return first
        }
        for suffix in 2...ScreenRecorderMetrics.maxCollisionAttempts {
            let candidate = directory.appending(path: "\(baseName)-\(suffix).\(ext)")
            if !fileExists(candidate) {
                return candidate
            }
        }
        return directory.appending(path: "\(baseName)-\(UUID().uuidString.prefix(6)).\(ext)")
    }

    /// Writes encoded GIF bytes atomically to `url`.
    public static func writeGIF(_ data: Data, to url: URL) -> Bool {
        let dir = url.deletingLastPathComponent()
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            try data.write(to: url, options: [.atomic])
            return true
        } catch {
            return false
        }
    }
}
