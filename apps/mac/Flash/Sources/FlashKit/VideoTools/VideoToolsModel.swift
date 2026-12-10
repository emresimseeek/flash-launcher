import CoreGraphics
import Foundation

/// Three native offline AVFoundation video processing modes.
public enum VideoToolMode: String, Equatable, Sendable, CaseIterable {
    case compress
    case trim
    case extractAudio = "extract_audio"

    public var title: String {
        switch self {
        case .compress: "Compress"
        case .trim: "Trim"
        case .extractAudio: "Audio .m4a"
        }
    }

    public var outputSuffix: String {
        switch self {
        case .compress: "_compressed"
        case .trim: "_trimmed"
        case .extractAudio: "_audio"
        }
    }

    public var outputExtension: String {
        switch self {
        case .compress, .trim: "mp4"
        case .extractAudio: "m4a"
        }
    }
}

/// Video export quality presets mapped to native `AVAssetExportSession` presets.
public enum VideoCompressPreset: String, Equatable, Sendable, CaseIterable {
    case hd720Medium = "720p_medium"
    case fhd1080High = "1080p_high"
    case compactShare = "compact_share"

    public var title: String {
        switch self {
        case .hd720Medium: "720p Medium"
        case .fhd1080High: "1080p High"
        case .compactShare: "Compact Share"
        }
    }
}

/// Terminal or in-flight state of a video export job.
public enum VideoExportState: Equatable, Sendable {
    case idle
    case exporting(progress: Double)
    case completed
    case cancelled
    case failed(reason: String)

    public var isExporting: Bool {
        if case .exporting = self { return true }
        return false
    }

    public var progressFraction: Double {
        switch self {
        case .idle, .cancelled, .failed: 0.0
        case .exporting(let progress): min(max(progress, 0.0), 1.0)
        case .completed: 1.0
        }
    }
}

/// Errors returned by offline video validation or `AVAssetExportSession`.
public enum VideoToolsError: Error, Equatable, Sendable {
    case unsupportedInput
    case invalidTrimRange
    case exportUnavailable
    case cancelled
    case exportFailed

    public var userMessage: String {
        switch self {
        case .unsupportedInput: "Select a valid .mp4, .mov, .m4v, or .mkv video file"
        case .invalidTrimRange: "Trim start must be less than end within the video duration"
        case .exportUnavailable: "Export preset is not compatible with this video"
        case .cancelled: "Export cancelled"
        case .exportFailed: "Video export failed"
        }
    }
}

/// Inspected metadata for a selected local video source (URL is never logged).
public struct VideoSourceInfo: Equatable, Sendable {
    public let url: URL
    public let durationSeconds: Double
    public let fileSizeBytes: Int64
    public let fileExtension: String

    public init(url: URL, durationSeconds: Double, fileSizeBytes: Int64, fileExtension: String? = nil) {
        self.url = url
        self.durationSeconds = max(0, durationSeconds)
        self.fileSizeBytes = max(0, fileSizeBytes)
        self.fileExtension = (fileExtension ?? url.pathExtension).lowercased()
    }
}

/// Validated trim interval (`0 <= startSeconds < endSeconds <= duration`).
public struct VideoTrimRange: Equatable, Sendable {
    public let startSeconds: Double
    public let endSeconds: Double

    public init(startSeconds: Double, endSeconds: Double) {
        self.startSeconds = startSeconds
        self.endSeconds = endSeconds
    }

    public var durationSeconds: Double {
        max(0, endSeconds - startSeconds)
    }
}

/// Concrete export job handed from `VideoToolsController` to `VideoToolsDriver`.
public struct VideoExportRequest: Equatable, Sendable {
    public let sourceURL: URL
    public let outputURL: URL
    public let mode: VideoToolMode
    public let preset: VideoCompressPreset
    public let trimRange: VideoTrimRange?

    public init(
        sourceURL: URL,
        outputURL: URL,
        mode: VideoToolMode,
        preset: VideoCompressPreset,
        trimRange: VideoTrimRange?
    ) {
        self.sourceURL = sourceURL
        self.outputURL = outputURL
        self.mode = mode
        self.preset = preset
        self.trimRange = trimRange
    }
}

