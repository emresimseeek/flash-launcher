import AppKit
import FlashCore
import Foundation
import Synchronization

/// Owns off-main screenshot scans for `.screenshots` scope entry and `LATEST_SCREENSHOT`.
@MainActor
final class CaptureCoordinator {
    private let core: CoreClient
    private weak var controller: LauncherController?
    private weak var executor: ActionExecutor?
    private let paths: DataPaths
    private let services: AppServices
    private let probe: TimingProbe
    private let log: LogSink
    private let queue = DispatchQueue(label: "flash.screenshots", qos: .utility)
    private let activeToken = Mutex<ReadToken?>(nil)
    private let lastFeedPaths = FeedPathsBox()

    private final class FeedPathsBox: Sendable {
        let paths = Mutex<Set<String>>([])
    }

    private final class ReadToken: Sendable {
        let cancelled = Mutex(false)
        func cancel() { cancelled.withLock { $0 = true } }
        var isCancelled: Bool { cancelled.withLock { $0 } }
    }

    init(
        core: CoreClient,
        controller: LauncherController,
        executor: ActionExecutor,
        paths: DataPaths,
        services: AppServices,
        probe: TimingProbe
    ) {
        self.core = core
        self.controller = controller
        self.executor = executor
        self.paths = paths
        self.services = services
        self.probe = probe
        self.log = services.log
    }

    func enterScope() {
        let token = ReadToken()
        let previous = activeToken.withLock { current -> ReadToken? in
            let prev = current
            current = token
            return prev
        }
        previous?.cancel()
        let context = makeContext()
        let listing = services.screenshotListing ?? SystemScreenshotListing()
        let mark = services.screenshotMark ?? XattrScreenshotMark()
        let startedNs = uptimeNanoseconds()
        let core = self.core
        let log = self.log
        queue.async { [weak self] in
            guard !token.isCancelled else { return }
            let result = ScreenshotReader.read(context: context, listing: listing, mark: mark, log: log)
            guard !token.isCancelled else { return }
            let fed = Set(result.records.map(\.path))
            self?.lastFeedPaths.paths.withLock { $0 = fed }
            try? core.setScreenshots(result.records)
            Task { @MainActor in
                guard let self, !token.isCancelled else { return }
                guard self.controller?.session.scope == .screenshots else {
                    if !result.records.isEmpty {
                        self.queue.async { try? core.setScreenshots([]) }
                    }
                    return
                }
                let allowedThumbs = Set(result.records.map(\.path)).subtracting(result.datalessPaths)
                (self.controller?.decorations as? IconCache)?.thumbnails?.setScreenshotFeed(
                    allowedPaths: allowedThumbs)
                if result.allBlocked {
                    self.controller?.screenshotsMessage = ScreenshotReader.blockedMessage
                } else if result.records.isEmpty {
                    self.controller?.screenshotsMessage = ScreenshotReader.emptyMessage
                } else {
                    self.controller?.screenshotsMessage = nil
                }
                if result.records.isEmpty {
                    self.controller?.session.resultsStale(visible: true)
                }
                self.controller?.refreshContent()
                let elapsedMs = Int((uptimeNanoseconds() &- startedNs) / 1_000_000)
                self.probe.write("screenshots scope_entry ms=\(elapsedMs) kept=\(result.records.count)")
            }
        }
    }

    func leaveScope() {
        let previous = activeToken.withLock { current -> ReadToken? in
            let prev = current
            current = nil
            return prev
        }
        previous?.cancel()
        lastFeedPaths.paths.withLock { $0 = [] }
        let core = self.core
        queue.async {
            try? core.setScreenshots([])
        }
    }

