import AppKit
import CoreGraphics
import Foundation
import ImageIO
import Testing

@testable import FlashKit

@Suite("Scrolling Capture Stitcher HUD")
@MainActor
struct ScrollStitcherTests {
    /// Generates a deterministic top-down RGBA `CGImage` where every content row has a unique
    /// RGB signature derived from `y + rowSeedOffset`. When `stickyHeaderHeight > 0`, rows
    /// `0..<stickyHeaderHeight` are painted with a constant fixed navbar color.
    private static func makeSyntheticFrame(
        width: Int,
        height: Int,
        rowSeedOffset: Int,
        stickyHeaderHeight: Int = 0
    ) throws -> CGImage {
        let rowBytes = width * 4
        var pixels = [UInt8](repeating: 255, count: rowBytes * height)
        for row in 0..<height {
            let isSticky = row < stickyHeaderHeight
            let contentRow = row + rowSeedOffset
            let r = isSticky ? UInt8(42) : UInt8((contentRow * 7 + 19) % 251)
            let g = isSticky ? UInt8(42) : UInt8((contentRow * 13 + 53) % 251)
            let b = isSticky ? UInt8(42) : UInt8((contentRow * 29 + 97) % 251)
            let rowStart = row * rowBytes
            for col in 0..<width {
                let offset = rowStart + col * 4
                pixels[offset] = isSticky ? r : UInt8((Int(r) + col) % 255)
                pixels[offset + 1] = g
                pixels[offset + 2] = b
                pixels[offset + 3] = 255
            }
        }
        let bitmapInfo = CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let image: CGImage? = pixels.withUnsafeMutableBytes { rawBuf in
            guard let base = rawBuf.baseAddress,
                let ctx = CGContext(
                    data: base,
                    width: width,
                    height: height,
                    bitsPerComponent: 8,
                    bytesPerRow: rowBytes,
                    space: colorSpace,
                    bitmapInfo: bitmapInfo
                )
            else {
                return nil
            }
            return ctx.makeImage()
        }
        return try #require(image)
    }

    @Test func exactPixelOverlapDetectionAndStitchedHeight() throws {
        // Two 120x100 frames from a 120x170 master: exact 30 px vertical overlap (rows 70..<100).
        let frame1 = try Self.makeSyntheticFrame(width: 120, height: 100, rowSeedOffset: 0)
        let frame2 = try Self.makeSyntheticFrame(width: 120, height: 100, rowSeedOffset: 70)

        let match = ScrollStitcherEngine.detectVerticalOverlap(top: frame1, bottom: frame2)
        #expect(match.overlapPx == 30)
        #expect(match.confidencePercent == 100)

        let output = try #require(
            ScrollStitcherEngine.stitchFrames([frame1, frame2], overlaps: [0, match.overlapPx])
        )
        #expect(output.width == 120)
        #expect(output.height == 170)
        #expect(output.totalOverlapPx == 30)
        #expect(!output.wasHeightClamped)

