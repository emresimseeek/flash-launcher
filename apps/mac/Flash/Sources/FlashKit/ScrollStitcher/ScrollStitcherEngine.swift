import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Pixel-level overlap detection output between two consecutive vertical frames.
public struct ScrollOverlapMatch: Equatable, Sendable {
    public let overlapPx: Int
    public let confidencePercent: Int

    public init(overlapPx: Int, confidencePercent: Int) {
        self.overlapPx = max(0, overlapPx)
        self.confidencePercent = min(max(confidencePercent, 0), ScrollStitcherMetrics.percentScale)
    }
}

/// Output of stitching a sequence of frames into a single tall `CGImage`.
public struct ScrollStitchOutput: Sendable {
    public let image: CGImage
    public let width: Int
    public let height: Int
    public let frameCount: Int
    public let totalOverlapPx: Int
    public let wasHeightClamped: Bool

    public init(
        image: CGImage,
        width: Int,
        height: Int,
        frameCount: Int,
        totalOverlapPx: Int,
        wasHeightClamped: Bool
    ) {
        self.image = image
        self.width = width
        self.height = height
        self.frameCount = frameCount
        self.totalOverlapPx = totalOverlapPx
        self.wasHeightClamped = wasHeightClamped
    }
}

/// Pure CoreGraphics + ImageIO pixel-level vertical overlap detector and vertical image stitcher.
public enum ScrollStitcherEngine {
    /// Detects vertical overlap between the bottom band of `top` and the top band of `bottom`,
    /// optionally ignoring `stickyFooterPx` at the bottom of `top` and `stickyHeaderPx` at the
    /// top of `bottom`.
    public static func detectVerticalOverlap(
        top: CGImage,
        bottom: CGImage,
        stickyHeaderPx: Int = 0,
        stickyFooterPx: Int = 0
    ) -> ScrollOverlapMatch {
        let commonW = min(top.width, bottom.width)
        guard commonW > 0, top.height > 1, bottom.height > 1 else {
            return ScrollOverlapMatch(overlapPx: 0, confidencePercent: 0)
        }

        let safeFooter = clampSticky(stickyFooterPx, maxAvailable: top.height - 1)
        let safeHeader = clampSticky(stickyHeaderPx, maxAvailable: bottom.height - 1)
        let topContentEnd = top.height - safeFooter
        let bottomContentStart = safeHeader
        let topUsable = topContentEnd
        let bottomUsable = bottom.height - bottomContentStart

        let maxUsable = min(topUsable, bottomUsable)
        let maxOverlap = (maxUsable * ScrollStitcherMetrics.maxOverlapPercent) / ScrollStitcherMetrics.percentScale
        let minOverlap = min(ScrollStitcherMetrics.minOverlapCandidatePx, maxOverlap)
        guard minOverlap > 0, maxOverlap >= minOverlap else {
            return ScrollOverlapMatch(overlapPx: 0, confidencePercent: 0)
        }

        guard let topPixels = extractRGBA(from: top, cropWidth: commonW),
            let bottomPixels = extractRGBA(from: bottom, cropWidth: commonW)
        else {
            return ScrollOverlapMatch(overlapPx: 0, confidencePercent: 0)
        }

        let columns = sampledColumns(width: commonW)
        guard !columns.isEmpty else {
            return ScrollOverlapMatch(overlapPx: 0, confidencePercent: 0)
        }

        let rowBytes = commonW * ScrollStitcherMetrics.bytesPerPixel
        let contrastThreshold = ScrollStitcherMetrics.minOverlapContrast
        let tieEpsilon = ScrollStitcherMetrics.overlapErrorTieEpsilon

        func evaluateOverlap(overlap: Int, rowStride: Int) -> (meanError: Double, hasTexture: Bool) {
            let topStartRow = topContentEnd - overlap
            let topFirstRowBase = topStartRow * rowBytes
            let bottomFirstRowBase = bottomContentStart * rowBytes
            var sumError = 0
            var sampleCount = 0
            var maxTopVerticalDelta = 0
            var maxBottomVerticalDelta = 0
            var rowOffset = 0
            while rowOffset < overlap {
                let topRowBase = (topStartRow + rowOffset) * rowBytes
                let bottomRowBase = (bottomContentStart + rowOffset) * rowBytes
                for col in columns {
                    let pxOffset = col * ScrollStitcherMetrics.bytesPerPixel
                    let tr = Int(topPixels[topRowBase + pxOffset])
                    let tg = Int(topPixels[topRowBase + pxOffset + 1])
                    let tb = Int(topPixels[topRowBase + pxOffset + 2])
                    let br = Int(bottomPixels[bottomRowBase + pxOffset])
                    let bg = Int(bottomPixels[bottomRowBase + pxOffset + 1])
                    let bb = Int(bottomPixels[bottomRowBase + pxOffset + 2])

                    sumError += abs(tr - br) + abs(tg - bg) + abs(tb - bb)
                    sampleCount += ScrollStitcherMetrics.rgbChannelCount

                    if rowOffset > 0 {
                        let tdr = abs(tr - Int(topPixels[topFirstRowBase + pxOffset]))
                        let tdg = abs(tg - Int(topPixels[topFirstRowBase + pxOffset + 1]))
                        let tdb = abs(tb - Int(topPixels[topFirstRowBase + pxOffset + 2]))
                        let topDelta = max(tdr, max(tdg, tdb))
                        if topDelta > maxTopVerticalDelta {
                            maxTopVerticalDelta = topDelta
                        }

                        let bdr = abs(br - Int(bottomPixels[bottomFirstRowBase + pxOffset]))
                        let bdg = abs(bg - Int(bottomPixels[bottomFirstRowBase + pxOffset + 1]))
                        let bdb = abs(bb - Int(bottomPixels[bottomFirstRowBase + pxOffset + 2]))
                        let bottomDelta = max(bdr, max(bdg, bdb))
                        if bottomDelta > maxBottomVerticalDelta {
                            maxBottomVerticalDelta = bottomDelta
                        }
                    }
                }
                rowOffset += rowStride
            }
            guard sampleCount > 0 else {
                return (Double(ScrollStitcherMetrics.maxChannelDelta), false)
            }
            let hasTexture =
                maxTopVerticalDelta >= contrastThreshold && maxBottomVerticalDelta >= contrastThreshold
            return (Double(sumError) / Double(sampleCount), hasTexture)
        }

        // Coarse scan across all candidate overlaps, ignoring flat/blank regions with no vertical texture.
        var bestOverlap = 0
        var bestError = Double(ScrollStitcherMetrics.maxChannelDelta + 1)
        for candidate in minOverlap...maxOverlap {
            let stride =
                candidate > ScrollStitcherMetrics.coarseOverlapRowThreshold
                ? ScrollStitcherMetrics.coarseRowStride
                : 1
            let eval = evaluateOverlap(overlap: candidate, rowStride: stride)
            guard eval.hasTexture else { continue }
            if eval.meanError + tieEpsilon < bestError
                || (abs(eval.meanError - bestError) <= tieEpsilon && candidate > bestOverlap)
            {
                bestError = eval.meanError
                bestOverlap = candidate
            }
        }

        guard bestOverlap > 0 else {
            return ScrollOverlapMatch(overlapPx: 0, confidencePercent: 0)
        }

        // Exact full-row refinement around the coarse winner.
        let low = max(minOverlap, bestOverlap - ScrollStitcherMetrics.refineRadiusPx)
        let high = min(maxOverlap, bestOverlap + ScrollStitcherMetrics.refineRadiusPx)
        var refinedOverlap = 0
        var refinedError = Double(ScrollStitcherMetrics.maxChannelDelta + 1)
        for candidate in low...high {
            let eval = evaluateOverlap(overlap: candidate, rowStride: 1)
            guard eval.hasTexture else { continue }
            if eval.meanError + tieEpsilon < refinedError
                || (abs(eval.meanError - refinedError) <= tieEpsilon && candidate > refinedOverlap)
            {
                refinedError = eval.meanError
                refinedOverlap = candidate
            }
        }
        guard refinedOverlap > 0 else {
            return ScrollOverlapMatch(overlapPx: 0, confidencePercent: 0)
        }
        bestOverlap = refinedOverlap
        bestError = refinedError

        let rawConfidence =
            Double(ScrollStitcherMetrics.percentScale)
            - (bestError * Double(ScrollStitcherMetrics.percentScale)) / Double(ScrollStitcherMetrics.maxChannelDelta)
        let confidence = max(0, min(ScrollStitcherMetrics.percentScale, Int(rawConfidence.rounded())))
        if bestError > ScrollStitcherMetrics.maxAcceptedMeanChannelError {
            return ScrollOverlapMatch(overlapPx: 0, confidencePercent: confidence)
        }
        return ScrollOverlapMatch(overlapPx: bestOverlap, confidencePercent: confidence)
    }