/// Immutable snapshot rendered by `VideoToolsOverlayPanel` and synced to `AppModel`.
/// Never carries raw file paths or filenames into UI status summaries or logs.
public struct VideoToolsSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let mode: VideoToolMode
    public let preset: VideoCompressPreset
    public let hasSource: Bool
    public let sourceMetaText: String
    public let trimStartSeconds: Double
    public let trimEndSeconds: Double
    public let sourceDurationSeconds: Double
    public let outputSummaryText: String
    public let exportState: VideoExportState
    public let hasCompletedOutput: Bool

    public init(
        isShown: Bool,
        mode: VideoToolMode,
        preset: VideoCompressPreset,
        hasSource: Bool,
        sourceMetaText: String,
        trimStartSeconds: Double,
        trimEndSeconds: Double,
        sourceDurationSeconds: Double,
        outputSummaryText: String,
        exportState: VideoExportState,
        hasCompletedOutput: Bool
    ) {
        self.isShown = isShown
        self.mode = mode
        self.preset = preset
        self.hasSource = hasSource
        self.sourceMetaText = sourceMetaText
        self.trimStartSeconds = trimStartSeconds
        self.trimEndSeconds = trimEndSeconds
        self.sourceDurationSeconds = sourceDurationSeconds
        self.outputSummaryText = outputSummaryText
        self.exportState = exportState
        self.hasCompletedOutput = hasCompletedOutput
    }
}

/// Platform driver seam for the floating Video Tools HUD and lazy AVFoundation export engine.
@MainActor
public protocol VideoToolsDriver: AnyObject {
    var isShown: Bool { get }
    var isExporting: Bool { get }
    var onPickSource: (@MainActor () -> Void)? { get set }
    var onSelectMode: (@MainActor (VideoToolMode) -> Void)? { get set }
    var onSelectPreset: (@MainActor (VideoCompressPreset) -> Void)? { get set }
    var onChangeTrim: (@MainActor (Double, Double) -> Void)? { get set }
    var onStartExport: (@MainActor () -> Void)? { get set }
    var onCancelExport: (@MainActor () -> Void)? { get set }
    var onRevealOutput: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func showOrUpdate(snapshot: VideoToolsSnapshot)
    func hide()
    func inspectSource(url: URL, completion: @escaping @MainActor (VideoSourceInfo?) -> Void)
    func startExport(
        request: VideoExportRequest,
        onProgress: @escaping @MainActor (Double) -> Void,
        onFinish: @escaping @MainActor (Result<URL, VideoToolsError>) -> Void
    )
    func cancelExport()
    func revealInFinder(url: URL)
    func tearDown()
}

/// Pure Swift video input validation, non-overwriting output URL planning, and trim range bounds.
@MainActor
public final class VideoToolsModel {
    public nonisolated static let supportedExtensions: Set<String> = ["mp4", "mov", "m4v", "mkv"]

    public private(set) var mode: VideoToolMode = .compress
    public private(set) var preset: VideoCompressPreset = .hd720Medium
    public private(set) var source: VideoSourceInfo?
    public private(set) var trimStartSeconds: Double = 0
    public private(set) var trimEndSeconds: Double = VideoToolsMetrics.defaultTrimEndSeconds
    public private(set) var exportState: VideoExportState = .idle
    public private(set) var lastCompletedOutputURL: URL?

    public init() {}

    /// Concise privacy-safe summary for the menu bar (never includes file paths or file names).
    public var summaryText: String {
        switch exportState {
        case .exporting(let progress):
            let pct = Int((min(max(progress, 0), 1) * VideoToolsMetrics.percentScale).rounded())
            return "Video Tools \u{00B7} \(pct)%"
        case .completed:
            return "Video Tools \u{00B7} Done"
        case .idle, .cancelled, .failed:
            return "Video Tools \u{00B7} \(mode.title)"
        }
    }

    /// Validates an absolute local video path, rejecting traversal (`..`) and unsupported extensions.
    /// Uses `withMaterializationOff` by default so iCloud dataless stubs are never force-downloaded.
    public nonisolated static func validateSourcePath(
        _ rawPath: String?,
        fileExists: (String) -> Bool = { path in
            withMaterializationOff {
                var isDir: ObjCBool = false
                return FileManager.default.fileExists(atPath: path, isDirectory: &isDir) && !isDir.boolValue
            }
        }
    ) -> URL? {
        guard let rawPath else { return nil }
        let trimmed = rawPath.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.hasPrefix("/") else { return nil }
        let segments = trimmed.split(separator: "/")
        guard !segments.contains("..") else { return nil }
        let url = URL(filePath: trimmed).standardizedFileURL
        guard supportedExtensions.contains(url.pathExtension.lowercased()) else { return nil }
        guard fileExists(url.path(percentEncoded: false)) else { return nil }
        return url
    }

