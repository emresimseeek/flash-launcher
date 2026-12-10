import FlashCore
import Foundation

/// Inputs evaluated freshly on each screenshot read so folder settings, system save location, and
/// Full Disk Access state are never cached across scope entries or latest-screenshot runs.
public struct ScreenshotFoldersContext: Sendable {
    public let home: String
    public let volumes: any VolumeReads
    public let mounts: FileServices.Mounts?
    public let diskStat: any DiskStat
    public let isTimingRecordMode: Bool
    public let timingTmpDir: String
    public let configuredFolders: [String]
    public let accessState: @Sendable () -> AccessState
    public let systemLocation: @Sendable () -> String?

    public init(
        home: String,
        volumes: any VolumeReads,
        mounts: FileServices.Mounts? = nil,
        diskStat: any DiskStat,
        isTimingRecordMode: Bool,
        timingTmpDir: String = ProcessInfo.processInfo.environment["TMPDIR"] ?? NSTemporaryDirectory(),
        configuredFolders: [String],
        accessState: @escaping @Sendable () -> AccessState,
        systemLocation: @escaping @Sendable () -> String? = {
            UserDefaults(suiteName: "com.apple.screencapture")?.string(forKey: "location")
        }
    ) {
        self.home = home
        self.volumes = volumes
        self.mounts = mounts
        self.diskStat = diskStat
        self.isTimingRecordMode = isTimingRecordMode
        self.timingTmpDir = timingTmpDir
        self.configuredFolders = configuredFolders
        self.accessState = accessState
        self.systemLocation = systemLocation
    }
}

/// Resolved readable screenshot folders and protected-folder counts before any directory listing runs.
public struct ScreenshotFolderResolution: Equatable, Sendable {
    public let readable: [String]
    public let foldersCount: Int
    public let blockedCount: Int
    public let allBlocked: Bool
    public let skippedTiming: Bool
}

/// Resolves which screenshot folders may be listed without ever probing protected folders.
public enum ScreenshotFolders {
    public static func resolve(_ context: ScreenshotFoldersContext) -> ScreenshotFolderResolution {
        if context.isTimingRecordMode {
            return resolveTimingMode(context)
        }
        let access = context.accessState()
        if !context.configuredFolders.isEmpty {
            let expanded = RootSpelling.expand(context.configuredFolders, home: context.home)
            return classifyFolders(expanded, access: access, context: context)
        }
        return resolveDefaultLocation(access: access, context: context)
    }

    private static func resolveTimingMode(_ context: ScreenshotFoldersContext) -> ScreenshotFolderResolution {
        guard !context.configuredFolders.isEmpty else {
            return ScreenshotFolderResolution(
                readable: [], foldersCount: 0, blockedCount: 0, allBlocked: false, skippedTiming: true)
        }
        let expanded = RootSpelling.expand(context.configuredFolders, home: context.home)
        let allowed = expanded.filter { isInside($0, root: context.timingTmpDir) }
        guard !allowed.isEmpty else {
            return ScreenshotFolderResolution(
                readable: [], foldersCount: expanded.count, blockedCount: 0, allBlocked: false, skippedTiming: true)
        }
        return ScreenshotFolderResolution(
            readable: allowed, foldersCount: allowed.count, blockedCount: 0, allBlocked: false, skippedTiming: false)
    }

    private static func resolveDefaultLocation(
        access: AccessState,
        context: ScreenshotFoldersContext
    ) -> ScreenshotFolderResolution {
        if let raw = context.systemLocation()?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty,
            let candidate = RootSpelling.expand([raw], home: context.home).first,
            candidate.hasPrefix("/")
        {
            let checked = classifyFolders([candidate], access: access, context: context)
            if checked.allBlocked {
                return checked
            }
            if !checked.readable.isEmpty {
                let isDirectory = withMaterializationOff { context.diskStat.lstat(candidate)?.isDirectory == true }
                if isDirectory {
                    return checked
                }
            }
        }
        let desktop = RootSpelling.expand(["~/Desktop"], home: context.home)
        return classifyFolders(desktop, access: access, context: context)
    }

    private static func classifyFolders(
        _ roots: [String],
        access: AccessState,
        context: ScreenshotFoldersContext
    ) -> ScreenshotFolderResolution {
        let resolvedMounts = context.mounts ?? context.volumes.mounts()
        let found = BlockedList.classify(
            access: access, home: context.home, roots: roots, volumes: context.volumes, mounts: resolvedMounts)
        var readable: [String] = []
        var blockedCount = 0
        for root in roots {
            if found.blocked.contains(where: { isInside(root, root: $0) }) {
                blockedCount += 1
            } else {
                readable.append(root)
            }
        }
        return ScreenshotFolderResolution(
            readable: readable,
            foldersCount: roots.count,
            blockedCount: blockedCount,
            allBlocked: !roots.isEmpty && readable.isEmpty && blockedCount > 0,
            skippedTiming: false
        )
    }

    static func isInside(_ path: String, root: String) -> Bool {
        let p = BlockedList.textual(trimmedPath(path))
        let r = BlockedList.textual(trimmedPath(root))
        guard !p.isEmpty, !r.isEmpty, p.hasPrefix("/"), r.hasPrefix("/") else { return false }
        if r == "/" { return true }
        let pKey = folderKey(p)
        let rKey = folderKey(r)
        return pKey == rKey || pKey.hasPrefix(rKey + "/")
    }
}
