import AppKit
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Pure Retina `CGContext` compositor for QuickCapture screenshots.
/// Crops the frozen display image to the selected region, applies block-pixelation blur redactions,
/// and draws all vector and text annotations at native pixel resolution.
public enum QuickCaptureRenderer {
    /// Renders the cropped region + annotations into a full-resolution `CGImage`.
    /// - Parameters:
    ///   - fullImage: Frozen display image (pixel dimensions = `canvasSize * backingScale`).
    ///   - canvasSize: Display logical size in AppKit points (origin bottom-left).
    ///   - selection: Selected rectangle in display-local AppKit points (origin bottom-left).
    ///   - annotations: Annotations in display-local AppKit points.
    public static func render(
        fullImage: CGImage,
        canvasSize: CGSize,
        selection: CGRect,
        annotations: [QuickCaptureAnnotation]
    ) -> CGImage? {
        guard canvasSize.width > 0, canvasSize.height > 0,
            selection.width >= 1, selection.height >= 1
        else { return nil }

        let scaleX = CGFloat(fullImage.width) / canvasSize.width
        let scaleY = CGFloat(fullImage.height) / canvasSize.height

        // CGImage.cropping uses top-left origin pixel coordinates.
        let cropX = max(0, Int((selection.minX * scaleX).rounded(.down)))
        let cropTopY = max(0, Int(((canvasSize.height - selection.maxY) * scaleY).rounded(.down)))
        let cropW = max(1, min(fullImage.width - cropX, Int((selection.width * scaleX).rounded())))
        let cropH = max(1, min(fullImage.height - cropTopY, Int((selection.height * scaleY).rounded())))

        let pixelCrop = CGRect(x: cropX, y: cropTopY, width: cropW, height: cropH)
        guard let cropped = fullImage.cropping(to: pixelCrop) else { return nil }

        let colorSpace = CGColorSpaceCreateDeviceRGB()
        guard
            let ctx = CGContext(
                data: nil,
                width: cropW,
                height: cropH,
                bitsPerComponent: 8,
                bytesPerRow: cropW * QuickCaptureMetrics.rgbaBytesPerPixel,
                space: colorSpace,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )
        else { return nil }

        ctx.interpolationQuality = .high
        ctx.draw(cropped, in: CGRect(x: 0, y: 0, width: cropW, height: cropH))

        // First apply blur/pixelation regions directly onto the pixel buffer before drawing vector strokes.
        for item in annotations {
            if case .blur(let blurRect) = item.kind {
                applyPixelation(
                    in: ctx,
                    bufferWidth: cropW,
                    bufferHeight: cropH,
                    selection: selection,
                    blurRect: blurRect,
                    scaleX: scaleX,
                    scaleY: scaleY,
                    blockSizePx: max(
                        QuickCaptureMetrics.blurMinBlockSizePx,
                        Int((CGFloat(QuickCaptureMetrics.blurBlockSizePx) * scaleX / 2.0).rounded()))
                )
            }
        }

        // Draw vector & text annotations in logical point space mapped onto the cropped pixel buffer.
        ctx.saveGState()
        ctx.scaleBy(x: scaleX, y: scaleY)
        ctx.translateBy(x: -selection.minX, y: -selection.minY)
        for item in annotations {
            if case .blur = item.kind { continue }
            drawAnnotation(item, in: ctx)
        }
        ctx.restoreGState()

        return ctx.makeImage()
    }

    /// Draws one annotation in AppKit point coordinates (origin bottom-left) onto `ctx`.
    /// Shared by both live canvas preview and final export rendering for 1:1 WYSIWYG parity.
    public static func drawAnnotation(_ item: QuickCaptureAnnotation, in ctx: CGContext) {
        ctx.saveGState()
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)

