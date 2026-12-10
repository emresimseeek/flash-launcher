import AVFoundation
import AppKit
import CoreMedia
import Foundation

/// Live driver owning lazy `VideoToolsOverlayPanel` and on-demand `AVURLAsset` / `AVAssetExportSession`.
/// Holds `panel == nil`, zero active exports, zero timers, and zero CPU while hidden or idle.
@MainActor
public final class LiveVideoToolsDriver: VideoToolsDriver {
    public private(set) var panel: VideoToolsOverlayPanel?
    private var activeExportTask: Task<Void, Never>?
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let usesSystemExport: Bool

    public var onPickSource: (@MainActor () -> Void)?
    public var onSelectMode: (@MainActor (VideoToolMode) -> Void)?
    public var onSelectPreset: (@MainActor (VideoCompressPreset) -> Void)?
    public var onChangeTrim: (@MainActor (Double, Double) -> Void)?
    public var onStartExport: (@MainActor () -> Void)?
    public var onCancelExport: (@MainActor () -> Void)?
    public var onRevealOutput: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public var isShown: Bool {
        panel?.isShown == true
    }

    public var isExporting: Bool {
        activeExportTask != nil
    }

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        usesSystemExport: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.usesSystemExport = usesSystemExport
    }

    public func showOrUpdate(snapshot: VideoToolsSnapshot) {
        guard snapshot.isShown else {
            hide()
            return
        }
        ensurePanel().showOrUpdate(snapshot: snapshot)
    }

    public func hide() {
        panel?.tearDown()
        panel = nil
    }

    public func inspectSource(url: URL, completion: @escaping @MainActor (VideoSourceInfo?) -> Void) {
        guard usesSystemExport else {
            completion(nil)
            return
        }
        Task.detached(priority: .userInitiated) {
            let sizeBytes: Int64 = withMaterializationOff {
                let attrs = try? FileManager.default.attributesOfItem(atPath: url.path(percentEncoded: false))
                return (attrs?[.size] as? NSNumber)?.int64Value ?? 0
            }
            let asset = AVURLAsset(url: url)
            let durationSec: Double
            if let cmDuration = try? await asset.load(.duration) {
                let secs = CMTimeGetSeconds(cmDuration)
                durationSec = secs.isFinite && secs > 0 ? secs : 0
            } else {
                durationSec = 0
            }
            let info = VideoSourceInfo(url: url, durationSeconds: durationSec, fileSizeBytes: sizeBytes)
            await MainActor.run {
                completion(info)
            }
        }
    }

    public func startExport(
        request: VideoExportRequest,
        onProgress: @escaping @MainActor (Double) -> Void,
        onFinish: @escaping @MainActor (Result<URL, VideoToolsError>) -> Void
    ) {
        cancelExport()
        guard usesSystemExport else {
            onFinish(.failure(.exportUnavailable))
            return
        }
        activeExportTask = Task.detached(priority: .userInitiated) { [weak self] in
            let outcome = await Self.runAVExport(request: request, onProgress: onProgress)
            await MainActor.run {
                self?.activeExportTask = nil
                onFinish(outcome)
            }
        }
    }

    public func cancelExport() {
        activeExportTask?.cancel()
        activeExportTask = nil
    }

    public func revealInFinder(url: URL) {
        guard usesSystemExport else { return }
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    public func tearDown() {
        cancelExport()
        hide()
    }

    private func ensurePanel() -> VideoToolsOverlayPanel {
        if let panel {
            return panel
        }
        let created = VideoToolsOverlayPanel(
            screenFrameProvider: screenFrameProvider,
            ordersOnScreen: ordersOnScreen
        )
        created.onPickSource = { [weak self] in self?.onPickSource?() }
        created.onSelectMode = { [weak self] mode in self?.onSelectMode?(mode) }
        created.onSelectPreset = { [weak self] preset in self?.onSelectPreset?(preset) }
        created.onChangeTrim = { [weak self] start, end in self?.onChangeTrim?(start, end) }
        created.onStartExport = { [weak self] in self?.onStartExport?() }
        created.onCancelExport = { [weak self] in self?.onCancelExport?() }
        created.onRevealOutput = { [weak self] in self?.onRevealOutput?() }
        created.onClose = { [weak self] in self?.onClose?() }
        panel = created
        return created
    }

    private nonisolated static func avPresetName(for request: VideoExportRequest) -> String {
        // String literals match AVFoundation's documented preset identifiers without referencing
        // extern C pointers inside a switch table, which ld rejects on `-delay_framework AVFoundation`.
        switch request.mode {
        case .extractAudio:
            return "AVAssetExportPresetAppleM4A"
        case .compress, .trim:
            switch request.preset {
            case .hd720Medium:
                return "AVAssetExportPreset1280x720"
            case .fhd1080High:
                return "AVAssetExportPreset1920x1080"
            case .compactShare:
                return "AVAssetExportPresetMediumQuality"
            }
        }
    }

    private nonisolated static func avFileType(for mode: VideoToolMode) -> AVFileType {
        switch mode {
        case .compress, .trim: .mp4
        case .extractAudio: .m4a
        }
    }

    private nonisolated static func runAVExport(
        request: VideoExportRequest,
        onProgress: @escaping @MainActor (Double) -> Void
    ) async -> Result<URL, VideoToolsError> {
        let asset = AVURLAsset(url: request.sourceURL)
        let presetName = avPresetName(for: request)
        let fileType = avFileType(for: request.mode)
        guard let session = AVAssetExportSession(asset: asset, presetName: presetName) else {
            return .failure(.exportUnavailable)
        }
        session.shouldOptimizeForNetworkUse = true
        if let trim = request.trimRange {
            let start = CMTimeMakeWithSeconds(trim.startSeconds, preferredTimescale: VideoToolsMetrics.cmTimeScale)
            let end = CMTimeMakeWithSeconds(trim.endSeconds, preferredTimescale: VideoToolsMetrics.cmTimeScale)
            session.timeRange = CMTimeRangeFromTimeToTime(start: start, end: end)
        }

        let states = session.states(updateInterval: VideoToolsMetrics.progressUpdateIntervalSeconds)
        let statesTask = Task {
            for await state in states {
                if case .exporting(let progress) = state {
                    let fraction = progress.fractionCompleted
                    await MainActor.run {
                        onProgress(fraction)
                    }
                }
            }
        }
        defer { statesTask.cancel() }

        do {
            try await session.export(to: request.outputURL, as: fileType)
            if Task.isCancelled {
                return .failure(.cancelled)
            }
            return .success(request.outputURL)
        } catch is CancellationError {
            return .failure(.cancelled)
        } catch {
            return Task.isCancelled ? .failure(.cancelled) : .failure(.exportFailed)
        }
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites.
/// Never invokes AVFoundation or Finder.
@MainActor
public final class RecordingVideoToolsDriver: VideoToolsDriver {
    public private(set) var isShown = false
    public private(set) var isExporting = false
    public private(set) var updateCount = 0
    public private(set) var cancelCount = 0
    public private(set) var tearDownCount = 0
    public private(set) var startedRequests: [VideoExportRequest] = []
    public private(set) var revealedURLs: [URL] = []
    public private(set) var lastSnapshot: VideoToolsSnapshot?

    public var seededInspectInfo: VideoSourceInfo?
    public var autoCompleteResult: Result<URL, VideoToolsError>?
    private var pendingOnProgress: (@MainActor (Double) -> Void)?
    private var pendingOnFinish: (@MainActor (Result<URL, VideoToolsError>) -> Void)?

    public var onPickSource: (@MainActor () -> Void)?
    public var onSelectMode: (@MainActor (VideoToolMode) -> Void)?
    public var onSelectPreset: (@MainActor (VideoCompressPreset) -> Void)?
    public var onChangeTrim: (@MainActor (Double, Double) -> Void)?
    public var onStartExport: (@MainActor () -> Void)?
    public var onCancelExport: (@MainActor () -> Void)?
    public var onRevealOutput: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init() {}

    public func showOrUpdate(snapshot: VideoToolsSnapshot) {
        lastSnapshot = snapshot
        updateCount += 1
        isShown = snapshot.isShown
    }

    public func hide() {
        isShown = false
    }

    public func inspectSource(url: URL, completion: @escaping @MainActor (VideoSourceInfo?) -> Void) {
        completion(seededInspectInfo ?? VideoSourceInfo(url: url, durationSeconds: 60, fileSizeBytes: 5_242_880))
    }

    public func startExport(
        request: VideoExportRequest,
        onProgress: @escaping @MainActor (Double) -> Void,
        onFinish: @escaping @MainActor (Result<URL, VideoToolsError>) -> Void
    ) {
        startedRequests.append(request)
        isExporting = true
        pendingOnProgress = onProgress
        pendingOnFinish = onFinish
        if let autoCompleteResult {
            completePending(with: autoCompleteResult)
        }
    }

    public func emitProgress(_ fraction: Double) {
        pendingOnProgress?(fraction)
    }

    public func completePending(with result: Result<URL, VideoToolsError>) {
        isExporting = false
        let finish = pendingOnFinish
        pendingOnProgress = nil
        pendingOnFinish = nil
        finish?(result)
    }

    public func cancelExport() {
        cancelCount += 1
        if isExporting {
            completePending(with: .failure(.cancelled))
        }
    }

    public func revealInFinder(url: URL) {
        revealedURLs.append(url)
    }

    public func tearDown() {
        cancelExport()
        isShown = false
        tearDownCount += 1
    }
}
