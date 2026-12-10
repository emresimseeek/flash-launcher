import FlashCore
import Foundation
import Synchronization

/// Coordinates `capture:*` program runs (hide first, next-turn launch, Screen Recording preflight,
/// capture-specific status messages) and off-main OCR on `IMAGE_TEXT_WANTED`.
@MainActor
public final class CaptureRunCoordinator {
    public static let failedToolMessage = "Couldn't run the screenshot tool."
    public static let busyMessage = "Flash is already running 4 shortcuts"
    public static let alreadyRunningMessage = "That capture is still running"

    private let core: CoreClient
    private let screenAccess: any ScreenCaptureAccess
    private let requiresPreflight: Bool
    private let recognizer: any TextRecognizing
    private let diskStat: any DiskStat
    private let clipImagesRoot: String?
    private let isScreenshotAllowed: @Sendable (String) -> Bool
    private let probe: TimingProbe?
    private let log: LogSink?
    private let ocrQueue = DispatchQueue(label: "flash.image_text", qos: .userInitiated)
    private let backgroundOcrQueue = DispatchQueue(label: "flash.image_text.background", qos: .utility)
    private let scheduleNextTurn: @MainActor (@escaping @MainActor () -> Void) -> Void

    public var hidePanel: @MainActor () -> Void = {}
    public var runProgram: @MainActor (String) throws(FlashError) -> UInt64 = { _ in 0 }
    public var registerRun: @MainActor (UInt64, String, ActionOrigin) -> Void = { _, _, _ in }
    public var onMissingScreenRecording: @MainActor () -> Void = {}
    public var onStatus: @MainActor (_ text: String?, _ kind: ActionFailureKind, _ origin: ActionOrigin) -> Void = {
        _, _, _ in
    }
    public var performAction: @MainActor (FlashAction, ActionOrigin) -> Void = { _, _ in }
    public var showMessageInPanel: @MainActor (String) -> Void = { _ in }
    /// Optional interactive area-capture overlay (Quick Capture editor). When set, live `capture:area`
    /// launches the native freeze-screen editor instead of shelling out to `screencapture -i`.
    public var onInteractiveAreaCapture: (@MainActor (ActionOrigin) -> Void)?
    /// Optional instant-copy area-capture overlay (`capture:copy`). Dragging and releasing copies
    /// directly to the clipboard with zero toolbars.
    public var onInteractiveCopyArea: (@MainActor (ActionOrigin) -> Void)?

    private final class CancelFlag: Sendable {
        private let state = Mutex(false)
        func cancel() { state.withLock { $0 = true } }
        var isCancelled: Bool { state.withLock { $0 } }
    }

    private var pendingRuns: [UInt64: (mode: String, origin: ActionOrigin, startedNs: UInt64)] = [:]
    private var lastCaptureOrigin: ActionOrigin = .panel
    private let cancelFlag = CancelFlag()

    public init(
        core: CoreClient,
        screenAccess: any ScreenCaptureAccess = SystemScreenCaptureAccess(),
        requiresPreflight: Bool = CapturePreflightSwitch.defaultRequiresPreflight,
        recognizer: any TextRecognizing = VisionTextRecognizer(),
        diskStat: any DiskStat = SystemDiskStat(),
        clipImagesDir: URL? = nil,
        isScreenshotAllowed: @escaping @Sendable (String) -> Bool = { _ in false },
        probe: TimingProbe? = nil,
        log: LogSink? = nil,
        scheduleNextTurn: @escaping @MainActor (@escaping @MainActor () -> Void) -> Void = { work in
            DispatchQueue.main.async { MainActor.assumeIsolated { work() } }
        }
    ) {
        self.core = core
        self.screenAccess = screenAccess
        self.requiresPreflight = requiresPreflight
        self.recognizer = recognizer
        self.diskStat = diskStat
        self.clipImagesRoot = clipImagesDir.map { Self.normalizedDirectoryPrefix($0.path(percentEncoded: false)) }
        self.isScreenshotAllowed = isScreenshotAllowed
        self.probe = probe
        self.log = log
        self.scheduleNextTurn = scheduleNextTurn
    }

