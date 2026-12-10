import AppKit
import CoreImage
import FlashCore
import ImageIO
import Vision

/// Crisp QR code image rendering with a 4-module quiet zone and nearest-neighbor scaling.
public enum QRRenderer {
    public static let quietZoneModules = 4
    public static let defaultModulePixels = 8

    /// Renders `qr` into a crisp `NSImage` and its PNG bytes.
    public static func render(
        _ qr: QRCode, modulePixels: Int = defaultModulePixels
    ) -> (image: NSImage, png: Data)? {
        let size = qr.size
        guard size > 0, modulePixels > 0 else { return nil }
        let bytes = Array(qr.modules.utf8)
        guard bytes.count == size * size else { return nil }

        let totalModules = size + 2 * quietZoneModules
        let pixelSide = totalModules * modulePixels
        guard
            let rep = NSBitmapImageRep(
                bitmapDataPlanes: nil,
                pixelsWide: pixelSide,
                pixelsHigh: pixelSide,
                bitsPerSample: 8,
                samplesPerPixel: 4,
                hasAlpha: true,
                isPlanar: false,
                colorSpaceName: .calibratedRGB,
                bytesPerRow: 0,
                bitsPerPixel: 0
            )
        else { return nil }

        let bg = FlashColor.qrBackground
        let fg = FlashColor.qrModule

        NSGraphicsContext.saveGraphicsState()
        guard let ctx = NSGraphicsContext(bitmapImageRep: rep) else {
            NSGraphicsContext.restoreGraphicsState()
            return nil
        }
        NSGraphicsContext.current = ctx
        ctx.imageInterpolation = .none
        ctx.shouldAntialias = false

        bg.setFill()
        NSBezierPath.fill(NSRect(x: 0, y: 0, width: pixelSide, height: pixelSide))

        fg.setFill()
        for row in 0..<size {
            for col in 0..<size where bytes[row * size + col] == UInt8(ascii: "1") {
                let x = (col + quietZoneModules) * modulePixels
                // Flip vertically so row 0 is at the top of the rendered image.
                let y = (totalModules - 1 - (row + quietZoneModules)) * modulePixels
                NSBezierPath.fill(NSRect(x: x, y: y, width: modulePixels, height: modulePixels))
            }
        }
        NSGraphicsContext.restoreGraphicsState()

        guard let png = rep.representation(using: .png, properties: [:]) else { return nil }
        let image = NSImage(size: NSSize(width: pixelSide, height: pixelSide))
        image.addRepresentation(rep)
        return (image, png)
    }
}

/// Offline Vision QR decoder for image clips.
public enum QRDecoder {
    /// Decodes every QR code present in `imageData` (PNG/TIFF/etc.), returning payloads in
    /// observation order. Never logs payload contents.
    public static func decode(imageData: Data) async -> [String] {
        guard let source = CGImageSourceCreateWithData(imageData as CFData, nil),
            let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else { return [] }
        return await decode(cgImage: cgImage)
    }

    public static func decode(cgImage: CGImage) async -> [String] {
        let request = VNDetectBarcodesRequest()
        request.symbologies = [.qr]
        let handler = VNImageRequestHandler(cgImage: cgImage, options: [:])
        if (try? handler.perform([request])) != nil, let observations = request.results {
            let found = observations.compactMap { obs -> String? in
                guard let text = obs.payloadStringValue, !text.isEmpty else { return nil }
                return text
            }
            if !found.isEmpty {
                return found
            }
        }
        // Vision skips Version 40 QR codes on some macOS releases; fall back to CoreImage's QR detector.
        let detector = CIDetector(
            ofType: CIDetectorTypeQRCode,
            context: CIContext(),
            options: [CIDetectorAccuracy: CIDetectorAccuracyHigh]
        )
        let features = detector?.features(in: CIImage(cgImage: cgImage)) ?? []
        return features.compactMap { feature in
            guard let qr = feature as? CIQRCodeFeature, let text = qr.messageString, !text.isEmpty else {
                return nil
            }
            return text
        }
    }
}
