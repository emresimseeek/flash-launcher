import CoreGraphics
import CoreImage
import Foundation
import ImageIO
import UniformTypeIdentifiers
import Vision

/// One input/output image file pair inside an `ImageToolJob`.
public struct ImageToolItem: Codable, Equatable, Sendable {
    public let input: String
    public let output: String

    public init(input: String, output: String) {
        self.input = input
        self.output = output
    }
}

/// Structured job decoded from `Action::RunProgram("image_tools:<json>")`.
public struct ImageToolJob: Codable, Equatable, Sendable {
    public let op: String
    public let width: Int?
    public let height: Int?
    public let percent: Int?
    public let quality: Int?
    public let format: String?
    public let items: [ImageToolItem]

    public static let programPrefix = "image_tools:"

    public init(
        op: String,
        width: Int? = nil,
        height: Int? = nil,
        percent: Int? = nil,
        quality: Int? = nil,
        format: String? = nil,
        items: [ImageToolItem]
    ) {
        self.op = op
        self.width = width
        self.height = height
        self.percent = percent
        self.quality = quality
        self.format = format
        self.items = items
    }

    /// Parses an `Action::RunProgram` payload starting with `"image_tools:"`.
    public static func parse(programKey: String) -> ImageToolJob? {
        guard programKey.hasPrefix(programPrefix) else { return nil }
        let json = String(programKey.dropFirst(programPrefix.count))
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(ImageToolJob.self, from: data)
    }
}

/// Outcome of executing an [`ImageToolJob`].
public enum ImageToolOutcome: Equatable, Sendable {
    /// All items completed; carries count and first output path.
    case succeeded(count: Int, firstOutput: String)
    /// Recorded without touching disk or Vision (`--system-runner record`).
    case recorded(op: String, count: Int)
    /// Operation failed with a privacy-safe user message (never includes paths).
    case failed(message: String)
}

/// Seam for foreground subject extraction so Vision is instantiated lazily per call (preserving
/// `-delay_framework Vision`) and tests can replace it deterministically without ML inference.
public protocol ImageBackgroundRemoving: Sendable {
    func removeBackground(inputURL: URL, outputURL: URL) throws
}

/// Errors thrown by [`ImageToolRunner`] or [`VisionBackgroundRemover`].
public enum ImageToolError: Error, Equatable, Sendable {
    case unreadableSource
    case invalidDimensions
    case unsupportedFormat
    case encodeFailed
    case visionUnavailable
    case noForegroundSubject
    case writeFailed
}

/// Live macOS 14+ Vision foreground instance mask remover. Holds no Vision objects at rest.
public struct VisionBackgroundRemover: ImageBackgroundRemoving {
    public init() {}

    public func removeBackground(inputURL: URL, outputURL: URL) throws {
        guard #available(macOS 14.0, *) else {
            throw ImageToolError.visionUnavailable
        }
        let request = VNGenerateForegroundInstanceMaskRequest()
        let handler = VNImageRequestHandler(url: inputURL, options: [:])
        try handler.perform([request])
        guard let observation = request.results?.first, !observation.allInstances.isEmpty else {
            throw ImageToolError.noForegroundSubject
        }
        let pixelBuffer = try observation.generateMaskedImage(
            ofInstances: observation.allInstances,
            from: handler,
            croppedToInstancesExtent: false
        )
        let ciImage = CIImage(cvPixelBuffer: pixelBuffer)
        let context = CIContext()
        guard let cgImage = context.createCGImage(ciImage, from: ciImage.extent) else {
            throw ImageToolError.encodeFailed
        }
        try ImageToolRunner.writeImage(cgImage, to: outputURL, utType: UTType.png.identifier, quality: nil)
    }
}

/// Executes local image resize, compress, format conversion (`ImageIO` + `CoreGraphics`), and
/// background removal (`Vision`) jobs off the main thread.
public struct ImageToolRunner: Sendable {
    private let recordMode: Bool
    private let backgroundRemover: any ImageBackgroundRemoving
    private let recordHook: (@Sendable (String) -> Void)?

