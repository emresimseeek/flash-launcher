import AppKit
import Darwin
import Foundation

/// Metadata-only target resolved via `lstat` and `realpath` without opening or downloading file bytes.
public struct FileLocksmithResolvedTarget: Equatable, Sendable {
    public let path: String
    public let canonicalPath: String
    public let displayName: String
    public let isDirectory: Bool

    public init(path: String, canonicalPath: String, displayName: String, isDirectory: Bool) {
        self.path = path
        self.canonicalPath = canonicalPath
        self.displayName = displayName
        self.isDirectory = isDirectory
    }
}

/// Output of one process-table lock scan.
public struct FileLocksmithScanResult: Equatable, Sendable {
    public let scannedProcessCount: Int
    public let holders: [FileLockHolder]

    public init(scannedProcessCount: Int, holders: [FileLockHolder]) {
        self.scannedProcessCount = scannedProcessCount
        self.holders = holders
    }
}

/// Platform boundary for resolving paths, scanning open descriptors with Darwin `libproc`,
/// signalling unprotected processes, and presenting the HUD panel.
@MainActor
public protocol FileLocksmithDriver: AnyObject {
    var isShown: Bool { get }
    var onPickTarget: (@MainActor () -> Void)? { get set }
    var onDropTargetPath: (@MainActor (String) -> Void)? { get set }
    var onPastePath: (@MainActor () -> Void)? { get set }
    var onRefresh: (@MainActor () -> Void)? { get set }
    var onGracefulQuit: (@MainActor (Int32) -> Void)? { get set }
    var onForceQuit: (@MainActor (Int32) -> Void)? { get set }
    var onCancelForceQuit: (@MainActor () -> Void)? { get set }
    var onRevealTarget: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func resolveTarget(_ rawPath: String) -> FileLocksmithResolvedTarget?
    func scanLockHolders(
        for target: FileLocksmithResolvedTarget,
        completion: @escaping @MainActor (FileLocksmithScanResult) -> Void
    )
    func terminateProcess(pid: Int32, force: Bool) -> Bool
    func chooseTargetPath() -> String?
    func readClipboardPath() -> String?
    func revealInFinder(_ path: String)
    func showOrUpdate(snapshot: FileLocksmithSnapshot)
    func hide()
    func tearDown()
}

private struct FileLocksmithAppMetadata: Sendable {
    let localizedName: String?
    let bundleID: String?
    let bundlePath: String?
    let isRegular: Bool
}

/// Live macOS driver using pure in-process Darwin `libproc` (`proc_listallpids`, `PROC_PIDLISTFDS`,
/// `PROC_PIDFDVNODEPATHINFO`, `PROC_PIDVNODEPATHINFO`, `proc_pidpath`). Spawns zero subprocesses,
/// requires zero elevated permissions, and never opens or materializes iCloud dataless files.
@MainActor
public final class LiveFileLocksmithDriver: FileLocksmithDriver {
    private nonisolated static let pidHeadroom = 64
    private nonisolated static let fdHeadroom = 16
    private nonisolated static let pathBufferCapacity = 4096
    private nonisolated static let procNameBufferCapacity = 256

    private let scanQueue = DispatchQueue(label: "com.flash.file-locksmith.scan", qos: .userInitiated)
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private var overlay: FileLocksmithOverlayPanel?

    /// Exposes the underlying `NSPanel` for zero-resource lifecycle checks (`nil` while hidden).
    public var panel: FileLocksmithOverlayPanel? {
        overlay
    }

    public var isShown: Bool {
        overlay?.isShown == true
    }

