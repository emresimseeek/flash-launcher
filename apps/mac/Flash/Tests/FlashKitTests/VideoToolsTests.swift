import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Fast Video Compressor, Trimmer & Audio Extractor HUD")
@MainActor
struct VideoToolsTests {
    @Test func inputValidationCollisionFreeOutputAndTrimBounds() throws {
        let scratch = Scratch("video-tools-model")
        let movURL = scratch.url.appending(path: "clip.mov")
        let txtURL = scratch.url.appending(path: "notes.txt")
        try Data([0x00, 0x00, 0x00, 0x14]).write(to: movURL)
        try Data("hello".utf8).write(to: txtURL)

        // Extension and traversal validation.
        #expect(VideoToolsModel.validateSourcePath("relative/clip.mp4") == nil)
        #expect(VideoToolsModel.validateSourcePath("/tmp/../etc/clip.mp4") == nil)
        #expect(VideoToolsModel.validateSourcePath(txtURL.path(percentEncoded: false)) == nil)
        #expect(
            VideoToolsModel.validateSourcePath(scratch.url.appending(path: "missing.mp4").path(percentEncoded: false))
                == nil)
        #expect(VideoToolsModel.validateSourcePath(movURL.path(percentEncoded: false)) == movURL.standardizedFileURL)

        // Collision-free output URLs never overwrite source or existing files.
        let comp1 = VideoToolsModel.plannedOutputURL(
            for: movURL,
            mode: .compress,
            preset: .hd720Medium,
            existingChecker: { _ in false }
        )
        #expect(comp1.lastPathComponent == "clip_compressed.mp4")
        #expect(comp1 != movURL.standardizedFileURL)

        let trim1 = VideoToolsModel.plannedOutputURL(
            for: movURL,
            mode: .trim,
            preset: .fhd1080High,
            existingChecker: { _ in false }
        )
        #expect(trim1.lastPathComponent == "clip_trimmed.mp4")

        let audio1 = VideoToolsModel.plannedOutputURL(
            for: movURL,
            mode: .extractAudio,
            preset: .compactShare,
            existingChecker: { _ in false }
        )
        #expect(audio1.lastPathComponent == "clip_audio.m4a")

        // When _compressed.mp4 and _compressed-2.mp4 already exist, planner advances to -3.
        let taken: Set<String> = ["clip_compressed.mp4", "clip_compressed-2.mp4"]
        let comp3 = VideoToolsModel.plannedOutputURL(
            for: movURL,
            mode: .compress,
            preset: .hd720Medium,
            existingChecker: { taken.contains($0.lastPathComponent) }
        )
        #expect(comp3.lastPathComponent == "clip_compressed-3.mp4")

        // Trim range validation boundaries.
        #expect(VideoToolsModel.validatedTrimRange(start: -1, end: 10, duration: 60) == .failure(.invalidTrimRange))
        #expect(VideoToolsModel.validatedTrimRange(start: 10, end: 10, duration: 60) == .failure(.invalidTrimRange))
        #expect(VideoToolsModel.validatedTrimRange(start: 10, end: 10.2, duration: 60) == .failure(.invalidTrimRange))
        #expect(VideoToolsModel.validatedTrimRange(start: 5, end: 65, duration: 60) == .failure(.invalidTrimRange))
        let okTrim = try VideoToolsModel.validatedTrimRange(start: 5, end: 25, duration: 60).get()
        #expect(okTrim.durationSeconds == 20)

        let clamped = VideoToolsModel.clampTrimRange(start: -5, end: 999, duration: 42)
        #expect(clamped.startSeconds == 0)
        #expect(clamped.endSeconds == 42)