    public init(
        recordMode: Bool = false,
        backgroundRemover: any ImageBackgroundRemoving = VisionBackgroundRemover(),
        recordHook: (@Sendable (String) -> Void)? = nil
    ) {
        self.recordMode = recordMode
        self.backgroundRemover = backgroundRemover
        self.recordHook = recordHook
    }

    /// Runs `job` synchronously; call on a background queue from UI code.
    public func run(_ job: ImageToolJob) -> ImageToolOutcome {
        guard !job.items.isEmpty else {
            return .failed(message: "No images to process")
        }
        if recordMode {
            recordHook?("program image_tools")
            return .recorded(op: job.op, count: job.items.count)
        }

        var succeeded = 0
        var firstOutput = ""
        var lastError: ImageToolError?

        for item in job.items {
            let inputURL = URL(filePath: item.input)
            let outputURL = URL(filePath: item.output)
            do {
                switch job.op {
                case "resize":
                    try runResize(
                        inputURL: inputURL,
                        outputURL: outputURL,
                        width: job.width,
                        height: job.height,
                        percent: job.percent
                    )
                case "compress":
                    let quality = Double(max(1, min(100, job.quality ?? 80))) / 100.0
                    try runCompress(inputURL: inputURL, outputURL: outputURL, quality: quality)
                case "convert":
                    guard let fmt = job.format else { throw ImageToolError.unsupportedFormat }
                    try runConvert(inputURL: inputURL, outputURL: outputURL, format: fmt)
                case "remove_bg":
                    try backgroundRemover.removeBackground(inputURL: inputURL, outputURL: outputURL)
                default:
                    throw ImageToolError.unsupportedFormat
                }
                if firstOutput.isEmpty {
                    firstOutput = item.output
                }
                succeeded += 1
            } catch let err as ImageToolError {
                lastError = err
            } catch {
                lastError = .writeFailed
            }
        }

        if succeeded == 0 {
            return .failed(message: Self.userMessage(for: lastError ?? .writeFailed))
        }
        return .succeeded(count: succeeded, firstOutput: firstOutput)
    }

    /// Computes output pixel dimensions preserving aspect ratio.
    public static func targetSize(
        sourceWidth: Int,
        sourceHeight: Int,
        width: Int?,
        height: Int?,
        percent: Int?
    ) -> (width: Int, height: Int)? {
        guard sourceWidth > 0, sourceHeight > 0 else { return nil }
        if let pct = percent, pct > 0 {
            let outW = max(1, Int((Double(sourceWidth) * Double(pct) / 100.0).rounded()))
            let outH = max(1, Int((Double(sourceHeight) * Double(pct) / 100.0).rounded()))
            return (outW, outH)
        }
        if let maxW = width, let maxH = height, maxW > 0, maxH > 0 {
            let scale = min(Double(maxW) / Double(sourceWidth), Double(maxH) / Double(sourceHeight))
            let outW = max(1, Int((Double(sourceWidth) * scale).rounded()))
            let outH = max(1, Int((Double(sourceHeight) * scale).rounded()))
            return (outW, outH)
        }
        if let maxW = width, maxW > 0 {
            let scale = Double(maxW) / Double(sourceWidth)
            let outH = max(1, Int((Double(sourceHeight) * scale).rounded()))
            return (maxW, outH)
        }
        return nil
    }

    private func runResize(
        inputURL: URL,
        outputURL: URL,
        width: Int?,
        height: Int?,
        percent: Int?
    ) throws {
        let source = try Self.loadCGImage(from: inputURL)
        guard
            let target = Self.targetSize(
                sourceWidth: source.width,
                sourceHeight: source.height,
                width: width,
                height: height,
                percent: percent
            )
        else {
            throw ImageToolError.invalidDimensions
        }
        let utType = try Self.utTypeIdentifier(forExtension: outputURL.pathExtension)
        let opaque = utType == UTType.jpeg.identifier
        let resized = try Self.scaleImage(source, width: target.width, height: target.height, opaque: opaque)
        try Self.writeImage(resized, to: outputURL, utType: utType, quality: opaque ? 0.9 : nil)
    }