        switch item.kind {
        case .pen(let pts):
            guard !pts.isEmpty else { break }
            ctx.setStrokeColor(item.ink.nsColor.cgColor)
            ctx.setLineWidth(item.thickness)
            strokeSmoothPath(pts, in: ctx)

        case .marker(let pts):
            guard !pts.isEmpty else { break }
            let color = QuickCaptureMetrics.markerColor(for: item.ink.nsColor)
            ctx.setStrokeColor(color.cgColor)
            ctx.setLineWidth(item.thickness * QuickCaptureMetrics.markerWidthMultiplier)
            ctx.setLineCap(.square)
            strokeSmoothPath(pts, in: ctx)

        case .line(let start, let end):
            ctx.setStrokeColor(item.ink.nsColor.cgColor)
            ctx.setLineWidth(item.thickness)
            ctx.beginPath()
            ctx.move(to: start)
            ctx.addLine(to: end)
            ctx.strokePath()

        case .arrow(let start, let end):
            drawArrow(from: start, to: end, color: item.ink.nsColor.cgColor, width: item.thickness, in: ctx)

        case .rectangle(let rect):
            ctx.setStrokeColor(item.ink.nsColor.cgColor)
            ctx.setLineWidth(item.thickness)
            let path = CGPath(
                roundedRect: rect,
                cornerWidth: QuickCaptureMetrics.rectCornerRadius,
                cornerHeight: QuickCaptureMetrics.rectCornerRadius,
                transform: nil
            )
            ctx.addPath(path)
            ctx.strokePath()

        case .text(let origin, let text, let fontSize):
            drawText(text, at: origin, fontSize: fontSize, ink: item.ink.nsColor, in: ctx)

        case .blur:
            break
        }

