import AppKit
import Foundation

/// The clipboard writes the steps make themselves, each with the test prefix.
enum PasteboardGuard {
    static func write(_ text: String, extraTypes: [String] = []) {
        let board = NSPasteboard.general
        board.clearContents()
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        for type in extraTypes {
            item.setData(Data(), forType: NSPasteboard.PasteboardType(type))
        }
        board.writeObjects([item])
    }

    static func writeHTML(_ text: String, html: String) {
        let board = NSPasteboard.general
        board.clearContents()
        let item = NSPasteboardItem()
        item.setString(text, forType: .string)
        item.setString(html, forType: .html)
        board.writeObjects([item])
    }

    static func writePNG(_ data: Data) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setData(data, forType: .png)
    }

    static func writeTIFF(_ data: Data) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setData(data, forType: .tiff)
    }

    static var string: String? { NSPasteboard.general.string(forType: .string) }
    static var changeCount: Int { NSPasteboard.general.changeCount }

    /// A `sidePixels` x `sidePixels` noise image as PNG or TIFF.
    static func image(sidePixels: Int, png: Bool) -> Data? {
        guard
            let rep = NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: sidePixels, pixelsHigh: sidePixels, bitsPerSample: 8,
                samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0,
                bitsPerPixel: 0)
        else { return nil }
        // Noise, so the PNG does not compress to nothing.
        if let pixels = rep.bitmapData {
            for index in 0..<(rep.bytesPerRow * sidePixels) {
                pixels[index] = UInt8.random(in: 0...255)
            }
        }
        return rep.representation(using: png ? .png : .tiff, properties: [:])
    }
}