    public var onPickTarget: (@MainActor () -> Void)?
    public var onDropTargetPath: (@MainActor (String) -> Void)?
    public var onPastePath: (@MainActor () -> Void)?
    public var onRefresh: (@MainActor () -> Void)?
    public var onGracefulQuit: (@MainActor (Int32) -> Void)?
    public var onForceQuit: (@MainActor (Int32) -> Void)?
    public var onCancelForceQuit: (@MainActor () -> Void)?
    public var onRevealTarget: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
    }

    /// Resolves path metadata via `lstat`, `stat` (for symlinks to directories), and `realpath`
    /// under `withMaterializationOff` without opening or downloading file bytes.
    public func resolveTarget(_ rawPath: String) -> FileLocksmithResolvedTarget? {
        guard let normalized = FileLocksmithModel.normalizeRawPath(rawPath) else {
            return nil
        }
        return withMaterializationOff { () -> FileLocksmithResolvedTarget? in
            var statBuf = stat()
            guard Darwin.lstat(normalized, &statBuf) == 0 else {
                return nil
            }
            let canonical: String
            if let resolvedPtr = realpath(normalized, nil) {
                defer { free(resolvedPtr) }
                canonical = String(cString: resolvedPtr)
            } else {
                canonical = normalized
            }
            let fileType = statBuf.st_mode & S_IFMT
            let isDirectory: Bool
            if fileType == S_IFDIR {
                isDirectory = true
            } else if fileType == S_IFLNK {
                var targetStat = stat()
                isDirectory =
                    Darwin.lstat(canonical, &targetStat) == 0 && (targetStat.st_mode & S_IFMT) == S_IFDIR
            } else {
                isDirectory = false
            }
            let rawName = URL(fileURLWithPath: normalized).lastPathComponent
            let displayName = rawName.isEmpty ? "/" : rawName
            return FileLocksmithResolvedTarget(
                path: normalized,
                canonicalPath: canonical,
                displayName: displayName,
                isDirectory: isDirectory
            )
        }
    }

    /// Scans all current-user processes off the main thread using pure Darwin `libproc`.
    public func scanLockHolders(
        for target: FileLocksmithResolvedTarget,
        completion: @escaping @MainActor (FileLocksmithScanResult) -> Void
    ) {
        var guiApps: [Int32: FileLocksmithAppMetadata] = [:]
        for app in NSWorkspace.shared.runningApplications {
            guiApps[app.processIdentifier] = FileLocksmithAppMetadata(
                localizedName: app.localizedName,
                bundleID: app.bundleIdentifier,
                bundlePath: app.bundleURL?.path(percentEncoded: false),
                isRegular: app.activationPolicy == .regular
            )
        }
        let ownPID = getpid()
        let appsSnapshot = guiApps
        scanQueue.async {
            let result = Self.scanWithLibproc(
                targetPath: target.path,
                canonicalPath: target.canonicalPath,
                isDirectory: target.isDirectory,
                ownPID: ownPID,
                guiApps: appsSnapshot
            )
            Task { @MainActor in
                completion(result)
            }
        }
    }

    /// Sends graceful terminate (`NSRunningApplication.terminate()` / `SIGTERM`) or confirmed
    /// force terminate (`forceTerminate()` / `SIGKILL`) while enforcing the protected-process shield.
    public func terminateProcess(pid: Int32, force: Bool) -> Bool {
        let ownPID = getpid()
        guard pid > 1, pid != ownPID else {
            return false
        }
        if let app = NSRunningApplication(processIdentifier: pid) {
            if FileLocksmithModel.isProtectedProcess(
                pid: pid,
                processName: app.localizedName ?? "",
                bundleID: app.bundleIdentifier,
                ownPID: ownPID
            ) {
                return false
            }
            return force ? app.forceTerminate() : app.terminate()
        }
        let fallbackName = Self.readProcessName(pid: pid)
        if FileLocksmithModel.isProtectedProcess(
            pid: pid,
            processName: fallbackName,
            bundleID: nil,
            ownPID: ownPID
        ) {
            return false
        }
        return kill(pid, force ? SIGKILL : SIGTERM) == 0
    }

    public func chooseTargetPath() -> String? {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.treatsFilePackagesAsDirectories = false
        panel.prompt = "Inspect Locks"
        guard panel.runModal() == .OK, let url = panel.url else {
            return nil
        }
        return url.path(percentEncoded: false)
    }

    public func readClipboardPath() -> String? {
        let pasteboard = NSPasteboard.general
        if let urls = pasteboard.readObjects(forClasses: [NSURL.self]) as? [URL],
            let fileURL = urls.first(where: \.isFileURL)
        {
            return fileURL.path(percentEncoded: false)
        }
        if let text = pasteboard.string(forType: .string) {
            return FileLocksmithModel.normalizeRawPath(text)
        }
        return nil
    }

    public func revealInFinder(_ path: String) {
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    }

    public func showOrUpdate(snapshot: FileLocksmithSnapshot) {
        let hud: FileLocksmithOverlayPanel
        if let existing = overlay {
            hud = existing
        } else {
            let created = FileLocksmithOverlayPanel(
                screenFrameProvider: screenFrameProvider,
                ordersOnScreen: ordersOnScreen
            )
            created.onPickTarget = { [weak self] in self?.onPickTarget?() }
            created.onDropTargetPath = { [weak self] path in self?.onDropTargetPath?(path) }
            created.onPastePath = { [weak self] in self?.onPastePath?() }
            created.onRefresh = { [weak self] in self?.onRefresh?() }
            created.onGracefulQuit = { [weak self] pid in self?.onGracefulQuit?(pid) }
            created.onForceQuit = { [weak self] pid in self?.onForceQuit?(pid) }
            created.onCancelForceQuit = { [weak self] in self?.onCancelForceQuit?() }
            created.onRevealTarget = { [weak self] in self?.onRevealTarget?() }
            created.onClose = { [weak self] in self?.onClose?() }
            overlay = created
            hud = created
        }
        hud.showOrUpdate(snapshot: snapshot)
    }

    public func hide() {
        overlay?.hidePanel()
        overlay?.close()
        overlay = nil
    }

    public func tearDown() {
        hide()
    }

    private nonisolated static func scanWithLibproc(
        targetPath: String,
        canonicalPath: String,
        isDirectory: Bool,
        ownPID: Int32,
        guiApps: [Int32: FileLocksmithAppMetadata]
    ) -> FileLocksmithScanResult {
        let initialCount = proc_listallpids(nil, 0)
        guard initialCount > 0 else {
            return FileLocksmithScanResult(scannedProcessCount: 0, holders: [])
        }
        var pids = [pid_t](repeating: 0, count: Int(initialCount) + pidHeadroom)
        let writtenCount = pids.withUnsafeMutableBytes { buf -> Int32 in
            proc_listallpids(buf.baseAddress, Int32(buf.count))
        }
        guard writtenCount > 0 else {
            return FileLocksmithScanResult(scannedProcessCount: 0, holders: [])
        }

        let count = min(Int(writtenCount), pids.count)
        let vnodeInfoSize = Int32(MemoryLayout<vnode_fdinfowithpath>.size)
        let cwdInfoSize = Int32(MemoryLayout<proc_vnodepathinfo>.size)
        let fdStride = MemoryLayout<proc_fdinfo>.size

        var scanned = 0
        var holders: [FileLockHolder] = []

        for idx in 0..<count {
            let pid = pids[idx]
            guard pid > 0 else { continue }
            scanned += 1

            var openFileMatches = 0
            var cwdMatched = false

            let fdBytesNeeded = proc_pidinfo(pid, PROC_PIDLISTFDS, 0, nil, 0)
            if fdBytesNeeded > 0 {
                let fdCapacity = Int(fdBytesNeeded) / fdStride + fdHeadroom
                var fds = [proc_fdinfo](repeating: proc_fdinfo(), count: fdCapacity)
                let gotBytes = fds.withUnsafeMutableBytes { buf -> Int32 in
                    proc_pidinfo(pid, PROC_PIDLISTFDS, 0, buf.baseAddress, Int32(buf.count))
                }
                if gotBytes > 0 {
                    let fdCount = Int(gotBytes) / fdStride
                    for fdIdx in 0..<fdCount {
                        let fd = fds[fdIdx]
                        guard fd.proc_fdtype == UInt32(PROX_FDTYPE_VNODE) else { continue }
                        var vnodeInfo = vnode_fdinfowithpath()
                        let got = proc_pidfdinfo(
                            pid,
                            fd.proc_fd,
                            PROC_PIDFDVNODEPATHINFO,
                            &vnodeInfo,
                            vnodeInfoSize
                        )
                        guard got == vnodeInfoSize else { continue }
                        let path = cString(from: vnodeInfo.pvip.vip_path)
                        if matchesEither(
                            candidate: path,
                            targetPath: targetPath,
                            canonicalPath: canonicalPath,
                            isDirectory: isDirectory
                        ) {
                            openFileMatches += 1
                        }
                    }
                }
            }

            var cwdInfo = proc_vnodepathinfo()
            if proc_pidinfo(pid, PROC_PIDVNODEPATHINFO, 0, &cwdInfo, cwdInfoSize) == cwdInfoSize {
                let cwdPath = cString(from: cwdInfo.pvi_cdir.vip_path)
                if matchesEither(
                    candidate: cwdPath,
                    targetPath: targetPath,
                    canonicalPath: canonicalPath,
                    isDirectory: isDirectory
                ) {
                    cwdMatched = true
                }
            }

            guard openFileMatches > 0 || cwdMatched else { continue }

            let lockKind: FileLockKind
            if openFileMatches > 0, cwdMatched {
                lockKind = .both
            } else if openFileMatches > 0 {
                lockKind = .openFile
            } else {
                lockKind = .workingDirectory
            }

            let execPath = readExecutablePath(pid: pid)
            let fallbackName = readProcessName(pid: pid)
            let appInfo = guiApps[pid]
            let resolvedName =
                appInfo?.localizedName.flatMap { $0.isEmpty ? nil : $0 }
                ?? (execPath.isEmpty ? nil : URL(fileURLWithPath: execPath).lastPathComponent)
                ?? (fallbackName.isEmpty ? "Process \(pid)" : fallbackName)

            let isProtected = FileLocksmithModel.isProtectedProcess(
                pid: pid,
                processName: resolvedName,
                bundleID: appInfo?.bundleID,
                ownPID: ownPID
            )

            holders.append(
                FileLockHolder(
                    pid: pid,
                    processName: resolvedName,
                    executablePath: execPath,
                    bundleID: appInfo?.bundleID,
                    bundlePath: appInfo?.bundlePath,
                    isGUIApp: appInfo?.isRegular == true,
                    lockKind: lockKind,
                    matchedPathCount: max(1, openFileMatches + (cwdMatched ? 1 : 0)),
                    isProtected: isProtected
                )
            )
        }

        return FileLocksmithScanResult(scannedProcessCount: scanned, holders: holders)
    }

    private nonisolated static func matchesEither(
        candidate: String,
        targetPath: String,
        canonicalPath: String,
        isDirectory: Bool
    ) -> Bool {
        if FileLocksmithModel.matchesTarget(
            candidatePath: candidate,
            targetPath: targetPath,
            isDirectory: isDirectory
        ) {
            return true
        }
        if canonicalPath != targetPath {
            return FileLocksmithModel.matchesTarget(
                candidatePath: candidate,
                targetPath: canonicalPath,
                isDirectory: isDirectory
            )
        }
        return false
    }

    private nonisolated static func readExecutablePath(pid: Int32) -> String {
        var buf = [CChar](repeating: 0, count: pathBufferCapacity)
        let len = proc_pidpath(pid, &buf, UInt32(buf.count))
        guard len > 0 else { return "" }
        let bytes = buf.prefix(Int(len)).map { UInt8(bitPattern: $0) }
        return String(decoding: bytes, as: UTF8.self)
    }

    private nonisolated static func readProcessName(pid: Int32) -> String {
        var buf = [CChar](repeating: 0, count: procNameBufferCapacity)
        let len = proc_name(pid, &buf, UInt32(buf.count))
        guard len > 0 else { return "" }
        let bytes = buf.prefix(Int(len)).map { UInt8(bitPattern: $0) }
        return String(decoding: bytes, as: UTF8.self)
    }

    private nonisolated static func cString<T>(from tuple: T) -> String {
        withUnsafeBytes(of: tuple) { raw in
            let bytes = raw.prefix { $0 != 0 }
            return String(decoding: bytes, as: UTF8.self)
        }
    }
}