    /// Plans a collision-free output URL beside `sourceURL` that NEVER overwrites the source or any
    /// existing file (`_compressed.mp4`, `_trimmed.mp4`, `_audio.m4a`, appending `-2`, `-3`, ...).
    public nonisolated static func plannedOutputURL(
        for sourceURL: URL,
        mode: VideoToolMode,
        preset: VideoCompressPreset,
        existingChecker: (URL) -> Bool = { url in
            withMaterializationOff {
                FileManager.default.fileExists(atPath: url.path(percentEncoded: false))
            }
        }
    ) -> URL {
        _ = preset
        let dir = sourceURL.deletingLastPathComponent()
        let baseName = sourceURL.deletingPathExtension().lastPathComponent
        let suffix = mode.outputSuffix
        let ext = mode.outputExtension
        let stdSource = sourceURL.standardizedFileURL

        let first = dir.appending(path: "\(baseName)\(suffix).\(ext)").standardizedFileURL
        if first != stdSource, !existingChecker(first) {
            return first
        }
        for counter in 2...VideoToolsMetrics.maxCollisionAttempts {
            let candidate = dir.appending(path: "\(baseName)\(suffix)-\(counter).\(ext)").standardizedFileURL
            if candidate != stdSource, !existingChecker(candidate) {
                return candidate
            }
        }
        return dir.appending(path: "\(baseName)\(suffix)-\(UUID().uuidString.prefix(8)).\(ext)").standardizedFileURL
    }

    /// Validates a trim range strictly within `0 <= start < end <= duration` and minimum span `0.5s`.
    public nonisolated static func validatedTrimRange(
        start: Double,
        end: Double,
        duration: Double
    ) -> Result<VideoTrimRange, VideoToolsError> {
        guard start.isFinite, end.isFinite, duration.isFinite, duration > 0 else {
            return .failure(.invalidTrimRange)
        }
        guard start >= 0, end <= duration, end - start >= VideoToolsMetrics.minTrimSpanSeconds else {
            return .failure(.invalidTrimRange)
        }
        return .success(VideoTrimRange(startSeconds: start, endSeconds: end))
    }

    /// Clamps user-entered start/end trim seconds cleanly inside `0...duration`.
    public nonisolated static func clampTrimRange(
        start: Double,
        end: Double,
        duration: Double
    ) -> VideoTrimRange {
        guard duration.isFinite, duration > 0 else {
            return VideoTrimRange(startSeconds: 0, endSeconds: 0)
        }
        let safeStart = start.isFinite ? min(max(start, 0), max(0, duration - VideoToolsMetrics.minTrimSpanSeconds)) : 0
        let minEnd = min(duration, safeStart + VideoToolsMetrics.minTrimSpanSeconds)
        let safeEnd = end.isFinite ? min(max(end, minEnd), duration) : duration
        return VideoTrimRange(startSeconds: safeStart, endSeconds: safeEnd)
    }

    /// Formats duration in seconds as `"MM:SS"`.
    public nonisolated static func formatDuration(_ seconds: Double) -> String {
        let total = max(0, Int(seconds.rounded()))
        let mins = total / VideoToolsMetrics.secondsPerMinute
        let secs = total % VideoToolsMetrics.secondsPerMinute
        let mText = mins < 10 ? "0\(mins)" : "\(mins)"
        let sText = secs < 10 ? "0\(secs)" : "\(secs)"
        return "\(mText):\(sText)"
    }

    /// Formats byte counts cleanly as `"14.2 MB"` or `"420 KB"`.
    public nonisolated static func formatFileSize(_ bytes: Int64) -> String {
        let safe = max(0, Double(bytes))
        if safe >= VideoToolsMetrics.bytesPerMegabyte {
            let mb =
                (safe / VideoToolsMetrics.bytesPerMegabyte * VideoToolsMetrics.decimalRoundScale).rounded()
                / VideoToolsMetrics.decimalRoundScale
            return "\(mb) MB"
        }
        let kb = max(1, Int((safe / VideoToolsMetrics.bytesPerKilobyte).rounded()))
        return "\(kb) KB"
    }