    /// Starts a `capture:<mode>` action: hides the launcher immediately, then checks Screen
    /// Recording access and starts `flash_program_run` on the next main run-loop turn.
    public func start(itemKey: String, origin: ActionOrigin) {
        guard !cancelFlag.isCancelled else { return }
        if itemKey == "capture:text" {
            lastCaptureOrigin = origin
        }
        onStatus(nil, .program, origin)
        hidePanel()
        scheduleNextTurn { [weak self] in
            guard let self, !self.cancelFlag.isCancelled else { return }
            if self.requiresPreflight, !self.screenAccess.isGranted {
                self.onMissingScreenRecording()
                return
            }
            if itemKey == "capture:area", let interactive = self.onInteractiveAreaCapture {
                interactive(origin)
                return
            }
            if itemKey == "capture:copy", let instantCopy = self.onInteractiveCopyArea {
                instantCopy(origin)
                return
            }
            let startedNs = uptimeNanoseconds()
            let mode = Self.modeName(for: itemKey)
            do throws(FlashError) {
                let runID = try self.runProgram(itemKey)
                if runID > 0 {
                    self.pendingRuns[runID] = (mode: mode, origin: origin, startedNs: startedNs)
                    self.registerRun(runID, itemKey, origin)
                }
            } catch {
                self.log?.write(.error, "capture program failed to start: \(error.kind)")
                self.onStatus(Self.failedToolMessage, .program, origin)
            }
        }
    }

    /// Consumes a `ProgramDone` belonging to `capture:*`. Returns `true` if handled.
    public func handleProgramDone(itemKey: String, done: ProgramDone, origin: ActionOrigin) -> Bool {
        guard itemKey.hasPrefix("capture:") else { return false }
        let entry = pendingRuns.removeValue(forKey: done.runID)
        let mode = entry?.mode ?? Self.modeName(for: itemKey)
        let startedNs = entry?.startedNs ?? uptimeNanoseconds()
        let ms = Int((uptimeNanoseconds() &- startedNs) / 1_000_000)
        probe?.write("capture run mode=\(mode) outcome=\(done.outcome.timingWord) ms=\(ms)")
        let effectiveOrigin = entry?.origin ?? origin
        if !done.message.isEmpty {
            onStatus(done.message, .program, effectiveOrigin)
            return true
        }
        switch done.outcome {
        case .exited:
            // For `capture:text` exit 0, OCR owns the final status (so a fast `.showMessage` such as
            // "No text found in that area." is not cleared if `ProgramDone` arrives later on main).
            if !(itemKey == "capture:text" && done.exitCode == 0) {
                onStatus(nil, .program, effectiveOrigin)
            }
        case .cancelled:
            break
        case .notStarted, .timedOut, .signalled, .outputCapped:
            onStatus(Self.failedToolMessage, .program, effectiveOrigin)
        case .busy:
            onStatus(Self.busyMessage, .program, effectiveOrigin)
        case .alreadyRunning:
            onStatus(Self.alreadyRunningMessage, .program, effectiveOrigin)
        }
        return true
    }