/// Deterministic headless driver for tests and `--system-runner record` runs.
/// Never touches real OS processes, `libproc`, signals, or `NSOpenPanel`.
@MainActor
public final class RecordingFileLocksmithDriver: FileLocksmithDriver {
    public var stubTargets: [String: FileLocksmithResolvedTarget] = [:]
    public var stubHolders: [FileLockHolder] = []
    public var stubScannedCount: Int = 42
    public var stubClipboardPath: String?
    public var stubChosenPath: String?
    public var terminationResult: Bool = true
    public var removeHolderOnTerminate: Bool = true

    public private(set) var isShown: Bool = false
    public private(set) var scanCount: Int = 0
    public private(set) var showCount: Int = 0
    public private(set) var hideCount: Int = 0
    public private(set) var tearDownCount: Int = 0
    public private(set) var gracefulQuitPIDs: [Int32] = []
    public private(set) var forceQuitPIDs: [Int32] = []
    public private(set) var revealedPaths: [String] = []
    public private(set) var lastSnapshot: FileLocksmithSnapshot?

    public var onPickTarget: (@MainActor () -> Void)?
    public var onDropTargetPath: (@MainActor (String) -> Void)?
    public var onPastePath: (@MainActor () -> Void)?
    public var onRefresh: (@MainActor () -> Void)?
    public var onGracefulQuit: (@MainActor (Int32) -> Void)?
    public var onForceQuit: (@MainActor (Int32) -> Void)?
    public var onCancelForceQuit: (@MainActor () -> Void)?
    public var onRevealTarget: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(stubHolders: [FileLockHolder] = [], stubScannedCount: Int = 42) {
        self.stubHolders = stubHolders
        self.stubScannedCount = stubScannedCount
    }