    private func runCompress(inputURL: URL, outputURL: URL, quality: Double) throws {
        let source = try Self.loadCGImage(from: inputURL)
        let utType = try Self.utTypeIdentifier(forExtension: outputURL.pathExtension)
        let imageToWrite: CGImage
        if utType == UTType.jpeg.identifier {
            imageToWrite = try Self.scaleImage(source, width: source.width, height: source.height, opaque: true)
        } else {
            imageToWrite = source
        }
        try Self.writeImage(imageToWrite, to: outputURL, utType: utType, quality: quality)
    }

    private func runConvert(inputURL: URL, outputURL: URL, format: String) throws {
        let source = try Self.loadCGImage(from: inputURL)
        let utType = try Self.utTypeIdentifier(forExtension: format)
        let imageToWrite: CGImage
        if utType == UTType.jpeg.identifier {
            imageToWrite = try Self.scaleImage(source, width: source.width, height: source.height, opaque: true)
        } else {
            imageToWrite = source
        }
        let quality: Double? = utType == UTType.png.identifier ? nil : 0.9
        try Self.writeImage(imageToWrite, to: outputURL, utType: utType, quality: quality)
    }

    static func loadCGImage(from url: URL) throws -> CGImage {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
            let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else {
            throw ImageToolError.unreadableSource
        }
        return image
    }

    static func scaleImage(_ image: CGImage, width: Int, height: Int, opaque: Bool) throws -> CGImage {
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let bitmapInfo: UInt32 =
            opaque
            ? CGImageAlphaInfo.noneSkipLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
            : CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
        guard
            let context = CGContext(
                data: nil,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: 0,
                space: colorSpace,
                bitmapInfo: bitmapInfo
            )
        else {
            throw ImageToolError.encodeFailed
        }
        if opaque {
            context.setFillColor(red: 1, green: 1, blue: 1, alpha: 1)
            context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        }
        context.interpolationQuality = .high
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        guard let out = context.makeImage() else {
            throw ImageToolError.encodeFailed
        }
        return out
    }

    static func utTypeIdentifier(forExtension ext: String) throws -> String {
        switch ext.lowercased() {
        case "png":
            return UTType.png.identifier
        case "jpg", "jpeg":
            return UTType.jpeg.identifier
        case "heic":
            return UTType.heic.identifier
        case "tiff", "tif":
            return UTType.tiff.identifier
        case "webp":
            let webp = UTType.webP.identifier
            let supported = (CGImageDestinationCopyTypeIdentifiers() as? [String]) ?? []
            guard supported.contains(webp) else {
                throw ImageToolError.unsupportedFormat
            }
            return webp
        default:
            throw ImageToolError.unsupportedFormat
        }
    }

    static func writeImage(_ image: CGImage, to url: URL, utType: String, quality: Double?) throws {
        guard let dest = CGImageDestinationCreateWithURL(url as CFURL, utType as CFString, 1, nil) else {
            throw ImageToolError.encodeFailed
        }
        var props: [CFString: Any] = [:]
        if let quality {
            props[kCGImageDestinationLossyCompressionQuality] = quality
        }
        CGImageDestinationAddImage(dest, image, props.isEmpty ? nil : props as CFDictionary)
        guard CGImageDestinationFinalize(dest) else {
            throw ImageToolError.writeFailed
        }
    }

    public static func userMessage(for error: ImageToolError) -> String {
        switch error {
        case .unreadableSource: "Could not read the source image"
        case .invalidDimensions: "Invalid target image size"
        case .unsupportedFormat: "Image format is not supported on this Mac"
        case .encodeFailed: "Could not encode output image"
        case .visionUnavailable: "Background removal requires macOS 14 or newer"
        case .noForegroundSubject: "No foreground subject found in image"
        case .writeFailed: "Could not save the processed image"
        }
    }
}
