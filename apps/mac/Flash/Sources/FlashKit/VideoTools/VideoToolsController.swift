import Foundation

/// Coordinates `VideoToolsModel` and `VideoToolsDriver` with privacy-safe logging
/// (logs `mode`, `preset`, `durationSec`, and `ok` only; never file paths or file names).
@MainActor
public final class VideoToolsController {
    public let model: VideoToolsModel
    private let driver: any VideoToolsDriver
    private let pickSourceURL: @MainActor () -> URL?
    private let fileExists: @MainActor (String) -> Bool
    private let log: LogSink?

    /// Invoked whenever visibility, source metadata, mode, preset, or export progress changes.
    public var onStateChange: (@MainActor (VideoToolsSnapshot) -> Void)?
    /// Invoked with a short user-facing status banner (never contains file paths or names).
    public var onStatus: (@MainActor (String) -> Void)?

    public var isShown: Bool {
        driver.isShown
    }

    public var isExporting: Bool {
        driver.isExporting
    }

    public var summaryText: String {
        model.summaryText
    }

    public init(
        model: VideoToolsModel = VideoToolsModel(),
        driver: any VideoToolsDriver,
        pickSourceURL: @escaping @MainActor () -> URL? = { nil },
        fileExists: @escaping @MainActor (String) -> Bool = { path in
            withMaterializationOff {
                var isDir: ObjCBool = false
                return FileManager.default.fileExists(atPath: path, isDirectory: &isDir) && !isDir.boolValue
            }
        },
        log: LogSink? = nil
    ) {
        self.model = model
        self.driver = driver
        self.pickSourceURL = pickSourceURL
        self.fileExists = fileExists
        self.log = log

        driver.onPickSource = { [weak self] in _ = self?.pickSource() }
        driver.onSelectMode = { [weak self] mode in self?.selectMode(mode) }
        driver.onSelectPreset = { [weak self] preset in self?.selectPreset(preset) }
        driver.onChangeTrim = { [weak self] start, end in self?.setTrim(startSeconds: start, endSeconds: end) }
        driver.onStartExport = { [weak self] in _ = self?.startExport() }
        driver.onCancelExport = { [weak self] in self?.cancelExport() }
        driver.onRevealOutput = { [weak self] in self?.revealCompletedOutput() }
        driver.onClose = { [weak self] in self?.hide() }
    }

    /// Toggles the Floating Video Tools HUD visibility.
    @discardableResult
    public func toggle() -> Bool {
        if driver.isShown {
            hide()
            return false
        }
        show()
        return true
    }

    /// Shows the Floating Video Tools HUD, optionally switching to `mode` first.
    public func show(mode: VideoToolMode? = nil) {
        if let mode {
            model.selectMode(mode)
        }
        let snap = model.snapshot(isShown: true)
        driver.showOrUpdate(snapshot: snap)
        onStateChange?(snap)
    }

    /// Hides the HUD panel (does not kill an in-flight export unless shutdown/cancel is requested).
    public func hide() {
        driver.hide()
        let snap = model.snapshot(isShown: false)
        onStateChange?(snap)
    }

    public func selectMode(_ mode: VideoToolMode) {
        model.selectMode(mode)
        broadcast()
    }

    public func selectPreset(_ preset: VideoCompressPreset) {
        model.selectPreset(preset)
        broadcast()
    }

    public func setTrim(startSeconds: Double, endSeconds: Double) {
        model.setTrim(startSeconds: startSeconds, endSeconds: endSeconds)
        broadcast()
    }

    /// Opens the source video picker and inspects metadata off-main.
    @discardableResult
    public func pickSource() -> Bool {
        guard let url = pickSourceURL() else { return false }
        return loadSourcePath(url.path(percentEncoded: false))
    }

    /// Validates a local video path and inspects its duration and size off-main.
    @discardableResult
    public func loadSourcePath(_ rawPath: String) -> Bool {
        guard let validURL = VideoToolsModel.validateSourcePath(rawPath, fileExists: fileExists) else {
            model.setExportState(.failed(reason: VideoToolsError.unsupportedInput.userMessage))
            broadcast()
            onStatus?(VideoToolsError.unsupportedInput.userMessage)
            return false
        }
        driver.inspectSource(url: validURL) { [weak self] info in
            guard let self else { return }
            self.model.setSource(info)
            self.broadcast()
        }
        return true
    }

    /// Starts offline AVFoundation export using a validated non-overwriting output URL.
    @discardableResult
    public func startExport() -> Bool {
        let requestResult = model.buildExportRequest { [fileExists] url in
            fileExists(url.path(percentEncoded: false))
        }
        switch requestResult {
        case .failure(let error):
            model.setExportState(.failed(reason: error.userMessage))
            broadcast()
            logExport(ok: false)
            onStatus?(error.userMessage)
            return false
        case .success(let request):
            model.setExportState(.exporting(progress: 0))
            broadcast()
            driver.startExport(
                request: request,
                onProgress: { [weak self] progress in
                    guard let self else { return }
                    self.model.setExportState(.exporting(progress: progress))
                    self.broadcast()
                },
                onFinish: { [weak self] result in
                    guard let self else { return }
                    switch result {
                    case .success(let outputURL):
                        self.model.setExportState(.completed, outputURL: outputURL)
                        self.broadcast()
                        self.logExport(ok: true)
                        self.onStatus?("Video export complete")
                    case .failure(.cancelled):
                        self.model.setExportState(.cancelled)
                        self.broadcast()
                        self.logExport(ok: false)
                        self.onStatus?("Video export cancelled")
                    case .failure(let err):
                        self.model.setExportState(.failed(reason: err.userMessage))
                        self.broadcast()
                        self.logExport(ok: false)
                        self.onStatus?(err.userMessage)
                    }
                }
            )
            return true
        }
    }

    /// Cancels any active export immediately.
    public func cancelExport() {
        driver.cancelExport()
        if model.exportState.isExporting {
            model.setExportState(.cancelled)
            broadcast()
            logExport(ok: false)
        }
    }

    /// Reveals the last exported file in Finder.
    public func revealCompletedOutput() {
        guard let outputURL = model.lastCompletedOutputURL else { return }
        driver.revealInFinder(url: outputURL)
    }

    /// Cancels any active export, destroys the panel, and clears all callbacks on app shutdown.
    public func shutdown() {
        driver.onPickSource = nil
        driver.onSelectMode = nil
        driver.onSelectPreset = nil
        driver.onChangeTrim = nil
        driver.onStartExport = nil
        driver.onCancelExport = nil
        driver.onRevealOutput = nil
        driver.onClose = nil
        driver.tearDown()
        onStateChange = nil
        onStatus = nil
    }

    private func broadcast() {
        let snap = model.snapshot(isShown: driver.isShown)
        if driver.isShown {
            driver.showOrUpdate(snapshot: snap)
        }
        onStateChange?(snap)
    }

    private func logExport(ok: Bool) {
        let durationSec = Int((model.source?.durationSeconds ?? 0).rounded())
        let okFlag = ok ? 1 : 0
        log?.write(
            .info,
            "video_tools mode=\(model.mode.rawValue) preset=\(model.preset.rawValue) durationSec=\(durationSec) ok=\(okFlag)"
        )
    }
}