    func runLatest(arg: String, origin: ActionOrigin) {
        let context = makeContext()
        let listing = services.screenshotListing ?? SystemScreenshotListing()
        let mark = services.screenshotMark ?? XattrScreenshotMark()
        let startedNs = uptimeNanoseconds()
        let core = self.core
        let log = self.log
        queue.async { [weak self] in
            let result = ScreenshotReader.read(context: context, listing: listing, mark: mark, log: log)
            let elapsedMs = { Int((uptimeNanoseconds() &- startedNs) / 1_000_000) }
            if result.allBlocked {
                let ms = elapsedMs()
                Task { @MainActor in
                    guard let self else { return }
                    self.probe.write("screenshots latest result=blocked ms=\(ms)")
                    self.executor?.onStatus?(ScreenshotReader.blockedMessage, .file, origin)
                }
                return
            }
            let localRecords = withMaterializationOff {
                result.records.filter {
                    !result.datalessPaths.contains($0.path)
                        && context.diskStat.lstat($0.path)?.isDataless != true
                }
            }
            if !result.records.isEmpty && localRecords.isEmpty {
                let ms = elapsedMs()
                Task { @MainActor in
                    guard let self else { return }
                    self.probe.write("screenshots latest result=none ms=\(ms)")
                    self.executor?.onStatus?(FileActionText.notDownloaded, .file, origin)
                }
                return
            }
            do throws(FlashError) {
                let action = try core.screenshotsLatest(localRecords, arg: arg)
                let label: String
                switch action {
                case .pasteImage: label = "pasted"
                case .copyImage: label = "copied"
                default: label = "none"
                }
                let ms = elapsedMs()
                Task { @MainActor in
                    guard let self else { return }
                    self.probe.write("screenshots latest result=\(label) ms=\(ms)")
                    self.executor?.perform(action, row: nil, origin: origin)
                }
            } catch {
                let ms = elapsedMs()
                Task { @MainActor in
                    guard let self else { return }
                    self.probe.write("screenshots latest result=none ms=\(ms)")
                    self.executor?.onStatus?(ScreenshotReader.emptyMessage, .file, origin)
                }
            }
        }
    }

    func makePathBlockedCheck() -> @Sendable (String) -> Bool {
        let ctx = makeContext(mounts: [])
        return { path in
            let found = BlockedList.classify(
                access: ctx.accessState(), home: ctx.home, roots: [path], volumes: ctx.volumes, mounts: [])
            return found.blocked.contains { ScreenshotFolders.isInside(path, root: $0) }
        }
    }

    func makeScreenshotAllowedCheck() -> @Sendable (String) -> Bool {
        let isBlocked = makePathBlockedCheck()
        let feedPaths = lastFeedPaths
        return { path in
            let inFeed = feedPaths.paths.withLock { $0.contains(path) }
            guard inFeed else { return false }
            return !isBlocked(path)
        }
    }

    private func makeContext(mounts: FileServices.Mounts? = nil) -> ScreenshotFoldersContext {
        let fs = services.fileServices
        let rawHome = fs?.home ?? FileManager.default.homeDirectoryForCurrentUser.path(percentEncoded: false)
        let home = cleanAbsoluteHomePath(rawHome)
        let configured = (try? core.setting("screenshots.folders")).flatMap(TomlList.decode) ?? []
        let isTimingRecord = paths.switches.recordsSystemCommands
        let targets = paths.switches.isFullDiskAccessDenied ? nil : fs?.targets
        let accessState: @Sendable () -> AccessState = {
            if let targets {
                return DiskAccess(targets: targets).state(fresh: true)
            }
            return .denied
        }
        return ScreenshotFoldersContext(
            home: home,
            volumes: fs?.volumes ?? SystemVolumeReads(),
            mounts: mounts,
            diskStat: fs?.stat ?? SystemDiskStat(),
            isTimingRecordMode: isTimingRecord,
            configuredFolders: configured,
            accessState: accessState,
            systemLocation: services.screenshotLocation ?? {
                UserDefaults(suiteName: "com.apple.screencapture")?.string(forKey: "location")
            }
        )
    }
}