        #expect(VideoToolsModel.formatDuration(84) == "01:24")
        #expect(VideoToolsModel.formatFileSize(14_889_779) == "14.2 MB")
        #expect(VideoToolsModel.formatFileSize(430_080) == "420 KB")
    }

    @Test func controllerExportProgressCancelAndZeroPathLogging() throws {
        let scratch = Scratch("video-tools-ctrl")
        let secretURL = scratch.url.appending(path: "SECRET_DEMO_RECORDING.mov")
        try Data([0x00, 0x00, 0x00, 0x14]).write(to: secretURL)

        let rec = RecordingVideoToolsDriver()
        rec.seededInspectInfo = VideoSourceInfo(url: secretURL, durationSeconds: 95, fileSizeBytes: 12_582_912)
        let log = RecordingLogSink()
        let controller = VideoToolsController(driver: rec, log: log)

        #expect(!controller.isShown)
        #expect(!controller.isExporting)
        #expect(controller.loadSourcePath(secretURL.path(percentEncoded: false)))
        #expect(controller.model.source?.durationSeconds == 95)

        // Trim mode export request carries validated trimRange.
        controller.selectMode(.trim)
        controller.setTrim(startSeconds: 10, endSeconds: 40)
        #expect(controller.startExport())
        #expect(controller.isExporting)
        #expect(rec.startedRequests.count == 1)
        let req = try #require(rec.startedRequests.first)
        #expect(req.outputURL.lastPathComponent == "SECRET_DEMO_RECORDING_trimmed.mp4")
        #expect(req.trimRange == VideoTrimRange(startSeconds: 10, endSeconds: 40))

        // Progress updates summary without paths, then completes cleanly.
        rec.emitProgress(0.5)
        #expect(controller.summaryText == "Video Tools \u{00B7} 50%")
        rec.completePending(with: .success(req.outputURL))
        #expect(!controller.isExporting)
        #expect(controller.model.exportState == .completed)
        #expect(controller.model.lastCompletedOutputURL == req.outputURL)

        controller.revealCompletedOutput()
        #expect(rec.revealedURLs == [req.outputURL])

        // Cancellation flow stops active export cleanly.
        controller.selectMode(.extractAudio)
        #expect(controller.startExport())
        #expect(controller.isExporting)
        controller.cancelExport()
        #expect(!controller.isExporting)
        #expect(controller.model.exportState == .cancelled)

        // Negative privacy verification: ZERO file paths or file names in logs.
        #expect(log.lines.contains { $0.contains("video_tools") && $0.contains("mode=trim") && $0.contains("ok=1") })
        for line in log.lines {
            #expect(!line.contains("SECRET_DEMO_RECORDING"))
            #expect(!line.contains(scratch.url.path(percentEncoded: false)))
        }
    }

    @Test func liveDriverZeroPanelWhileHiddenZeroExportWhileIdleAndPanelProperties() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveVideoToolsDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            usesSystemExport: false
        )
        defer { liveDriver.tearDown() }

        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.isExporting)

        let model = VideoToolsModel()
        model.setSource(
            VideoSourceInfo(
                url: URL(filePath: "/tmp/demo.mp4"),
                durationSeconds: 75,
                fileSizeBytes: 8_388_608
            )
        )
        liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true))

        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(!liveDriver.isExporting)
        #expect(panel.renderedSourceMeta == "MP4 \u{00B7} 8.0 MB \u{00B7} 01:15")
        #expect(panel.renderedOutputSummary == "Output: .mp4 (720p Medium)")
        #expect(panel.isFloatingPanel)
        #expect(panel.becomesKeyOnlyIfNeeded)
        #expect(panel.isMovable)
        #expect(panel.isMovableByWindowBackground)
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeMain)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        // Hiding releases the panel completely.
        liveDriver.hide()
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
    }

    @Test func appDelegateWiresVideoToolsCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("video-tools-delegate")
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

        let tools = try #require(delegate.videoTools)
        #expect(!tools.isShown)
        #expect(!tools.isExporting)
        #expect(!delegate.model.isVideoToolsVisible)

        // Open and switch modes through Flash commands.
        delegate.runFlashCommand("video_tools")
        #expect(tools.isShown)
        #expect(delegate.model.isVideoToolsVisible)

        delegate.runFlashCommand("video_tools_extract_audio")
        #expect(tools.model.mode == .extractAudio)

        delegate.runFlashCommand("video_tools_compress")
        #expect(tools.model.mode == .compress)

        // Menu actions toggle cleanly.
        delegate.menuActions.toggleVideoTools()
        #expect(!tools.isShown)
        #expect(!delegate.model.isVideoToolsVisible)

        // Shutdown cleans up exports and references cleanly.
        delegate.shutdown()
        #expect(delegate.videoTools == nil)
        #expect(!delegate.model.isVideoToolsVisible)
    }
}