        // Verify pixel continuity at top (row 0), seam (row 100), and bottom (row 169).
        let stitchedRGBA = try #require(ScrollStitcherEngine.extractRGBA(from: output.image, cropWidth: 120))
        let rowBytes = 120 * 4
        #expect(stitchedRGBA[1] == UInt8((0 * 13 + 53) % 251))
        #expect(stitchedRGBA[100 * rowBytes + 1] == UInt8((100 * 13 + 53) % 251))
        #expect(stitchedRGBA[169 * rowBytes + 1] == UInt8((169 * 13 + 53) % 251))
    }

    @Test func stickyHeaderSkipAndManualOverlapFineTuning() throws {
        // Both frames have a fixed 20 px gray navbar; below it, frame 1 shows rows 20..<100
        // and frame 2 shows rows 70..<150 (exact 30 px content overlap).
        let frame1 = try Self.makeSyntheticFrame(
            width: 120, height: 100, rowSeedOffset: 0, stickyHeaderHeight: 20
        )
        let frame2 = try Self.makeSyntheticFrame(
            width: 120, height: 100, rowSeedOffset: 50, stickyHeaderHeight: 20
        )

        let match = ScrollStitcherEngine.detectVerticalOverlap(
            top: frame1,
            bottom: frame2,
            stickyHeaderPx: 20,
            stickyFooterPx: 0
        )
        #expect(match.overlapPx == 30)
        #expect(match.confidencePercent == 100)

        let model = ScrollStitcherModel()
        model.setStickyHeaderPx(20)
        #expect(model.appendFrame(frame1, source: .clipboard))
        #expect(model.appendFrame(frame2, source: .clipboard))
        #expect(model.frames[1].detectedOverlapPx == 30)

        let output = try #require(model.buildStitchedOutput())
        #expect(output.width == 120)
        #expect(output.height == 150)

        // Manual +/- 4 px fine-tuning updates effective overlap cleanly.
        #expect(model.adjustOverlap(at: 1, deltaPx: 4))
        #expect(model.frames[1].effectiveOverlapPx == 34)
        #expect(model.adjustOverlap(at: 1, deltaPx: -4))
        #expect(model.frames[1].effectiveOverlapPx == 30)
    }

    @Test func oomSafetyCaps32FramesAnd16384PxOutputHeight() throws {
        let tinyFrame = try Self.makeSyntheticFrame(width: 24, height: 24, rowSeedOffset: 0)
        let model = ScrollStitcherModel()
        for idx in 0..<35 {
            let added = model.appendFrame(tinyFrame, source: .file)
            if idx < ScrollStitcherMetrics.maxFrames {
                #expect(added)
            } else {
                #expect(!added)
            }
        }
        #expect(model.frames.count == ScrollStitcherMetrics.maxFrames)

        // 20 non-overlapping 16x1000 frames would total 20,000 px -> clamped safely at 16,384 px.
        let tallFrame = try Self.makeSyntheticFrame(width: 16, height: 1000, rowSeedOffset: 0)
        let frames = Array(repeating: tallFrame, count: 20)
        let zeroOverlaps = Array(repeating: 0, count: 20)
        let output = try #require(
            ScrollStitcherEngine.stitchFrames(frames, overlaps: zeroOverlaps)
        )
        #expect(output.height == ScrollStitcherMetrics.maxOutputHeight)
        #expect(output.wasHeightClamped)
    }

    @Test func collisionFreePngExportNamingAndDiskRoundTrip() throws {
        let scratch = Scratch("scroll-stitcher-export")
        let fixedDate = Date(timeIntervalSince1970: 1_765_000_000)

        let firstURL = ScrollStitcherEngine.uniqueExportURL(in: scratch.url, now: fixedDate)
        #expect(firstURL.lastPathComponent.hasPrefix(ScrollStitcherMetrics.exportFilePrefix))
        #expect(firstURL.pathExtension == "png")

        let frame1 = try Self.makeSyntheticFrame(width: 120, height: 100, rowSeedOffset: 0)
        let frame2 = try Self.makeSyntheticFrame(width: 120, height: 100, rowSeedOffset: 70)
        let stitched = try #require(ScrollStitcherEngine.stitchFrames([frame1, frame2], overlaps: [0, 30]))
        #expect(ScrollStitcherEngine.writePNG(stitched.image, to: firstURL))

        // Second call with the same timestamp never overwrites `firstURL`; returns `-2.png`.
        let secondURL = ScrollStitcherEngine.uniqueExportURL(in: scratch.url, now: fixedDate)
        #expect(secondURL != firstURL)
        #expect(secondURL.lastPathComponent.hasSuffix("-2.png"))

        // Read back PNG from disk to verify valid ImageIO encoding and dimensions.
        let source = try #require(CGImageSourceCreateWithURL(firstURL as CFURL, nil))
        let decoded = try #require(CGImageSourceCreateImageAtIndex(source, 0, nil))
        #expect(decoded.width == 120)
        #expect(decoded.height == 170)
    }

    @Test func zeroSensitivePathOrClipboardLoggingNegativeTest() throws {
        let secretPath1 = "/Users/alice/ConfidentialClients/BoardDeck/FinancialSlide1.png"
        let secretPath2 = "/Users/alice/ConfidentialClients/BoardDeck/FinancialSlide2.png"
        let frame1 = try Self.makeSyntheticFrame(width: 100, height: 80, rowSeedOffset: 0)
        let frame2 = try Self.makeSyntheticFrame(width: 100, height: 80, rowSeedOffset: 50)

        let driver = RecordingScrollStitcherDriver()
        driver.stubImagesByPath[secretPath1] = frame1
        driver.stubImagesByPath[secretPath2] = frame2

        let log = RecordingLogSink()
        let controller = ScrollStitcherController(driver: driver, log: log)

        controller.show()
        #expect(controller.addFiles(atPaths: [secretPath1, secretPath2], source: .drop) == 2)
        #expect(controller.copyStitchedToClipboard())
        #expect(controller.saveStitchedPNG())
        controller.hide()

        #expect(driver.copiedImages.count == 1)
        #expect(driver.savedImages.count == 1)
        #expect(driver.copiedImages[0].height == 130)

        // Numeric telemetry is present.
        #expect(
            log.lines.contains {
                $0.contains("scroll_stitcher")
                    && $0.contains("frames=2")
                    && $0.contains("height=130")
                    && $0.contains("overlap=30")
            }
        )

        // Negative privacy test: NEVER log file paths, folder names, or filenames.
        let forbiddenTokens = [
            "ConfidentialClients",
            "BoardDeck",
            "FinancialSlide1",
            "FinancialSlide2",
            secretPath1,
            secretPath2,
        ]
        let combinedLogs = log.lines.joined(separator: "\n")
        for token in forbiddenTokens {
            #expect(!combinedLogs.contains(token))
            #expect(!controller.summaryText.contains(token))
        }
    }

    @Test func liveOverlayZeroPanelWhileHiddenEscAndAppDelegateWiring() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveScrollStitcherDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false
        )
        defer { liveDriver.tearDown() }

        // Hidden: zero NSPanel allocated.
        #expect(liveDriver.hudPanel == nil)
        #expect(!liveDriver.isShown)

        let frame1 = try Self.makeSyntheticFrame(width: 80, height: 60, rowSeedOffset: 0)
        let frame2 = try Self.makeSyntheticFrame(width: 80, height: 60, rowSeedOffset: 40)
        let model = ScrollStitcherModel()
        model.setShown(true)
        _ = model.appendFrame(frame1, source: .clipboard)
        _ = model.appendFrame(frame2, source: .clipboard)
        liveDriver.showOrUpdate(snapshot: model.snapshot())

        let hud = try #require(liveDriver.hudPanel)
        #expect(liveDriver.isShown)
        #expect(hud.renderedFrameCount == 2)
        #expect(hud.isFloatingPanel)
        #expect(hud.canBecomeKey)
        #expect(!hud.canBecomeMain)

        var closed = false
        hud.onClose = { closed = true }
        hud.cancelOperation(nil)
        #expect(closed)

        liveDriver.hideOverlay()
        #expect(liveDriver.hudPanel == nil)
        #expect(!liveDriver.isShown)

        // AppDelegate wiring + shutdown cleanup.
        let scratch = Scratch("scroll-stitcher-delegate")
        let timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", timingURL.path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let stitcher = try #require(delegate.scrollStitcher)
        #expect(!stitcher.isShown)
        #expect(!delegate.model.isScrollStitcherVisible)

        delegate.runFlashCommand("scroll_stitcher")
        #expect(stitcher.isShown)
        #expect(delegate.model.isScrollStitcherVisible)

        delegate.menuActions.toggleScrollStitcher()
        #expect(!stitcher.isShown)

        delegate.runFlashCommand("scroll_stitcher_paste")
        #expect(stitcher.isShown)

        delegate.shutdown()
        #expect(delegate.scrollStitcher == nil)
        #expect(!delegate.model.isScrollStitcherVisible)
    }

    /// Generates a solid-color RGBA `CGImage` (for whitespace / blank-margin overlap regression tests).
    private static func makeSolidColorFrame(width: Int, height: Int, value: UInt8) throws -> CGImage {
        let rowBytes = width * 4
        var pixels = [UInt8](repeating: 255, count: rowBytes * height)
        for idx in stride(from: 0, to: pixels.count, by: 4) {
            pixels[idx] = value
            pixels[idx + 1] = value
            pixels[idx + 2] = value
            pixels[idx + 3] = 255
        }
        let bitmapInfo = CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let image: CGImage? = pixels.withUnsafeMutableBytes { rawBuf in
            guard let base = rawBuf.baseAddress,
                let ctx = CGContext(
                    data: base,
                    width: width,
                    height: height,
                    bitsPerComponent: 8,
                    bytesPerRow: rowBytes,
                    space: colorSpace,
                    bitmapInfo: bitmapInfo
                )
            else {
                return nil
            }
            return ctx.makeImage()
        }
        return try #require(image)
    }

    @Test func whitespaceFramesNeverFalselyMatch8PxAndTrueOverlapBehindMarginWins() throws {
        // Pure solid white frames have zero vertical texture -> must return 0 overlap (not 8 px).
        let white1 = try Self.makeSolidColorFrame(width: 120, height: 100, value: 255)
        let white2 = try Self.makeSolidColorFrame(width: 120, height: 100, value: 255)
        let blankMatch = ScrollStitcherEngine.detectVerticalOverlap(top: white1, bottom: white2)
        #expect(blankMatch.overlapPx == 0)
        #expect(blankMatch.confidencePercent == 0)

        // Master 120x150 image with textured content everywhere except a 20 px white band in rows 80..<100:
        // Frame 1 = rows 0..<100 (ends with 20 px white band), Frame 2 = rows 50..<150 (true 50 px overlap).
        let width = 120
        let height = 100
        let rowBytes = width * 4
        func makeFrameWithWhiteBand(rowOffset: Int) throws -> CGImage {
            var pixels = [UInt8](repeating: 255, count: rowBytes * height)
            for row in 0..<height {
                let masterRow = row + rowOffset
                let isWhiteBand = masterRow >= 80 && masterRow < 100
                let r = isWhiteBand ? UInt8(255) : UInt8((masterRow * 7 + 19) % 240)
                let g = isWhiteBand ? UInt8(255) : UInt8((masterRow * 13 + 53) % 240)
                let b = isWhiteBand ? UInt8(255) : UInt8((masterRow * 29 + 97) % 240)
                let base = row * rowBytes
                for col in 0..<width {
                    let offset = base + col * 4
                    pixels[offset] = r
                    pixels[offset + 1] = g
                    pixels[offset + 2] = b
                    pixels[offset + 3] = 255
                }
            }
            let bitmapInfo = CGBitmapInfo.byteOrder32Big.rawValue | CGImageAlphaInfo.premultipliedLast.rawValue
            let colorSpace = CGColorSpaceCreateDeviceRGB()
            let image: CGImage? = pixels.withUnsafeMutableBytes { rawBuf in
                guard let base = rawBuf.baseAddress,
                    let ctx = CGContext(
                        data: base,
                        width: width,
                        height: height,
                        bitsPerComponent: 8,
                        bytesPerRow: rowBytes,
                        space: colorSpace,
                        bitmapInfo: bitmapInfo
                    )
                else {
                    return nil
                }
                return ctx.makeImage()
            }
            return try #require(image)
        }

        let topFrame = try makeFrameWithWhiteBand(rowOffset: 0)
        let bottomFrame = try makeFrameWithWhiteBand(rowOffset: 50)
        let match = ScrollStitcherEngine.detectVerticalOverlap(top: topFrame, bottom: bottomFrame)
        #expect(match.overlapPx == 50)
        #expect(match.confidencePercent == 100)
    }

    @Test func liveDriverLoadsImagesAndComputesOverlapsOffMainActorWithMaterializationOff() async throws {
        let scratch = Scratch("scroll-stitcher-off-main")
        let frame1 = try Self.makeSyntheticFrame(width: 100, height: 80, rowSeedOffset: 0)
        let frame2 = try Self.makeSyntheticFrame(width: 100, height: 80, rowSeedOffset: 50)
        let url1 = scratch.url.appending(path: "frame1.png")
        let url2 = scratch.url.appending(path: "frame2.png")
        #expect(ScrollStitcherEngine.writePNG(frame1, to: url1))
        #expect(ScrollStitcherEngine.writePNG(frame2, to: url2))

        let liveDriver = LiveScrollStitcherDriver(ordersOnScreen: false)
        let loaded: [CGImage] = await withCheckedContinuation { cont in
            liveDriver.loadImages(atPaths: [url1.path(percentEncoded: false), url2.path(percentEncoded: false)]) {
                cont.resume(returning: $0)
            }
        }
        #expect(loaded.count == 2)

        let matches: [ScrollOverlapMatch] = await withCheckedContinuation { cont in
            liveDriver.computeOverlaps(for: loaded, stickyHeaderPx: 0, stickyFooterPx: 0) {
                cont.resume(returning: $0)
            }
        }
        #expect(matches.count == 2)
        #expect(matches[1].overlapPx == 30)
        #expect(matches[1].confidencePercent == 100)

        // Dataless iCloud stub is skipped cleanly without reading bytes.
        struct DatalessStubStat: DiskStat {
            func lstat(_ path: String) -> DiskEntry? {
                DiskEntry(isDirectory: false, isLink: false, isDataless: true)
            }
        }
        let datalessDriver = LiveScrollStitcherDriver(ordersOnScreen: false, diskStat: DatalessStubStat())
        let skipped: [CGImage] = await withCheckedContinuation { cont in
            datalessDriver.loadImages(atPaths: [url1.path(percentEncoded: false)]) {
                cont.resume(returning: $0)
            }
        }
        #expect(skipped.isEmpty)
    }

    @Test("One-click auto-scroll captures and stitches overlapping frames")
    @MainActor
    func autoScrollCapturesAndStitchesFrames() throws {
        let frame1 = try Self.makeSyntheticFrame(width: 96, height: 90, rowSeedOffset: 0)
        let frame2 = try Self.makeSyntheticFrame(width: 96, height: 90, rowSeedOffset: 60)

        let driver = RecordingScrollStitcherDriver()
        driver.stubAutoScrollImages = [frame1, frame2]
        let controller = ScrollStitcherController(driver: driver)
        controller.show()
        controller.autoScrollActiveWindow()

        #expect(driver.autoScrollCount == 1)
        #expect(controller.model.isAutoScrolling == false)
        #expect(controller.model.frames.count == 2)
        #expect(controller.model.frames[0].sourceKind == .autoScroll)
        #expect(controller.model.frames[1].detectedOverlapPx == 30)
        #expect(controller.model.snapshot().estimatedHeight == 150)

        // Identical frames trigger bottom-of-page stop; distinct frames do not.
        #expect(LiveScrollStitcherDriver.imagesEffectivelyIdentical(frame1, frame1) == true)
        #expect(LiveScrollStitcherDriver.imagesEffectivelyIdentical(frame1, frame2) == false)
    }
}
