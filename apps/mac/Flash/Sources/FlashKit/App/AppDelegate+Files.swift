import AppKit
import FlashCore
import Foundation

/// Normalizes an absolute folder path textually without resolving symlinks on disk.
func cleanAbsoluteHomePath(_ raw: String) -> String {
    let trimmed = trimmedPath(raw)
    return trimmed.hasPrefix("/") ? BlockedList.textual(trimmed) : trimmed
}

/// Keeps `core.setBlockedPaths(...)` and Safari access up to date when file search (`FilesHub`)
/// is disabled (e.g. timing mode without `--files on`).
@MainActor
final class StandaloneDiskAccess {
    private let core: CoreClient
    private let access: DiskAccess
    private let protectedHomes: [String]
    private let log: LogSink
    private(set) var accessState: AccessState = .unknown
    private(set) var blocked: [String] = []
    private var isBlockedRefused = false

    init(core: CoreClient, targets: AccessProbeTargets?, protectedHomes: [String], log: LogSink) {
        self.core = core
        self.access = DiskAccess(targets: targets)
        self.protectedHomes = protectedHomes
        self.log = log
    }

    func refresh(fresh: Bool = false) {
        let state = access.state(fresh: fresh)
        let changedAccess = state != accessState
        accessState = state
        var next: [String] = []
        if !state.isGranted {
            var seen = Set<String>()
            for home in protectedHomes where !home.isEmpty && home != "/" {
                for path in protectedFolders(home: home) where seen.insert(folderKey(path)).inserted {
                    next.append(path)
                }
            }
        }
        if next != blocked || isBlockedRefused || changedAccess {
            blocked = next
            do {
                try core.setBlockedPaths(next)
                isBlockedRefused = false
            } catch {
                isBlockedRefused = true
                log.write(.error, "the blocked folders were refused: \(error.kind)")
            }
        }
        if changedAccess {
            log.write(.info, "full disk access \(state.rawValue)")
        }
    }
}

extension AppDelegate {
    /// Resolves the active browser home path (`--integration-home` when set, else `FileServices.home`
    /// or the current user's home directory).
    func effectiveBrowserHomePath(paths: DataPaths) -> String {
        let raw =
            paths.switches.integrationHome?.path(percentEncoded: false)
            ?? services.fileServices?.home
            ?? FileManager.default.homeDirectoryForCurrentUser.path(percentEncoded: false)
        return cleanAbsoluteHomePath(raw)
    }

    /// Starts file search when `--files` is on, or standalone Full Disk Access tracking so browser
    /// scopes and Safari blocking stay active when `--files` is off.
    func startFiles(core: CoreClient, paths: DataPaths) {
        if paths.switches.isFilesOn, var fileServices = services.fileServices {
            if paths.switches.isFullDiskAccessDenied { fileServices.targets = nil }
            let integrationHome = paths.switches.integrationHome.map {
                cleanAbsoluteHomePath($0.path(percentEncoded: false))
            }
            let files = FilesHub(
                core: core, services: fileServices, dataFolder: paths.dataFolder,
                context: FilesHubContext(
                    scheduler: services.scheduler, log: services.log, probe: probe,
                    workspaceCenter: services.workspaceCenter, isPowerLow: paths.switches.isPowerLow,
                    isTimingMode: paths.timingFile != nil,
                    integrationHome: integrationHome))
            files.onChange = { [weak self] in self?.filesChanged() }
            let power = PowerState(workspaceCenter: services.workspaceCenter)
            power.onChange = { [weak files] _ in files?.applyPriority() }
            filesPower = power
            self.files = files
            files.start(power: power)
        } else {
            startStandaloneDiskAccess(core: core, paths: paths)
        }
        activeObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.refreshDiskAccess(fresh: true) }
        }
    }

    func startStandaloneDiskAccess(core: CoreClient, paths: DataPaths) {
        let targets: AccessProbeTargets? =
            paths.switches.isFullDiskAccessDenied ? nil : services.fileServices?.targets
        let activeHome = effectiveBrowserHomePath(paths: paths)
        var homes = [activeHome]
        if let serviceHome = services.fileServices.map({ cleanAbsoluteHomePath($0.home) }),
            folderKey(serviceHome) != folderKey(activeHome)
        {
            homes.append(serviceHome)
        }
        let standalone = StandaloneDiskAccess(
            core: core, targets: targets, protectedHomes: homes, log: services.log)
        standaloneAccess = standalone
        standalone.refresh(fresh: true)
    }

    func refreshDiskAccess(fresh: Bool = false) {
        if let files {
            files.refreshAccess(fresh: fresh)
        } else {
            standaloneAccess?.refresh(fresh: fresh)
        }
    }

    func filesChanged() {
        guard let files else { return }
        model.filesLines = files.lines.map { ($0.text(scanned: files.status?.scanned ?? 0), $0 == .access) }
        // Before the status: setting it redraws the files scope's empty state.
        controller?.isFilesAccessDenied = !files.accessState.isGranted
        controller?.hasFilesFailed = files.lines.first == .failed
        controller?.filesStatus = files.status
        controller?.isBlockedPath = { [weak files] path in files?.isBlocked(path) ?? false }
        settingsModel?.filesChanged()
    }
}
