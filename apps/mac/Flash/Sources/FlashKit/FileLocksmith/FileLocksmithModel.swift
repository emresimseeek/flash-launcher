import Foundation

/// How a process holds a lock or open handle on the inspected file or directory.
public enum FileLockKind: String, Equatable, Sendable {
    case openFile
    case workingDirectory
    case both

    public var badgeTitle: String {
        switch self {
        case .openFile:
            return "Open File"
        case .workingDirectory:
            return "Working Dir"
        case .both:
            return "File + Dir"
        }
    }
}

/// Lifecycle state of the File Locksmith inspector.
public enum FileLocksmithScanState: String, Equatable, Sendable {
    case idle
    case scanning
    case ready
    case targetMissing
}

/// Outcome of requesting termination for a lock holder.
public enum FileLocksmithTerminationOutcome: Equatable, Sendable {
    case terminated
    case armedForceConfirm
    case protectedProcess
    case notFound
    case failed
}

/// One process currently holding an open descriptor or working directory on the target.
/// Privacy rule: `processName`, `executablePath`, `bundleID`, and `bundlePath` are rendered in UI
/// only and must never be written to logs or probes.
public struct FileLockHolder: Equatable, Sendable, Identifiable {
    public var id: Int32 { pid }
    public let pid: Int32
    public let processName: String
    public let executablePath: String
    public let bundleID: String?
    public let bundlePath: String?
    public let isGUIApp: Bool
    public let lockKind: FileLockKind
    public let matchedPathCount: Int
    public let isProtected: Bool

    public init(
        pid: Int32,
        processName: String,
        executablePath: String = "",
        bundleID: String? = nil,
        bundlePath: String? = nil,
        isGUIApp: Bool = false,
        lockKind: FileLockKind = .openFile,
        matchedPathCount: Int = 1,
        isProtected: Bool = false
    ) {
        self.pid = pid
        self.processName = processName
        self.executablePath = executablePath
        self.bundleID = bundleID
        self.bundlePath = bundlePath
        self.isGUIApp = isGUIApp
        self.lockKind = lockKind
        self.matchedPathCount = max(1, matchedPathCount)
        self.isProtected = isProtected
    }

    /// Concise subtitle showing PID, GUI/CLI classification, and handle count.
    public var detailSubtitle: String {
        let kind = isGUIApp ? "App" : "CLI"
        let handles = matchedPathCount == 1 ? "1 handle" : "\(matchedPathCount) handles"
        return "PID \(pid) \u{00B7} \(kind) \u{00B7} \(handles)"
    }
}

/// Renderable snapshot handed from `FileLocksmithController` to the overlay panel.
public struct FileLocksmithSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let targetPath: String?
    public let targetDisplayName: String?
    public let isDirectory: Bool
    public let scanState: FileLocksmithScanState
    public let scannedProcessCount: Int
    public let holders: [FileLockHolder]
    public let pendingForceConfirmPID: Int32?
    public let statusMessage: String?
    public let summaryText: String

    public init(
        isShown: Bool,
        targetPath: String?,
        targetDisplayName: String?,
        isDirectory: Bool,
        scanState: FileLocksmithScanState,
        scannedProcessCount: Int,
        holders: [FileLockHolder],
        pendingForceConfirmPID: Int32?,
        statusMessage: String?,
        summaryText: String
    ) {
        self.isShown = isShown
        self.targetPath = targetPath
        self.targetDisplayName = targetDisplayName
        self.isDirectory = isDirectory
        self.scanState = scanState
        self.scannedProcessCount = scannedProcessCount
        self.holders = holders
        self.pendingForceConfirmPID = pendingForceConfirmPID
        self.statusMessage = statusMessage
        self.summaryText = summaryText
    }
}

/// Pure `@MainActor` state machine for File Locksmith: path normalization, directory-prefix matching,
/// critical system process protection shield, and two-step Force Quit confirmation.
@MainActor
public final class FileLocksmithModel {
    private nonisolated static let protectedProcessNames: Set<String> = [
        "kernel_task",
        "launchd",
        "windowserver",
        "loginwindow",
        "mds",
        "mds_stores",
        "opendirectoryd",
        "coreaudiod",
        "syslogd",
        "configd",
        "diskarbitrationd",
        "securityd",
        "trustd",
        "usereventagent",
        "fseventsd",
        "distnoted",
        "notifyd",
        "cfprefsd",
        "bluetoothd",
        "powerd",
        "runningboardd",
        "backboardd",
    ]