    /// Computes a top-right docked AppKit frame inside `visibleFrame`.
    public static func topRightFrame(in visibleFrame: NSRect) -> NSRect {
        let width = VideoToolsMetrics.panelWidth
        let height = VideoToolsMetrics.panelHeight
        let x = (visibleFrame.maxX - width - VideoToolsMetrics.screenMargin).rounded()
        let y = (visibleFrame.maxY - height - VideoToolsMetrics.screenMargin).rounded()
        return NSRect(x: x, y: y, width: width, height: height)
    }

    public func selectMode(_ newMode: VideoToolMode) {
        mode = newMode
    }

    public func selectPreset(_ newPreset: VideoCompressPreset) {
        preset = newPreset
    }

    public func setSource(_ info: VideoSourceInfo?) {
        source = info
        lastCompletedOutputURL = nil
        exportState = .idle
        if let info {
            trimStartSeconds = 0
            trimEndSeconds = info.durationSeconds
        } else {
            trimStartSeconds = 0
            trimEndSeconds = VideoToolsMetrics.defaultTrimEndSeconds
        }
    }

    public func setTrim(startSeconds: Double, endSeconds: Double) {
        let duration = source?.durationSeconds ?? max(endSeconds, VideoToolsMetrics.defaultTrimEndSeconds)
        let clamped = Self.clampTrimRange(start: startSeconds, end: endSeconds, duration: duration)
        trimStartSeconds = clamped.startSeconds
        trimEndSeconds = clamped.endSeconds
    }

    public func setExportState(_ state: VideoExportState, outputURL: URL? = nil) {
        exportState = state
        if case .completed = state, let outputURL {
            lastCompletedOutputURL = outputURL
        }
    }

    /// Builds a validated `VideoExportRequest` ready for `VideoToolsDriver.startExport`.
    public func buildExportRequest(
        existingChecker: (URL) -> Bool = { url in
            withMaterializationOff {
                FileManager.default.fileExists(atPath: url.path(percentEncoded: false))
            }
        }
    ) -> Result<VideoExportRequest, VideoToolsError> {
        guard let source else { return .failure(.unsupportedInput) }
        var trim: VideoTrimRange?
        if mode == .trim {
            switch Self.validatedTrimRange(
                start: trimStartSeconds,
                end: trimEndSeconds,
                duration: source.durationSeconds
            ) {
            case .success(let valid):
                trim = valid
            case .failure(let err):
                return .failure(err)
            }
        }
        let outputURL = Self.plannedOutputURL(
            for: source.url,
            mode: mode,
            preset: preset,
            existingChecker: existingChecker
        )
        return .success(
            VideoExportRequest(
                sourceURL: source.url,
                outputURL: outputURL,
                mode: mode,
                preset: preset,
                trimRange: trim
            )
        )
    }

    /// Builds an immutable `VideoToolsSnapshot` without exposing raw file paths.
    public func snapshot(isShown: Bool) -> VideoToolsSnapshot {
        let sourceMeta: String
        if let source {
            let ext = source.fileExtension.isEmpty ? "VIDEO" : source.fileExtension.uppercased()
            let size = Self.formatFileSize(source.fileSizeBytes)
            let dur = Self.formatDuration(source.durationSeconds)
            sourceMeta = "\(ext) \u{00B7} \(size) \u{00B7} \(dur)"
        } else {
            sourceMeta = "No video selected"
        }
        let outputSummary: String
        switch mode {
        case .compress:
            outputSummary = "Output: .mp4 (\(preset.title))"
        case .trim:
            let startTxt = Self.formatDuration(trimStartSeconds)
            let endTxt = Self.formatDuration(trimEndSeconds)
            outputSummary = "Output: .mp4 (\(startTxt) - \(endTxt))"
        case .extractAudio:
            outputSummary = "Output: .m4a (Apple Audio)"
        }
        return VideoToolsSnapshot(
            isShown: isShown,
            mode: mode,
            preset: preset,
            hasSource: source != nil,
            sourceMetaText: sourceMeta,
            trimStartSeconds: trimStartSeconds,
            trimEndSeconds: trimEndSeconds,
            sourceDurationSeconds: source?.durationSeconds ?? 0,
            outputSummaryText: outputSummary,
            exportState: exportState,
            hasCompletedOutput: lastCompletedOutputURL != nil
        )
    }
}