    /// Runs OCR for `request` on the serial `.userInitiated` queue (user screen-area capture) or
    /// the serial `.utility` queue (background clips and screenshots), answers the core with
    /// `imageTextRecognized`, and performs any returned follow-up action back on main.
    public func handleImageTextWanted(_ request: ImageTextRequest) {
        guard !cancelFlag.isCancelled else { return }
        let origin = lastCaptureOrigin
        let core = self.core
        let recognizer = self.recognizer
        let diskStat = self.diskStat
        let clipImagesRoot = self.clipImagesRoot
        let isScreenshotAllowed = self.isScreenshotAllowed
        let probe = self.probe
        let log = self.log
        let cancelFlag = self.cancelFlag
        let purpose = request.purpose
        let level = request.level
        let purposeWord = Self.purposeName(for: purpose)
        let levelWord = Self.levelName(for: level)
        let path = request.path
        let requestID = request.requestID
        let targetQueue = purpose == .screenArea ? ocrQueue : backgroundOcrQueue
        targetQueue.async { [weak self] in
            guard !cancelFlag.isCancelled else { return }
            let startedNs = uptimeNanoseconds()
            let recognized: RecognizedText
            if purpose == .screenArea {
                recognized = recognizer.recognize(URL(fileURLWithPath: path), level: level)
            } else if let safeURL = Self.backgroundReadURL(
                purpose: purpose,
                path: path,
                clipImagesRoot: clipImagesRoot,
                isScreenshotAllowed: isScreenshotAllowed,
                diskStat: diskStat
            ) {
                recognized = withMaterializationOff { recognizer.recognize(safeURL, level: level) }
            } else {
                recognized = .notRead
            }
            guard !cancelFlag.isCancelled else { return }
            let ms = Int((uptimeNanoseconds() &- startedNs) / 1_000_000)
            let (status, text, lineCount, resultWord): (ImageTextStatus, String, Int, String)
            switch recognized {
            case .read(let lines):
                status = .read
                text = lines.joined(separator: "\n")
                lineCount = lines.count
                resultWord = "read"
            case .notRead:
                status = .notRead
                text = ""
                lineCount = 0
                resultWord = "not_read"
            }
            let action: FlashAction
            do throws(FlashError) {
                action = try core.imageTextRecognized(requestID: requestID, status: status, text: text)
            } catch {
                log?.write(.error, "image_text answer failed: \(error.kind)")
                return
            }
            guard !cancelFlag.isCancelled else { return }
            Task { @MainActor [weak self] in
                guard let self, !self.cancelFlag.isCancelled else { return }
                probe?.write(
                    "image_text read purpose=\(purposeWord) level=\(levelWord) result=\(resultWord) lines=\(lineCount) ms=\(ms)"
                )
                switch action {
                case .none:
                    if purpose == .screenArea {
                        self.onStatus(nil, .program, origin)
                    }
                case .showMessage(let message):
                    self.showMessageInPanel(message)
                default:
                    self.performAction(action, origin)
                }
            }
        }
    }

    /// Cancels queued OCR work and drains both OCR queues before the core handle and log tear down.
    public func shutdown() {
        cancelFlag.cancel()
        ocrQueue.sync {}
        backgroundOcrQueue.sync {}
        pendingRuns.removeAll()
    }

    private nonisolated static func backgroundReadURL(
        purpose: ImageTextPurpose,
        path: String,
        clipImagesRoot: String?,
        isScreenshotAllowed: (String) -> Bool,
        diskStat: any DiskStat
    ) -> URL? {
        let checkedPath: String
        switch purpose {
        case .screenArea:
            return URL(fileURLWithPath: path)
        case .clip:
            guard let root = clipImagesRoot else { return nil }
            let standardized = URL(fileURLWithPath: path).standardizedFileURL.path(percentEncoded: false)
            guard standardized.hasPrefix(root), standardized.count > root.count else { return nil }
            let relative = standardized.dropFirst(root.count)
            guard !relative.isEmpty, !relative.contains("/"), !path.hasSuffix("/") else { return nil }
            let rawComponents = path.split(separator: "/", omittingEmptySubsequences: false)
            // Reject traversal segments inside the images folder so neither lstat nor Vision can
            // traverse an intermediate symlink directory before reaching a direct child name.
            guard rawComponents.last != ".", rawComponents.last != "..",
                rawComponents.dropLast().last != ".", rawComponents.dropLast().last != ".."
            else {
                return nil
            }
            checkedPath = standardized
        case .screenshot:
            guard isScreenshotAllowed(path) else { return nil }
            checkedPath = path
        }
        guard let stat = diskStat.lstat(checkedPath), !stat.isDataless, !stat.isDirectory, !stat.isLink else {
            return nil
        }
        return URL(fileURLWithPath: checkedPath)
    }

    private static func normalizedDirectoryPrefix(_ raw: String) -> String {
        let standardized = URL(fileURLWithPath: raw).standardizedFileURL.path(percentEncoded: false)
        return standardized.hasSuffix("/") ? standardized : standardized + "/"
    }

    private static func modeName(for itemKey: String) -> String {
        guard let raw = itemKey.split(separator: ":", maxSplits: 1).last else { return "unknown" }
        return String(raw)
    }

    private static func purposeName(for purpose: ImageTextPurpose) -> String {
        switch purpose {
        case .screenArea: return "screen_area"
        case .clip: return "clip"
        case .screenshot: return "screenshot"
        }
    }

    private static func levelName(for level: ImageTextLevel) -> String {
        switch level {
        case .accurate: return "accurate"
        case .fast: return "fast"
        }
    }
}
