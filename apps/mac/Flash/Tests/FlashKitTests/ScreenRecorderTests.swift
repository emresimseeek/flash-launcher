import AppKit
import CoreGraphics
import Foundation
import ImageIO
import Testing

@testable import FlashKit

@Suite("Quick Animated GIF Screen Recorder HUD")
@MainActor
struct ScreenRecorderTests {
    /// Generates a solid RGBA `CGImage` for deterministic native `ImageIO` GIF encoding tests.
    private static func makeSolidFrame(
        width: Int,
        height: Int,
        red: UInt8,
        green: UInt8,
        blue: UInt8
    ) throws -> CGImage {
        let rowBytes = width * 4
        var pixels = [UInt8](repeating: 255, count: rowBytes * height)
        for idx in stride(from: 0, to: pixels.count, by: 4) {
            pixels[idx] = red
            pixels[idx + 1] = green
            pixels[idx + 2] = blue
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

    @Test func nativeGif89aEncodingFrameCountAnd960PxAspectDownscale() throws {
        // 1920x1080 frames must proportionally downscale to 960x540 in the encoded GIF89a output.
        let redFrame = try Self.makeSolidFrame(width: 1920, height: 1080, red: 220, green: 40, blue: 40)
        let greenFrame = try Self.makeSolidFrame(width: 1920, height: 1080, red: 40, green: 200, blue: 80)
        let blueFrame = try Self.makeSolidFrame(width: 1920, height: 1080, red: 40, green: 90, blue: 230)

        let gifData = try #require(
            AnimatedGifEncoder.encode(frames: [redFrame, greenFrame, blueFrame], fps: 10)
        )

        // Verify GIF89a 6-byte magic header.
        let header = String(decoding: gifData.prefix(6), as: UTF8.self)
        #expect(header == "GIF89a")

        // Verify ImageIO decodes all 3 frames at 960x540.
        let source = try #require(CGImageSourceCreateWithData(gifData as CFData, nil))
        #expect(CGImageSourceGetCount(source) == 3)
        for index in 0..<3 {
            let decoded = try #require(CGImageSourceCreateImageAtIndex(source, index, nil))
            #expect(decoded.width == ScreenRecorderMetrics.maxGifWidthPx)
            #expect(decoded.height == 540)
        }

        // Smaller frames must not be upscaled.
        let small = try Self.makeSolidFrame(width: 320, height: 240, red: 10, green: 20, blue: 30)
        let unchanged = AnimatedGifEncoder.downscaleIfNeeded(small)
        #expect(unchanged.width == 320)
        #expect(unchanged.height == 240)

        // Verify display-space region calculation for all 4 presets.
        let primary = CGRect(x: 0, y: 0, width: 1920, height: 1080)
        let secondary = CGRect(x: 1920, y: 0, width: 1440, height: 900)
        #expect(
            ScreenRecorderModel.captureRect(
                for: .primaryScreen, primaryBounds: primary, mouseDisplayBounds: secondary
            ) == primary
        )
        #expect(
            ScreenRecorderModel.captureRect(
                for: .mouseDisplay, primaryBounds: primary, mouseDisplayBounds: secondary
            ) == secondary
        )
        #expect(
            ScreenRecorderModel.captureRect(
                for: .center960x540, primaryBounds: primary, mouseDisplayBounds: secondary
            ) == CGRect(x: 480, y: 270, width: 960, height: 540)
        )
        #expect(
            ScreenRecorderModel.captureRect(
                for: .center640x480, primaryBounds: primary, mouseDisplayBounds: secondary
            ) == CGRect(x: 640, y: 300, width: 640, height: 480)
        )
    }

    @Test func hardRamCap300FramesAndAutoStopEncoding() throws {
        let model = ScreenRecorderModel()
        model.selectFPS(.fps10)
        model.selectDuration(.sec15)
        #expect(model.effectiveMaxFrames == 150)

        model.selectFPS(.fps15)
        model.selectDuration(.sec30)
        #expect(model.effectiveMaxFrames == ScreenRecorderMetrics.maxFrames)

        model.selectDuration(.sec60)
        #expect(model.effectiveMaxFrames == ScreenRecorderMetrics.maxFrames)

        // Encoder enforces hard 300-frame cap even if handed > 300 frames directly.
        let tinyFrame = try Self.makeSolidFrame(width: 8, height: 8, red: 90, green: 140, blue: 210)
        let overCapFrames = Array(repeating: tinyFrame, count: 305)
        let cappedGif = try #require(AnimatedGifEncoder.encode(frames: overCapFrames, fps: 15))
        let cappedSource = try #require(CGImageSourceCreateWithData(cappedGif as CFData, nil))
        #expect(CGImageSourceGetCount(cappedSource) == ScreenRecorderMetrics.maxFrames)

        // Controller auto-stops and encodes once `effectiveMaxFrames` (5 fps * 15s = 75) is reached.
        let driver = RecordingScreenRecorderDriver()
        driver.stubCapturedFrames = [tinyFrame]
        let controller = ScreenRecorderController(driver: driver)
        controller.show()
        controller.selectFPS(.fps5)
        controller.selectDuration(.sec15)
        controller.toggleCountdown()  // disable countdown
        controller.startRecording()
        #expect(controller.model.state == .recording)
        #expect(driver.hasActiveTimer)

        for _ in 0..<75 {
            driver.triggerCaptureTick()
        }

        #expect(controller.model.state == .saved)
        #expect(!driver.hasActiveTimer)
        #expect(controller.model.frames.isEmpty)
        let autoGif = try #require(driver.lastEncodedGIFData)
        let autoSource = try #require(CGImageSourceCreateWithData(autoGif as CFData, nil))
        #expect(CGImageSourceGetCount(autoSource) == 75)
    }

    @Test func countdownRecordingEncodingSavedAndPermissionRequiredFlows() throws {
        let driver = RecordingScreenRecorderDriver()
        driver.hasPermission = false
        driver.stubCapturedFrames = [
            try Self.makeSolidFrame(width: 64, height: 48, red: 255, green: 60, blue: 60),
            try Self.makeSolidFrame(width: 64, height: 48, red: 60, green: 220, blue: 60),
            try Self.makeSolidFrame(width: 64, height: 48, red: 60, green: 100, blue: 255),
        ]

        let controller = ScreenRecorderController(driver: driver)
        controller.show()
        #expect(!driver.hasActiveTimer)

        // Missing Screen Recording permission enters `.permissionRequired` with zero timers or captures.
        controller.startRecording()
        #expect(controller.model.state == .permissionRequired)
        #expect(!driver.hasActiveTimer)
        #expect(driver.captureCalls.isEmpty)
        controller.openScreenRecordingSettings()
        #expect(driver.openSettingsCalls == 1)

        // Grant permission and run full Countdown (3..2..1) -> Recording -> Encoding -> Saved.
        driver.hasPermission = true
        controller.startRecording()
        #expect(controller.model.state == .countdown)
        #expect(controller.model.countdownRemaining == 3)
        #expect(driver.hasActiveTimer)

        driver.triggerCountdownTick()
        #expect(controller.model.state == .countdown)
        #expect(controller.model.countdownRemaining == 2)

        driver.triggerCountdownTick()
        #expect(controller.model.state == .countdown)
        #expect(controller.model.countdownRemaining == 1)

        driver.triggerCountdownTick()
        #expect(controller.model.state == .recording)
        #expect(driver.hasActiveTimer)

        for _ in 0..<3 {
            driver.triggerCaptureTick()
        }
        #expect(controller.model.frames.count == 3)

        controller.stopAndEncode()
        #expect(controller.model.state == .saved)
        #expect(!driver.hasActiveTimer)
        #expect(controller.model.frames.isEmpty)
        #expect(controller.model.savedFileBytes > 0)

        let encoded = try #require(driver.lastEncodedGIFData)
        #expect(String(decoding: encoded.prefix(6), as: UTF8.self) == "GIF89a")
        let source = try #require(CGImageSourceCreateWithData(encoded as CFData, nil))
        #expect(CGImageSourceGetCount(source) == 3)

        controller.revealSavedGIF()
        controller.copySavedGIFPath()
        #expect(driver.revealedURLs == [driver.simulatedSaveURL])
        #expect(driver.copiedPaths == [driver.simulatedSaveURL.path(percentEncoded: false)])
    }

    @Test func collisionFreeGifExportNamingAndAtomicDiskRoundTrip() throws {
        let scratch = Scratch("screen-recorder-export")
        let fixedDate = Date(timeIntervalSince1970: 1_765_000_000)

        let firstURL = AnimatedGifEncoder.uniqueExportURL(in: scratch.url, now: fixedDate)
        #expect(firstURL.lastPathComponent.hasPrefix(ScreenRecorderMetrics.exportFilePrefix))
        #expect(firstURL.pathExtension == ScreenRecorderMetrics.exportFileExtension)

        let f1 = try Self.makeSolidFrame(width: 64, height: 48, red: 200, green: 80, blue: 40)
        let f2 = try Self.makeSolidFrame(width: 64, height: 48, red: 40, green: 140, blue: 220)
        let gifData = try #require(AnimatedGifEncoder.encode(frames: [f1, f2], fps: 10))
        #expect(AnimatedGifEncoder.writeGIF(gifData, to: firstURL))

        // Second export with same timestamp must not overwrite `firstURL`; returns `-2.gif`.
        let secondURL = AnimatedGifEncoder.uniqueExportURL(in: scratch.url, now: fixedDate)
        #expect(secondURL != firstURL)
        #expect(secondURL.lastPathComponent.hasSuffix("-2.gif"))

        // Read back from disk via ImageIO to verify valid animated GIF.
        let source = try #require(CGImageSourceCreateWithURL(firstURL as CFURL, nil))
        #expect(CGImageSourceGetCount(source) == 2)
        let firstDecoded = try #require(CGImageSourceCreateImageAtIndex(source, 0, nil))
        #expect(firstDecoded.width == 64)
        #expect(firstDecoded.height == 48)
    }

    @Test func zeroSensitivePathOrWindowTitleLoggingNegativeTest() throws {
        let secretPath = "/Users/alice/ConfidentialClients/BoardMeetingSecret.gif"
        let driver = RecordingScreenRecorderDriver()
        driver.simulatedSaveURL = URL(fileURLWithPath: secretPath)
        driver.stubCapturedFrames = [
            try Self.makeSolidFrame(width: 48, height: 36, red: 120, green: 160, blue: 200),
            try Self.makeSolidFrame(width: 48, height: 36, red: 200, green: 120, blue: 160),
        ]

        let log = RecordingLogSink()
        let controller = ScreenRecorderController(driver: driver, log: log)

        controller.show()
        controller.toggleCountdown()
        controller.startRecording()
        driver.triggerCaptureTick()
        driver.triggerCaptureTick()
        controller.stopAndEncode()
        controller.revealSavedGIF()
        controller.copySavedGIFPath()
        controller.cancelAndHide()

        // Numeric/enum telemetry is emitted.
        #expect(
            log.lines.contains {
                $0.contains("screen_recorder")
                    && $0.contains("state=encoding")
                    && $0.contains("frames=2")
                    && $0.contains("fps=10")
                    && $0.contains("action=encode_start")
            }
        )
        #expect(
            log.lines.contains {
                $0.contains("screen_recorder")
                    && $0.contains("state=saved")
                    && $0.contains("bytes=")
                    && $0.contains("action=saved")
            }
        )

        // Negative privacy check: NEVER log file paths, folders, or filenames.
        let forbiddenTokens = [
            "ConfidentialClients",
            "BoardMeetingSecret",
            "/Users/alice",
            secretPath,
        ]
        let combinedLogs = log.lines.joined(separator: "\n")
        for token in forbiddenTokens {
            #expect(!combinedLogs.contains(token))
            #expect(!controller.summaryText.contains(token))
            if let status = controller.model.statusMessage {
                #expect(!status.contains(token))
            }
        }
    }

    @Test func liveOverlayZeroPanelZeroTimerEscCancelAndAppDelegateWiring() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveScreenRecorderDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            usesSystemCapture: false
        )
        let controller = ScreenRecorderController(driver: liveDriver)
        defer { controller.shutdown() }

        // Hidden: zero panel allocated and zero active timers.
        #expect(liveDriver.hudPanel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.hasActiveTimer)

        controller.show()
        controller.startRecording()

        let hud = try #require(liveDriver.hudPanel)
        #expect(liveDriver.isShown)
        #expect(liveDriver.hasActiveTimer)
        #expect(hud.renderedBadgeText == "In 3s")
        #expect(hud.isFloatingPanel)
        #expect(hud.canBecomeKey)
        #expect(!hud.canBecomeMain)

        // Esc cancels active countdown, stops timers, releases frames, and destroys panel.
        hud.cancelOperation(nil)
        #expect(liveDriver.hudPanel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.hasActiveTimer)
        #expect(controller.model.state == .idle)
        #expect(controller.model.frames.isEmpty)

        // AppDelegate wiring + menu actions + shutdown cleanup.
        let scratch = Scratch("screen-recorder-delegate")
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

        let recorder = try #require(delegate.screenRecorder)
        #expect(!recorder.isShown)
        #expect(!recorder.hasActiveTimer)
        #expect(!delegate.model.isScreenRecorderVisible)
        #expect(!delegate.model.isScreenRecordingActive)

        delegate.runFlashCommand("screen_recorder")
        #expect(recorder.isShown)
        #expect(!recorder.hasActiveTimer)
        #expect(delegate.model.isScreenRecorderVisible)

        delegate.menuActions.toggleScreenRecorderHud()
        #expect(!recorder.isShown)
        #expect(!delegate.model.isScreenRecorderVisible)

        delegate.runFlashCommand("screen_recorder_toggle")
        #expect(recorder.isShown)
        #expect(recorder.hasActiveTimer)
        #expect(delegate.model.isScreenRecordingActive)

        delegate.menuActions.toggleScreenRecorderCapture()
        #expect(!recorder.hasActiveTimer)
        #expect(!delegate.model.isScreenRecordingActive)

        delegate.shutdown()
        #expect(delegate.screenRecorder == nil)
        #expect(!delegate.model.isScreenRecorderVisible)
        #expect(!delegate.model.isScreenRecordingActive)
    }

    @Test func captureTimeDownscalesBothAxesOverlayExcludesCaptureAndActiveWindowTargetsFrontApp() throws {
        // Portrait 1080x1920 and 5K 5120x2880 frames must be downscaled at capture time (not held full-res).
        let portrait = try Self.makeSolidFrame(width: 1080, height: 1920, red: 50, green: 120, blue: 220)
        let fiveK = try Self.makeSolidFrame(width: 2048, height: 1152, red: 200, green: 90, blue: 40)

        let model = ScreenRecorderModel()
        model.beginRecording()
        _ = model.appendCapturedFrame(portrait)
        _ = model.appendCapturedFrame(fiveK)
        #expect(model.frames.count == 2)
        #expect(model.frames[0].width == 540)
        #expect(model.frames[0].height == ScreenRecorderMetrics.maxGifWidthPx)
        #expect(model.frames[1].width == ScreenRecorderMetrics.maxGifWidthPx)
        #expect(model.frames[1].height == 540)

        // Capture dimension helper bounds both width and height to <= 960 px.
        let portraitDims = LiveScreenRecorderDriver.scaledCaptureDimensions(
            for: CGRect(x: 0, y: 0, width: 1200, height: 2400)
        )
        #expect(portraitDims.width == 480)
        #expect(portraitDims.height == 960)

        // Overlay panel disables window sharing so Flash never self-captures its HUD.
        let panel = ScreenRecorderOverlayPanel(
            screenFrameProvider: { NSRect(x: 0, y: 0, width: 1440, height: 900) },
            ordersOnScreen: false
        )
        #expect(panel.sharingType == .none)

        // Active Window selector skips Flash's own PID and picks the frontmost non-Flash normal window.
        let selfPID: pid_t = 500
        let frontPID: pid_t = 777
        let flashBounds = CGRect(x: 400, y: 200, width: 556, height: 464).dictionaryRepresentation as NSDictionary
        let otherBounds = CGRect(x: 10, y: 20, width: 800, height: 600).dictionaryRepresentation as NSDictionary
        let frontBounds = CGRect(x: 100, y: 120, width: 900, height: 700).dictionaryRepresentation as NSDictionary
        let entries: [[String: Any]] = [
            [
                kCGWindowLayer as String: 0, kCGWindowOwnerPID as String: NSNumber(value: selfPID),
                kCGWindowBounds as String: flashBounds,
            ],
            [
                kCGWindowLayer as String: 0, kCGWindowOwnerPID as String: NSNumber(value: 888),
                kCGWindowBounds as String: otherBounds,
            ],
            [
                kCGWindowLayer as String: 0, kCGWindowOwnerPID as String: NSNumber(value: frontPID),
                kCGWindowBounds as String: frontBounds,
            ],
        ]
        let picked = LiveScreenRecorderDriver.selectActiveWindowBounds(
            from: entries,
            frontmostPID: frontPID,
            selfPID: selfPID
        )
        #expect(picked == CGRect(x: 100, y: 120, width: 900, height: 700))

        // Active Window region uses activeWindowBounds and falls back to mouseDisplayBounds when nil.
        let primary = CGRect(x: 0, y: 0, width: 1920, height: 1080)
        let mouse = CGRect(x: 1920, y: 0, width: 1440, height: 900)
        #expect(
            ScreenRecorderModel.captureRect(
                for: .activeWindow,
                primaryBounds: primary,
                mouseDisplayBounds: mouse,
                activeWindowBounds: picked
            ) == picked
        )
        #expect(
            ScreenRecorderModel.captureRect(
                for: .activeWindow,
                primaryBounds: primary,
                mouseDisplayBounds: mouse,
                activeWindowBounds: nil
            ) == mouse
        )
    }

    @Test func lockOrSleepInterruptStopsCountdownAndRecordingImmediately() throws {
        let driver = RecordingScreenRecorderDriver()
        driver.stubCapturedFrames = [
            try Self.makeSolidFrame(width: 64, height: 48, red: 180, green: 60, blue: 90)
        ]
        let controller = ScreenRecorderController(driver: driver)
        controller.show()

        // Interrupt during countdown cancels cleanly and stops timers.
        controller.startRecording()
        #expect(controller.model.state == .countdown)
        #expect(driver.hasActiveTimer)
        driver.simulateSystemInterrupt()
        #expect(controller.model.state == .idle)
        #expect(!driver.hasActiveTimer)

        // Interrupt during active recording with captured frames stops timers and saves the GIF.
        controller.toggleCountdown()
        controller.startRecording()
        driver.triggerCaptureTick()
        #expect(controller.model.state == .recording)
        #expect(driver.hasActiveTimer)
        driver.simulateSystemInterrupt()
        #expect(controller.model.state == .saved)
        #expect(!driver.hasActiveTimer)
    }
}