    private nonisolated static let protectedBundleIDs: Set<String> = [
        "com.apple.loginwindow",
        "com.apple.windowserver",
        "com.apple.dock",
        "com.apple.systemuiserver",
        "com.apple.controlcenter",
    ]

    public private(set) var isShown: Bool = false
    public private(set) var targetPath: String?
    public private(set) var targetDisplayName: String?
    public private(set) var isDirectory: Bool = false
    public private(set) var scanState: FileLocksmithScanState = .idle
    public private(set) var scannedProcessCount: Int = 0
    public private(set) var holders: [FileLockHolder] = []
    public private(set) var pendingForceConfirmPID: Int32?
    public private(set) var pendingForceArmedAt: Date?
    public private(set) var statusMessage: String?

    public init() {}

    /// Privacy-safe menu summary (never includes file paths or process names).
    public var summaryText: String {
        guard isShown else { return "File Locksmith" }
        switch scanState {
        case .idle:
            return "File Locksmith"
        case .scanning:
            return "File Locksmith \u{00B7} Scanning"
        case .targetMissing:
            return "File Locksmith \u{00B7} Missing"
        case .ready:
            let count = holders.count
            let noun = count == 1 ? "lock" : "locks"
            return "File Locksmith \u{00B7} \(count) \(noun)"
        }
    }

    /// Returns `true` when `pid` or the process identity must never be signalled or terminated.
    public nonisolated static func isProtectedProcess(
        pid: Int32,
        processName: String,
        bundleID: String?,
        ownPID: Int32
    ) -> Bool {
        if pid <= 1 || pid == ownPID {
            return true
        }
        let lowerName = processName.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if protectedProcessNames.contains(lowerName) {
            return true
        }
        if let bundle = bundleID?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased(),
            protectedBundleIDs.contains(bundle)
        {
            return true
        }
        return false
    }

    /// Normalizes raw user or clipboard path strings without touching disk contents or triggering
    /// iCloud dataless downloads.
    public nonisolated static func normalizeRawPath(_ raw: String) -> String? {
        var trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if (trimmed.hasPrefix("\"") && trimmed.hasSuffix("\""))
            || (trimmed.hasPrefix("'") && trimmed.hasSuffix("'")),
            trimmed.count >= 2
        {
            trimmed = String(trimmed.dropFirst().dropLast())
        }
        if trimmed.hasPrefix("file://"), let url = URL(string: trimmed), url.isFileURL {
            trimmed = url.path(percentEncoded: false)
        }
        guard !trimmed.isEmpty else { return nil }
        let expanded = NSString(string: trimmed).expandingTildeInPath
        let standardized = URL(fileURLWithPath: expanded).standardizedFileURL.path(percentEncoded: false)
        return stripTrailingSlashes(standardized)
    }

    /// Returns `true` when an open file descriptor or working directory (`candidatePath`) matches
    /// the inspected file or resides inside the inspected directory (`targetPath`).
    public nonisolated static func matchesTarget(
        candidatePath: String,
        targetPath: String,
        isDirectory: Bool
    ) -> Bool {
        let candidate = stripTrailingSlashes(candidatePath)
        let target = stripTrailingSlashes(targetPath)
        guard !candidate.isEmpty, !target.isEmpty else { return false }
        if candidate == target {
            return true
        }
        guard isDirectory else {
            return false
        }
        if target == "/" {
            return candidate.hasPrefix("/")
        }
        return candidate.hasPrefix(target + "/")
    }

    /// Marks the overlay visible while preserving idle or previously inspected state.
    public func markShown() {
        isShown = true
    }

    /// Begins a scan for a resolved target path.
    public func beginScan(targetPath: String, displayName: String, isDirectory: Bool) {
        self.isShown = true
        self.targetPath = targetPath
        self.targetDisplayName = displayName
        self.isDirectory = isDirectory
        self.scanState = .scanning
        self.pendingForceConfirmPID = nil
        self.pendingForceArmedAt = nil
        self.statusMessage = "Scanning active processes..."
    }