    /// Computes effective stitched dimensions without allocating the full output bitmap.
    public static func estimatedDimensions(
        frameSizes: [(width: Int, height: Int)],
        overlaps: [Int],
        stickyHeaderPx: Int,
        stickyFooterPx: Int
    ) -> (width: Int, height: Int, totalOverlapPx: Int, wasClamped: Bool) {
        guard !frameSizes.isEmpty else {
            return (0, 0, 0, false)
        }
        let limited = Array(frameSizes.prefix(ScrollStitcherMetrics.maxFrames))
        let commonWidth = limited.map(\.width).min() ?? 0
        guard commonWidth > 0 else { return (0, 0, 0, false) }

        var accumulatedRows = 0
        var totalOverlap = 0
        for (idx, size) in limited.enumerated() {
            let isFirst = idx == 0
            let isLast = idx == limited.count - 1
            let footerCrop = isLast ? 0 : clampSticky(stickyFooterPx, maxAvailable: max(0, size.height - 1))
            if isFirst {
                accumulatedRows += max(1, size.height - footerCrop)
            } else {
                let headerCrop = clampSticky(stickyHeaderPx, maxAvailable: max(0, size.height - 1))
                let usable = max(1, size.height - headerCrop - footerCrop)
                let rawOverlap = idx < overlaps.count ? overlaps[idx] : 0
                let clampedOverlap = min(max(0, rawOverlap), max(0, usable - 1))
                totalOverlap += clampedOverlap
                accumulatedRows += max(1, usable - clampedOverlap)
            }
        }

        let wasClamped = accumulatedRows > ScrollStitcherMetrics.maxOutputHeight
        let finalHeight = min(accumulatedRows, ScrollStitcherMetrics.maxOutputHeight)
        return (commonWidth, finalHeight, totalOverlap, wasClamped)
    }

