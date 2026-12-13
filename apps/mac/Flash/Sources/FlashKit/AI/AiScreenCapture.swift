import AppKit
import CoreGraphics
import Foundation

/// Takes one picture of the active display for `@screen`; faked in tests.
@MainActor
public protocol AiScreenCapturing: AnyObject {
    var hasPermission: Bool { get }
    func requestPermission()
    /// The active display as a downscaled PNG, or nil when the capture failed.
    func capturePNG(completion: @escaping @MainActor (Data?) -> Void)
}

/// Live `AiScreenCapturing` over the Quick Capture driver, which already holds the Screen
/// Recording check and the cached ScreenCaptureKit filter; nothing is drawn on screen. The driver
/// is made on the first `@screen`, so a session that never asks for one never builds it.
@MainActor
public final class LiveAiScreenCapture: AiScreenCapturing {
    private let makeDriver: @MainActor () -> QuickCaptureDriver
    private var made: QuickCaptureDriver?

    public init(makeDriver: @escaping @MainActor () -> QuickCaptureDriver) {
        self.makeDriver = makeDriver
    }

    private var driver: QuickCaptureDriver {
        if let made { return made }
        let created = makeDriver()
        made = created
        return created
    }

    public var hasPermission: Bool { driver.hasScreenRecordingPermission() }

    public func requestPermission() {
        driver.requestScreenRecordingPermission()
    }

    public func capturePNG(completion: @escaping @MainActor (Data?) -> Void) {
        driver.captureActiveDisplay { capture in
            completion(capture.flatMap { Self.downscaledPNG($0.image, maxPixels: AiMetrics.screenMaxPixels) })
        }
    }

    /// `image` scaled to fit `maxPixels` on its long side, as PNG.
    public static func downscaledPNG(_ image: CGImage, maxPixels: Int) -> Data? {
        let longSide = max(image.width, image.height)
        var output = image
        if longSide > maxPixels, maxPixels > 0 {
            let scale = Double(maxPixels) / Double(longSide)
            let width = max(1, Int((Double(image.width) * scale).rounded()))
            let height = max(1, Int((Double(image.height) * scale).rounded()))
            guard let space = CGColorSpace(name: CGColorSpace.sRGB),
                let ctx = CGContext(
                    data: nil, width: width, height: height, bitsPerComponent: 8,
                    bytesPerRow: width * QuickCaptureMetrics.rgbaBytesPerPixel, space: space,
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
            else { return nil }
            ctx.interpolationQuality = .high
            ctx.draw(image, in: CGRect(origin: .zero, size: CGSize(width: width, height: height)))
            guard let scaled = ctx.makeImage() else { return nil }
            output = scaled
        }
        return NSBitmapImageRep(cgImage: output).representation(using: .png, properties: [:])
    }
}

/// Records captures for tests and `--system-runner record` launches.
@MainActor
public final class RecordingAiScreenCapture: AiScreenCapturing {
    public var hasPermission = true
    public private(set) var requests = 0
    public private(set) var captures = 0
    public var png: Data? = Data([0x89, 0x50, 0x4E, 0x47])

    public init() {}

    public func requestPermission() {
        requests += 1
    }

    public func capturePNG(completion: @escaping @MainActor (Data?) -> Void) {
        captures += 1
        completion(png)
    }
}

/// The `@screen` flow both AI windows share: ask for Screen Recording when needed, else capture.
@MainActor
enum AiScreenAttach {
    /// Calls `done` with the attachment (nil when there is none) and the line to show.
    static func run(_ capture: AiScreenCapturing?, done: @escaping @MainActor (AiImageAttachment?, String) -> Void) {
        guard let capture else {
            done(nil, "Screen capture is not available")
            return
        }
        guard capture.hasPermission else {
            capture.requestPermission()
            done(nil, "Allow Screen Recording for Flash, then try @screen again")
            return
        }
        capture.capturePNG { png in
            guard let png else {
                done(nil, "The screen could not be captured")
                return
            }
            done(AiImageAttachment(base64: png.base64EncodedString()), "Screen attached")
        }
    }
}
