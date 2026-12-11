import AppKit
import CoreGraphics
import FlashCore
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers

@testable import FlashKit

private final class FakeBackgroundRemover: ImageBackgroundRemoving, @unchecked Sendable {
    private let lock = NSLock()
    private var calls: [(input: URL, output: URL)] = []

    func removeBackground(inputURL: URL, outputURL: URL) throws {
        lock.withLock { calls.append((inputURL, outputURL)) }
        try Data("masked-png".utf8).write(to: outputURL)
    }

    func callCount() -> Int {
        lock.withLock { calls.count }
    }
}

private final class RecordedLines: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [String] = []

    func append(_ line: String) {
        lock.withLock { items.append(line) }
    }

    func snapshot() -> [String] {
        lock.withLock { items }
    }
}

private func writeSyntheticPNG(to url: URL, width: Int, height: Int) throws {
    let colorSpace = CGColorSpaceCreateDeviceRGB()
    let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
    guard
        let ctx = CGContext(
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
    ctx.setFillColor(CGColor(red: 0.2, green: 0.6, blue: 0.9, alpha: 1.0))
    ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
    guard let image = ctx.makeImage(),
        let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil)
    else {
        throw ImageToolError.encodeFailed
    }
    CGImageDestinationAddImage(dest, image, nil)
    guard CGImageDestinationFinalize(dest) else {
        throw ImageToolError.writeFailed
    }
}

private func imageDimensions(at url: URL) throws -> (width: Int, height: Int) {
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
        let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
    else {
        throw ImageToolError.unreadableSource
    }
    return (image.width, image.height)
}

@Suite struct Pack16GKitTests {
    @Test @MainActor func scopesSymbolsAndListNamesMatchContract() {
        #expect(LauncherController.searchScope(for: .imageTools) == .imageTools)
        #expect(SessionScope.imageTools.allowsEmptyQuery)

        let symbol = CommandSymbols.symbol(forIconKey: "files.image_tools")
        #expect(CommandSymbols.ownSymbol(forIconKey: "files.image_tools") == symbol)
        #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil)
        #expect(ActionExecutor.knownListNames.contains("image_tools"))
    }

    @Test func imageToolRunnerPerformsRealResizeCompressConvertAndFakeRemoveBg() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(
            "flash-pack16g-kit-\(UUID().uuidString)", isDirectory: true
        )
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let src = dir.appendingPathComponent("input.png")
        try writeSyntheticPNG(to: src, width: 200, height: 100)

        let fakeBg = FakeBackgroundRemover()
        let runner = ImageToolRunner(recordMode: false, backgroundRemover: fakeBg)

        // 1. Resize 50% -> 100x50 PNG.
        let resizedURL = dir.appendingPathComponent("input_50pct.png")
        let resizeOutcome = runner.run(
            ImageToolJob(
                op: "resize",
                percent: 50,
                items: [ImageToolItem(input: src.path, output: resizedURL.path)]
            )
        )
        #expect(resizeOutcome == .succeeded(count: 1, firstOutput: resizedURL.path))
        let dims = try imageDimensions(at: resizedURL)
        #expect(dims.width == 100)
        #expect(dims.height == 50)

        // 2. Convert PNG -> JPG.
        let jpgURL = dir.appendingPathComponent("input.jpg")
        let convertOutcome = runner.run(
            ImageToolJob(
                op: "convert",
                format: "jpg",
                items: [ImageToolItem(input: src.path, output: jpgURL.path)]
            )
        )
        #expect(convertOutcome == .succeeded(count: 1, firstOutput: jpgURL.path))
        let jpgDims = try imageDimensions(at: jpgURL)
        #expect(jpgDims.width == 200)
        #expect(jpgDims.height == 100)

        // 3. Compress JPG at quality 70.
        let compURL = dir.appendingPathComponent("input_q70.jpg")
        let compOutcome = runner.run(
            ImageToolJob(
                op: "compress",
                quality: 70,
                items: [ImageToolItem(input: jpgURL.path, output: compURL.path)]
            )
        )
        #expect(compOutcome == .succeeded(count: 1, firstOutput: compURL.path))
        #expect(FileManager.default.fileExists(atPath: compURL.path))

        // 4. Remove background via injected Vision seam (never loads Vision framework at rest).
        let nobgURL = dir.appendingPathComponent("input_nobg.png")
        let bgOutcome = runner.run(
            ImageToolJob(
                op: "remove_bg",
                format: "png",
                items: [ImageToolItem(input: src.path, output: nobgURL.path)]
            )
        )
        #expect(bgOutcome == .succeeded(count: 1, firstOutput: nobgURL.path))
        #expect(fakeBg.callCount() == 1)
        #expect(FileManager.default.fileExists(atPath: nobgURL.path))
    }

    @Test func recordModeRecordsWithoutTouchingDiskOrVision() throws {
        let fakeBg = FakeBackgroundRemover()
        let recorded = RecordedLines()
        let runner = ImageToolRunner(
            recordMode: true,
            backgroundRemover: fakeBg,
            recordHook: { line in
                recorded.append(line)
            }
        )
        let job = ImageToolJob(
            op: "remove_bg",
            format: "png",
            items: [ImageToolItem(input: "/nonexistent/in.png", output: "/nonexistent/out.png")]
        )
        let outcome = runner.run(job)
        #expect(outcome == .recorded(op: "remove_bg", count: 1))
        #expect(fakeBg.callCount() == 0)
        #expect(recorded.snapshot() == ["program image_tools"])
    }
}