    public func resolveTarget(_ rawPath: String) -> FileLocksmithResolvedTarget? {
        guard let normalized = FileLocksmithModel.normalizeRawPath(rawPath) else {
            return nil
        }
        if let mapped = stubTargets[normalized] {
            return mapped
        }
        return stubTargets[rawPath]
    }

    public func scanLockHolders(
        for target: FileLocksmithResolvedTarget,
        completion: @escaping @MainActor (FileLocksmithScanResult) -> Void
    ) {
        scanCount += 1
        completion(FileLocksmithScanResult(scannedProcessCount: stubScannedCount, holders: stubHolders))
    }

    public func terminateProcess(pid: Int32, force: Bool) -> Bool {
        if force {
            forceQuitPIDs.append(pid)
        } else {
            gracefulQuitPIDs.append(pid)
        }
        if terminationResult, removeHolderOnTerminate {
            stubHolders.removeAll { $0.pid == pid }
        }
        return terminationResult
    }

    public func chooseTargetPath() -> String? {
        stubChosenPath
    }

    public func readClipboardPath() -> String? {
        stubClipboardPath
    }

    public func revealInFinder(_ path: String) {
        revealedPaths.append(path)
    }

    public func showOrUpdate(snapshot: FileLocksmithSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func hide() {
        isShown = false
        hideCount += 1
    }

    public func tearDown() {
        isShown = false
        tearDownCount += 1
    }
}