extension AppDelegate {
    func wireCapture(controller: LauncherController, executor: ActionExecutor, paths: DataPaths) {
        guard let core else { return }
        if let fs = services.fileServices {
            executor.diskStat = fs.stat
            controller.diskStat = fs.stat
        }
        let coordinator = CaptureCoordinator(
            core: core,
            controller: controller,
            executor: executor,
            paths: paths,
            services: services,
            probe: probe
        )
        controller.onScreenshotsScope = { [coordinator] in
            coordinator.enterScope()
        }
        controller.onLeaveScreenshotsScope = { [coordinator] in
            coordinator.leaveScope()
        }
        executor.onLatestScreenshot = { [coordinator] arg, origin in
            coordinator.runLatest(arg: arg, origin: origin)
        }
        executor.isPathBlocked = coordinator.makePathBlockedCheck()

        let screenAccess = makeScreenCaptureAccess(paths: paths)
        let runCoordinator = CaptureRunCoordinator(
            core: core,
            screenAccess: screenAccess,
            requiresPreflight: !paths.switches.recordsSystemCommands && services.captureRequiresPreflight,
            recognizer: services.textRecognizer ?? VisionTextRecognizer(),
            diskStat: services.fileServices?.stat ?? SystemDiskStat(),
            clipImagesDir: paths.dataFolder.appendingPathComponent("images", isDirectory: true),
            isScreenshotAllowed: coordinator.makeScreenshotAllowedCheck(),
            probe: probe,
            log: services.log
        )
        runCoordinator.hidePanel = { [weak controller] in controller?.hide(.action) }
        runCoordinator.runProgram = { [weak core] itemKey throws(FlashError) in
            guard let core else { return 0 }
            return try core.runProgram(itemKey)
        }
        runCoordinator.registerRun = { [weak executor] id, key, origin in
            executor?.trackProgramRun(id: id, itemKey: key, origin: origin)
        }
        runCoordinator.onMissingScreenRecording = { [weak self] in
            self?.openPermissionSheet(trigger: .screenRecording)
        }
        runCoordinator.onStatus = { [weak executor] text, kind, origin in
            executor?.onStatus?(text, kind, origin)
        }
        runCoordinator.performAction = { [weak executor] action, origin in
            executor?.perform(action, row: nil, origin: origin)
        }
        runCoordinator.showMessageInPanel = { [weak self] message in
            guard let self else { return }
            self.model.actionFinished(message, kind: .program)
            self.refreshStatus()
            self.controller?.showMessage()
        }
        wireQuickCapture(controller: controller, paths: paths)
        if !paths.switches.recordsSystemCommands {
            runCoordinator.onInteractiveAreaCapture = { [weak self] _ in
                self?.startQuickScreenshot()
            }
            runCoordinator.onInteractiveCopyArea = { [weak self] _ in
                self?.startQuickCopyArea()
            }
        }
        executor.onRunCapture = { [runCoordinator] itemKey, origin in
            runCoordinator.start(itemKey: itemKey, origin: origin)
        }
        executor.onCaptureFinished = { [runCoordinator] itemKey, done, origin in
            runCoordinator.handleProgramDone(itemKey: itemKey, done: done, origin: origin)
        }
        captureRunCoordinator = runCoordinator
    }

    func startCaptureFake(paths: DataPaths) {
        guard let core, paths.switches.recordsSystemCommands else { return }
        var fixture = Data()
        if let fixtureURL = paths.switches.captureFixture {
            do {
                fixture = try Data(contentsOf: fixtureURL)
            } catch {
                services.log.write(.warn, "capture fixture could not be read")
            }
        }
        do throws(FlashError) {
            try core.testSetCaptureFake(fixture)
        } catch {
            services.log.write(.warn, "capture fake could not be installed")
        }
    }

    func makeScreenCaptureAccess(paths: DataPaths?) -> any ScreenCaptureAccess {
        if paths?.switches.recordsSystemCommands == true {
            return GrantedScreenCaptureAccess()
        }
        return services.screenCaptureAccess ?? SystemScreenCaptureAccess()
    }
}