    /// Stitches up to `maxFrames` (`32`) frames vertically into a single `CGImage`, strictly capped
    /// at `maxOutputHeight` (`16_384 px`) to prevent memory exhaustion.
    public static func stitchFrames(
        _ frames: [CGImage],
        overlaps: [Int],
        stickyHeaderPx: Int = 0,
        stickyFooterPx: Int = 0
    ) -> ScrollStitchOutput? {
        let limited = Array(frames.prefix(ScrollStitcherMetrics.maxFrames))
        guard !limited.isEmpty else { return nil }
        let sizes = limited.map { (width: $0.width, height: $0.height) }
        let estimate = estimatedDimensions(
            frameSizes: sizes,
            overlaps: overlaps,
            stickyHeaderPx: stickyHeaderPx,
            stickyFooterPx: stickyFooterPx
        )
        guard estimate.width > 0, estimate.height > 0 else { return nil }

        let commonW = estimate.width
        let outH = estimate.height
        let rowBytes = commonW * ScrollStitcherMetrics.bytesPerPixel
        var outPixels = [UInt8](repeating: 0, count: rowBytes * outH)

        var cursorRow = 0
        for (idx, frame) in limited.enumerated() {
            guard cursorRow < outH else { break }
            guard let srcPixels = extractRGBA(from: frame, cropWidth: commonW) else { continue }

            let isFirst = idx == 0
            let isLast = idx == limited.count - 1
            let footerCrop = isLast ? 0 : clampSticky(stickyFooterPx, maxAvailable: max(0, frame.height - 1))
            let startRow: Int
            let endRow = max(1, frame.height - footerCrop)

            if isFirst {
                startRow = 0
            } else {
                let headerCrop = clampSticky(stickyHeaderPx, maxAvailable: max(0, frame.height - 1))
                let usable = max(1, endRow - headerCrop)
                let rawOverlap = idx < overlaps.count ? overlaps[idx] : 0
                let clampedOverlap = min(max(0, rawOverlap), max(0, usable - 1))
                startRow = min(endRow, headerCrop + clampedOverlap)
            }

            let rowsToCopy = min(max(0, endRow - startRow), outH - cursorRow)
            guard rowsToCopy > 0 else { continue }

            let srcByteStart = startRow * rowBytes
            let dstByteStart = cursorRow * rowBytes
            let copyBytes = rowsToCopy * rowBytes
            outPixels.replaceSubrange(
                dstByteStart..<(dstByteStart + copyBytes),
                with: srcPixels[srcByteStart..<(srcByteStart + copyBytes)]
            )
            cursorRow += rowsToCopy
        }

        let bitmapInfo = CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let stitched: CGImage? = outPixels.withUnsafeMutableBytes { rawBuf in
            guard let base = rawBuf.baseAddress,
                let ctx = CGContext(
                    data: base,
                    width: commonW,
                    height: outH,
                    bitsPerComponent: ScrollStitcherMetrics.bitsPerComponent,
                    bytesPerRow: rowBytes,
                    space: colorSpace,
                    bitmapInfo: bitmapInfo
                )
            else {
                return nil
            }
            return ctx.makeImage()
        }

        guard let image = stitched else { return nil }
        return ScrollStitchOutput(
            image: image,
            width: commonW,
            height: outH,
            frameCount: limited.count,
            totalOverlapPx: estimate.totalOverlapPx,
            wasHeightClamped: estimate.wasClamped
        )
    }