    /// Records that the requested path does not exist on disk.
    public func markTargetMissing() {
        self.scanState = .targetMissing
        self.holders = []
        self.scannedProcessCount = 0
        self.pendingForceConfirmPID = nil
        self.pendingForceArmedAt = nil
        self.statusMessage = "Target path could not be found"
    }

    /// Applies a finished scan result, sorting holders deterministically and pruning stale confirmation state.
    public func applyScanResult(scannedProcessCount: Int, holders: [FileLockHolder]) {
        self.scannedProcessCount = max(0, scannedProcessCount)
        self.holders = holders.sorted { lhs, rhs in
            if lhs.isProtected != rhs.isProtected {
                return !lhs.isProtected
            }
            if lhs.isGUIApp != rhs.isGUIApp {
                return lhs.isGUIApp
            }
            return lhs.pid < rhs.pid
        }
        self.scanState = .ready
        if let pending = pendingForceConfirmPID, !self.holders.contains(where: { $0.pid == pending }) {
            pendingForceConfirmPID = nil
            pendingForceArmedAt = nil
        }
        if self.holders.isEmpty {
            statusMessage = "No active process holds a lock on this item"
        } else {
            let count = self.holders.count
            let noun = count == 1 ? "process holds" : "processes hold"
            statusMessage = "\(count) \(noun) this item"
        }
    }

    /// Looks up a holder by PID.
    public func holder(for pid: Int32) -> FileLockHolder? {
        holders.first(where: { $0.pid == pid })
    }

    /// Two-step explicit confirmation guard for `Force Quit` (`SIGKILL`).
    /// First invocation arms confirmation; second invocation for the same unprotected PID confirms
    /// only after `minDwellSeconds` has elapsed so accidental double-clicks never trigger `SIGKILL`.
    public func consumeForceQuitConfirmation(
        for pid: Int32,
        now: Date = Date(),
        minDwellSeconds: TimeInterval = 0
    ) -> FileLocksmithTerminationOutcome {
        guard let holder = holder(for: pid) else {
            pendingForceConfirmPID = nil
            pendingForceArmedAt = nil
            return .notFound
        }
        if holder.isProtected {
            pendingForceConfirmPID = nil
            pendingForceArmedAt = nil
            statusMessage = "Protected system process cannot be terminated"
            return .protectedProcess
        }
        if pendingForceConfirmPID == pid {
            if minDwellSeconds > 0, let armedAt = pendingForceArmedAt,
                now.timeIntervalSince(armedAt) < minDwellSeconds
            {
                statusMessage = "Click Confirm Kill to force-quit this process"
                return .armedForceConfirm
            }
            pendingForceConfirmPID = nil
            pendingForceArmedAt = nil
            return .terminated
        }
        pendingForceConfirmPID = pid
        pendingForceArmedAt = now
        statusMessage = "Click Confirm Kill to force-quit this process"
        return .armedForceConfirm
    }

    /// Clears any armed Force Quit confirmation.
    public func cancelForceConfirm() {
        pendingForceConfirmPID = nil
        pendingForceArmedAt = nil
    }

    /// Updates the user-facing privacy-safe status banner.
    public func setStatus(_ message: String?) {
        statusMessage = message
    }

    /// Resets transient state when the overlay hides or shuts down.
    public func clearAndHide() {
        isShown = false
        targetPath = nil
        targetDisplayName = nil
        isDirectory = false
        scanState = .idle
        scannedProcessCount = 0
        holders = []
        pendingForceConfirmPID = nil
        pendingForceArmedAt = nil
        statusMessage = nil
    }

    public func snapshot() -> FileLocksmithSnapshot {
        FileLocksmithSnapshot(
            isShown: isShown,
            targetPath: targetPath,
            targetDisplayName: targetDisplayName,
            isDirectory: isDirectory,
            scanState: scanState,
            scannedProcessCount: scannedProcessCount,
            holders: holders,
            pendingForceConfirmPID: pendingForceConfirmPID,
            statusMessage: statusMessage,
            summaryText: summaryText
        )
    }

    private nonisolated static func stripTrailingSlashes(_ path: String) -> String {
        var result = path
        while result.count > 1, result.hasSuffix("/") {
            result.removeLast()
        }
        return result
    }
}