        ctx.restoreGState()
    }

    /// Applies deterministic block-averaging pixelation inside `blurRect` directly in `ctx`'s RGBA8 buffer.
    /// Zero CoreImage GPU overhead, 100% deterministic, and irreversible redaction.
    public static func applyPixelation(
        in ctx: CGContext,
        bufferWidth: Int,
        bufferHeight: Int,
        selection: CGRect,
        blurRect: CGRect,
        scaleX: CGFloat,
        scaleY: CGFloat,
        blockSizePx: Int
    ) {
        guard let raw = ctx.data else { return }
        let clipped = blurRect.intersection(selection)
        guard !clipped.isNull, clipped.width >= 1, clipped.height >= 1 else { return }

        let bytesPerRow = ctx.bytesPerRow
        let pixels = raw.bindMemory(to: UInt8.self, capacity: bytesPerRow * bufferHeight)
        let block = max(QuickCaptureMetrics.blurMinBlockSizePx, blockSizePx)

        // CGContext memory row 0 is the TOP row of the image (flipped relative to AppKit y).
        let x0 = max(0, Int(((clipped.minX - selection.minX) * scaleX).rounded(.down)))
        let x1 = min(bufferWidth, Int(((clipped.maxX - selection.minX) * scaleX).rounded(.up)))
        let y0 = max(0, Int(((selection.maxY - clipped.maxY) * scaleY).rounded(.down)))
        let y1 = min(bufferHeight, Int(((selection.maxY - clipped.minY) * scaleY).rounded(.up)))
        guard x1 > x0, y1 > y0 else { return }

        var by = y0
        while by < y1 {
            let byEnd = min(by + block, y1)
            var bx = x0
            while bx < x1 {
                let bxEnd = min(bx + block, x1)
                var sumR = 0
                var sumG = 0
                var sumB = 0
                var sumA = 0
                var count = 0
                let stride = QuickCaptureMetrics.rgbaBytesPerPixel
                for py in by..<byEnd {
                    let rowBase = py * bytesPerRow
                    for px in bx..<bxEnd {
                        let pixelIndex = rowBase + px * stride
                        sumR += Int(pixels[pixelIndex + QuickCaptureMetrics.rgbaRedChannel])
                        sumG += Int(pixels[pixelIndex + QuickCaptureMetrics.rgbaGreenChannel])
                        sumB += Int(pixels[pixelIndex + QuickCaptureMetrics.rgbaBlueChannel])
                        sumA += Int(pixels[pixelIndex + QuickCaptureMetrics.rgbaAlphaChannel])
                        count += 1
                    }
                }
                if count > 0 {
                    let avgR = UInt8(sumR / count)
                    let avgG = UInt8(sumG / count)
                    let avgB = UInt8(sumB / count)
                    let avgA = UInt8(sumA / count)
                    for py in by..<byEnd {
                        let rowBase = py * bytesPerRow
                        for px in bx..<bxEnd {
                            let pixelIndex = rowBase + px * stride
                            pixels[pixelIndex + QuickCaptureMetrics.rgbaRedChannel] = avgR
                            pixels[pixelIndex + QuickCaptureMetrics.rgbaGreenChannel] = avgG
                            pixels[pixelIndex + QuickCaptureMetrics.rgbaBlueChannel] = avgB
                            pixels[pixelIndex + QuickCaptureMetrics.rgbaAlphaChannel] = avgA
                        }
                    }
                }
                bx += block
            }
            by += block
        }
    }

    /// Encodes a `CGImage` to lossless PNG bytes via `ImageIO`.
    public static func encodePNG(_ image: CGImage) -> Data? {
        let data = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil) else {
            return nil
        }
        CGImageDestinationAddImage(dest, image, nil)
        guard CGImageDestinationFinalize(dest) else { return nil }
        return data as Data
    }

    // MARK: - Vector Primitives

    private static func strokeSmoothPath(_ pts: [CGPoint], in ctx: CGContext) {
        if pts.count == 1 {
            let p = pts[0]
            ctx.beginPath()
            ctx.move(to: p)
            ctx.addLine(to: CGPoint(x: p.x + 0.1, y: p.y + 0.1))
            ctx.strokePath()
            return
        }
        ctx.beginPath()
        ctx.move(to: pts[0])
        if pts.count == 2 {
            ctx.addLine(to: pts[1])
        } else {
            for i in 1..<(pts.count - 1) {
                let mid = CGPoint(x: (pts[i].x + pts[i + 1].x) * 0.5, y: (pts[i].y + pts[i + 1].y) * 0.5)
                ctx.addQuadCurve(to: mid, control: pts[i])
            }
            ctx.addLine(to: pts[pts.count - 1])
        }
        ctx.strokePath()
    }

    private static func drawArrow(
        from start: CGPoint,
        to end: CGPoint,
        color: CGColor,
        width: CGFloat,
        in ctx: CGContext
    ) {
        let dx = end.x - start.x
        let dy = end.y - start.y
        let length = hypot(dx, dy)
        guard length > 0.5 else { return }

        let angle = atan2(dy, dx)
        let headLen = max(QuickCaptureMetrics.arrowHeadMinLength, width * QuickCaptureMetrics.arrowHeadLengthMultiplier)
        let clampedHead = min(headLen, length * 0.65)
        let shaftEnd = CGPoint(
            x: end.x - cos(angle) * clampedHead * 0.72,
            y: end.y - sin(angle) * clampedHead * 0.72
        )

        ctx.setStrokeColor(color)
        ctx.setLineWidth(width)
        ctx.beginPath()
        ctx.move(to: start)
        ctx.addLine(to: shaftEnd)
        ctx.strokePath()

        let leftWing = CGPoint(
            x: end.x - clampedHead * cos(angle - QuickCaptureMetrics.arrowHeadAngleRad),
            y: end.y - clampedHead * sin(angle - QuickCaptureMetrics.arrowHeadAngleRad)
        )
        let rightWing = CGPoint(
            x: end.x - clampedHead * cos(angle + QuickCaptureMetrics.arrowHeadAngleRad),
            y: end.y - clampedHead * sin(angle + QuickCaptureMetrics.arrowHeadAngleRad)
        )

        ctx.setFillColor(color)
        ctx.beginPath()
        ctx.move(to: end)
        ctx.addLine(to: leftWing)
        ctx.addLine(to: rightWing)
        ctx.closePath()
        ctx.fillPath()
    }

    private static func drawText(
        _ text: String,
        at origin: CGPoint,
        fontSize: CGFloat,
        ink: NSColor,
        in ctx: CGContext
    ) {
        let font = QuickCaptureMetrics.annotationTextFont(size: fontSize)
        let attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: ink,
            .strokeColor: QuickCaptureMetrics.textOutlineColor,
            .strokeWidth: QuickCaptureMetrics.textOutlineWidth,
        ]
        let attrStr = NSAttributedString(string: text, attributes: attrs)
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        attrStr.draw(at: origin)
        NSGraphicsContext.restoreGraphicsState()
    }
}