    /// Generates a collision-free PNG destination URL (`flash-scroll-stitch-YYYYMMDD-HHMMSS.png`).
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
        let baseName = "\(ScrollStitcherMetrics.exportFilePrefix)\(stamp)"
        let ext = ScrollStitcherMetrics.exportFileExtension

        let first = directory.appending(path: "\(baseName).\(ext)")
        if !fileExists(first) {
            return first
        }
        for suffix in 2...ScrollStitcherMetrics.maxCollisionAttempts {
            let candidate = directory.appending(path: "\(baseName)-\(suffix).\(ext)")
            if !fileExists(candidate) {
                return candidate
            }
        }
        return directory.appending(path: "\(baseName)-\(UUID().uuidString.prefix(6)).\(ext)")
    }

    /// Encodes `image` to PNG bytes in memory (for clipboard copy or file export).
    public static func encodePNGData(_ image: CGImage) -> Data? {
        let mutableData = NSMutableData()
        guard
            let dest = CGImageDestinationCreateWithData(
                mutableData,
                UTType.png.identifier as CFString,
                1,
                nil
            )
        else {
            return nil
        }
        CGImageDestinationAddImage(dest, image, nil)
        guard CGImageDestinationFinalize(dest) else { return nil }
        return mutableData as Data
    }

    /// Writes `image` as a PNG file to `url` via `ImageIO`.
    public static func writePNG(_ image: CGImage, to url: URL) -> Bool {
        guard
            let dest = CGImageDestinationCreateWithURL(
                url as CFURL,
                UTType.png.identifier as CFString,
                1,
                nil
            )
        else {
            return false
        }
        CGImageDestinationAddImage(dest, image, nil)
        return CGImageDestinationFinalize(dest)
    }

    /// Extracts top-down RGBA bytes (`cropWidth` wide, `image.height` tall) from a `CGImage`.
    static func extractRGBA(from image: CGImage, cropWidth: Int) -> [UInt8]? {
        let width = min(cropWidth, image.width)
        let height = image.height
        guard width > 0, height > 0 else { return nil }
        let rowBytes = width * ScrollStitcherMetrics.bytesPerPixel
        var pixels = [UInt8](repeating: 0, count: rowBytes * height)
        let bitmapInfo = CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
        let colorSpace = CGColorSpaceCreateDeviceRGB()

        let drawn: Bool = pixels.withUnsafeMutableBytes { rawBuf in
            guard let base = rawBuf.baseAddress,
                let ctx = CGContext(
                    data: base,
                    width: width,
                    height: height,
                    bitsPerComponent: ScrollStitcherMetrics.bitsPerComponent,
                    bytesPerRow: rowBytes,
                    space: colorSpace,
                    bitmapInfo: bitmapInfo
                )
            else {
                return false
            }
            ctx.interpolationQuality = .none
            if image.width == width {
                ctx.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
            } else {
                let xOffset = (image.width - width) / 2
                if let cropped = image.cropping(to: CGRect(x: xOffset, y: 0, width: width, height: height)) {
                    ctx.draw(cropped, in: CGRect(x: 0, y: 0, width: width, height: height))
                } else {
                    ctx.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
                }
            }
            return true
        }
        return drawn ? pixels : nil
    }

    private static func sampledColumns(width: Int) -> [Int] {
        guard width > 0 else { return [] }
        let target = min(width, ScrollStitcherMetrics.sampleColumnsTarget)
        if target == width {
            return Array(0..<width)
        }
        var cols: [Int] = []
        cols.reserveCapacity(target)
        for i in 0..<target {
            cols.append((i * width) / target)
        }
        return cols
    }

    private static func clampSticky(_ value: Int, maxAvailable: Int) -> Int {
        min(max(0, value), min(ScrollStitcherMetrics.maxStickyCropPx, max(0, maxAvailable)))
    }
}
