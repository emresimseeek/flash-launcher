import Darwin
import FlashCore
import Foundation
import Synchronization

/// What the icon cache needs of a chosen app: the file version and where the bundle is.
public struct IconEntry: Sendable, Equatable {
    public var iconKey: String
    public var modifiedMs: Int64
    public var launch: String

    public init(iconKey: String, modifiedMs: Int64, launch: String) {
        self.iconKey = iconKey
        self.modifiedMs = modifiedMs
        self.launch = launch
    }
}

/// One directory event as FSEvents reported it.
public struct FolderEvent: Sendable, Equatable {
    public var path: String
    public var mustScanSubDirs: Bool
    public var didRootChange: Bool

    public init(path: String, mustScanSubDirs: Bool = false, didRootChange: Bool = false) {
        self.path = path
        self.mustScanSubDirs = mustScanSubDirs
        self.didRootChange = didRootChange
    }
}

/// The numbers of one scan or rescan (logged as counts only).
public struct ScanStats: Sendable, Equatable {
    public var bundles: Int
    public var reads: Int
    public var cpuNanoseconds: UInt64
    public var wallNanoseconds: UInt64
}

/// The installed apps, one state per stable id: every copy of an id is kept, the chosen
/// one is what the core knows, and every change goes out as a diff of the chosen records, so a
/// rename, a move or an update is one `added` entry and `removed` holds only ids with no copy left.
public actor AppCatalog {
    /// Maximum depth under an app root where `.app` bundles are discovered (`X.app` = 1, `Folder/X.app` = 2).
    private static let maxBundleDepth = 2

    struct Copy: Sendable {
        var path: String
        /// The root index, or `spotlightOrigin` for a Spotlight hit outside the roots.
        var origin: Int
        var bundle: BundleRecord
    }

    private let roots: AppRoots
    private let fileSystem: BundleFileSystem
    /// nil once `close()` ran. Every core call holds this lock, so `close()` waits for one in flight.
    private let coreRef: Mutex<CoreClient?>
    private let log: LogSink
    private let onChosen: @Sendable (_ all: [IconEntry], _ changed: [IconEntry]) -> Void
    private var copies: [String: [Copy]] = [:]
    /// The record last sent to the core, per lowercased stable id.
    private var chosen: [String: AppRecord] = [:]
    /// Synchronous mirror of each chosen app's reveal path (by lowercased stable id) for main-thread
    /// row actions without hopping onto the catalog actor.
    private let revealPaths = Mutex<[String: String]>([:])
    /// A failed sync leaves the core's view unknown: the next change sends everything.
    private var needsFullSync = false
    private var spotlightPaths: Set<String> = []
    private var spotlightOrigin: Int { roots.paths.count }

    public init(
        roots: AppRoots, fileSystem: BundleFileSystem, core: CoreClient, log: LogSink,
        onChosen: @escaping @Sendable (_ all: [IconEntry], _ changed: [IconEntry]) -> Void = { _, _ in }
    ) {
        self.roots = roots
        self.fileSystem = fileSystem
        self.coreRef = Mutex(core)
        self.log = log
        self.onChosen = onChosen
    }

    /// Lets go of the core (quit). `applicationWillTerminate` cannot await this actor and the
    /// app exits as soon as it returns, so the catalog must stop holding the core synchronously:
    /// scans and tasks still running afterwards find no core and send nothing.
    public nonisolated func close() {
        coreRef.withLock { $0 = nil }
    }

    /// The bundle path last sent to the core for `bundleID`, read synchronously from RAM.
    public nonisolated func revealPath(for bundleID: String) -> String? {
        revealPaths.withLock { $0[bundleID.lowercased()] }
    }

    private func publishRevealPaths(_ records: [String: AppRecord]) {
        var paths: [String: String] = [:]
        paths.reserveCapacity(records.count)
        for (key, record) in records where !record.revealPath.isEmpty {
            paths[key] = record.revealPath
        }
        revealPaths.withLock { $0 = paths }
    }

    /// Runs `body` on the core under the lock `close()` takes; false once the catalog is closed.
    private func callCore(_ body: (CoreClient) throws(FlashError) -> Void) throws(FlashError) -> Bool {
        try coreRef.withLock { (core: inout sending CoreClient?) throws(FlashError) -> Bool in
            guard let core else { return false }
            try body(core)
            return true
        }
    }

    // MARK: reading

    /// The chosen records, preferred order (tests and the icon pass).
    public var chosenRecords: [AppRecord] {
        Self.sortedByLaunch(chosen.values)
    }

    public var isDirty: Bool { needsFullSync }

    /// The names of the chosen apps among `ids` (lowercased), keyed by those ids. Reads only what
    /// the last scan kept, so the known-apps check costs no disk or LaunchServices call.
    public func names(ofIDs ids: Set<String>) -> [String: String] {
        var out: [String: String] = [:]
        for id in ids {
            if let record = chosen[id] {
                out[id] = record.name
            }
        }
        return out
    }

    /// The icon cache's view of every chosen app.
    public var iconEntries: [IconEntry] {
        chosenRecords.map(IconEntry.init(record:))
    }

    private static func sortedByLaunch<S: Sequence>(_ records: S) -> [AppRecord] where S.Element == AppRecord {
        records.sorted { $0.launch < $1.launch }
    }

    // MARK: scans

    /// Walks the roots, builds the state and sends one `appsSync` of the chosen copies.
    @discardableResult
    public func fullScan() -> ScanStats {
        let started = (cpu: threadCPU(), wall: uptimeNanoseconds())
        var reads = 0
        copies = [:]
        for (index, root) in roots.paths.enumerated() {
            for bundle in listBundles(inRoot: root, fileSystem: fileSystem) {
                reads += 1
                if case .success(let record) = fileSystem.read(bundle) {
                    insert(Copy(path: bundle, origin: index, bundle: record))
                }
            }
        }
        let newChosen = computeChosen()
        // The app runs the first icon pass itself and waits for it, so no notice here.
        sendSync(newChosen, notify: false)
        let stats = ScanStats(
            bundles: newChosen.count, reads: reads, cpuNanoseconds: threadCPU() - started.cpu,
            wallNanoseconds: uptimeNanoseconds() - started.wall)
        log.write(.info, "apps: scanned \(stats.bundles) apps in \(stats.wallNanoseconds / 1_000_000) ms")
        return stats
    }

    /// Spotlight's application bundles. Path rules run before anything is read; agents and helpers
    /// are dropped after; a hit never replaces a root copy.
    public func applySpotlight(_ paths: [String]) {
        var changed = false
        for raw in paths {
            let path = normalizedPath(raw)
            guard spotlightPathAllowed(path, home: roots.home), roots.rootIndex(containing: path) == nil else {
                continue
            }
            guard !hasCopy(at: path) else {
                spotlightPaths.insert(path)
                continue
            }
            guard case .success(let bundle) = fileSystem.read(path), !bundle.isAgent else { continue }
            spotlightPaths.insert(path)
            insert(Copy(path: path, origin: spotlightOrigin, bundle: bundle))
            changed = true
        }
        if changed {
            sendDiff()
        }
    }

    /// FSEvents directory events: each names a directory, not a bundle (FSEvents.h 77-80).
    public func apply(_ events: [FolderEvent]) {
        for event in events {
            let path = normalizedPath(event.path)
            if let index = roots.paths.firstIndex(of: path) {
                relistRoot(index)
            } else if let index = roots.paths.firstIndex(where: { path.hasPrefix($0 + "/") || path == $0 }),
                event.mustScanSubDirs || event.didRootChange
            {
                relistRoot(index)
            } else if let bundle = enclosingBundle(of: path) {
                // Bundles count at depth 1 or 2 only; an event inside a deeper one is no app.
                if let index = roots.rootIndex(containing: bundle), let depth = roots.depth(of: bundle, inRoot: index),
                    depth <= Self.maxBundleDepth
                {
                    refreshBundle(bundle)
                }
            } else if let index = roots.paths.firstIndex(where: { (path as NSString).deletingLastPathComponent == $0 })
            {
                relistFolder(path, rootIndex: index)
            }
            if event.didRootChange || event.mustScanSubDirs, roots.paths.firstIndex(of: path) == nil,
                let index = roots.paths.firstIndex(where: { $0.hasPrefix(path + "/") })
            {
                // A parent of a root moved or was renamed: that root is a new tree.
                relistRoot(index)
            }
        }
        sendDiff()
    }

    /// The wake rescan: lists every root (a `~/Applications` made since launch included) and stats
    /// the remembered Spotlight paths; only new or changed bundles are read.
    @discardableResult
    public func rescan() -> ScanStats {
        let started = (cpu: threadCPU(), wall: uptimeNanoseconds())
        var reads = 0
        for index in roots.paths.indices {
            reads += relistRoot(index)
        }
        for path in spotlightPaths {
            reads += refreshBundle(path, origin: spotlightOrigin)
        }
        sendDiff()
        return ScanStats(
            bundles: chosen.count, reads: reads, cpuNanoseconds: threadCPU() - started.cpu,
            wallNanoseconds: uptimeNanoseconds() - started.wall)
    }

    /// A volume went away: Spotlight copies that vanished leave the state.
    public func volumeUnmounted() {
        var changed = false
        for path in spotlightPaths where fileSystem.plistModifiedMs(path) == nil {
            spotlightPaths.remove(path)
            changed = removeCopy(at: path) || changed
        }
        if changed {
            sendDiff()
        }
    }

    /// `openApplication` failed for `path`. Returns true when the copy was gone, after the diff
    /// (a promotion or a removal) went out.
    @discardableResult
    public func openFailed(at path: String) -> Bool {
        guard fileSystem.plistModifiedMs(path) == nil else { return false }
        spotlightPaths.remove(path)
        if removeCopy(at: path) {
            sendDiff()
        }
        return true
    }

    // MARK: state

    private func insert(_ copy: Copy) {
        let key = copy.bundle.record.stableID.lowercased()
        var list = copies[key] ?? []
        list.removeAll { $0.path == copy.path }
        list.append(copy)
        copies[key] = list
    }

    private func hasCopy(at path: String) -> Bool {
        copies.values.contains { list in list.contains { $0.path == path } }
    }

    @discardableResult
    private func removeCopy(at path: String) -> Bool {
        var removed = false
        for (key, list) in copies {
            let kept = list.filter { $0.path != path }
            if kept.count != list.count {
                removed = true
                copies[key] = kept.isEmpty ? nil : kept
            }
        }
        return removed
    }

    /// Replaces the copies of root `index` with what a listing finds; returns the plists read.
    @discardableResult
    private func relistRoot(_ index: Int) -> Int {
        let root = roots.paths[index]
        let found = listBundles(inRoot: root, fileSystem: fileSystem)
        return replace(where: { $0.origin == index }, with: found, origin: index)
    }

    /// Replaces the copies directly inside a depth-1 folder of root `index`.
    @discardableResult
    private func relistFolder(_ folder: String, rootIndex index: Int) -> Int {
        let found = listBundles(inFolder: folder, fileSystem: fileSystem)
        return replace(
            where: { $0.origin == index && ($0.path as NSString).deletingLastPathComponent == folder }, with: found,
            origin: index)
    }

    /// One bundle changed (an event inside it, or a remembered Spotlight path).
    @discardableResult
    private func refreshBundle(_ path: String, origin: Int? = nil) -> Int {
        let origin = origin ?? roots.rootIndex(containing: path) ?? spotlightOrigin
        return replace(where: { $0.path == path }, with: fileSystem.isDirectory(path) ? [path] : [], origin: origin)
    }

    /// Removes the copies `matching` selects and returns the ones whose path is in `found`.
    private func takeMatching(_ matching: (Copy) -> Bool, found: Set<String>) -> [String: Copy] {
        var existing: [String: Copy] = [:]
        for (key, list) in copies {
            var kept: [Copy] = []
            for copy in list {
                if matching(copy) {
                    if found.contains(copy.path) { existing[copy.path] = copy }
                } else {
                    kept.append(copy)
                }
            }
            copies[key] = kept.isEmpty ? nil : kept
        }
        return existing
    }

    /// Drops the copies `matching` selects that the listing no longer has, keeps unchanged ones
    /// without reading them, and reads only new bundles or ones whose metadata or binary changed.
    private func replace(where matching: (Copy) -> Bool, with found: [String], origin: Int) -> Int {
        let existing = takeMatching(matching, found: Set(found))
        var reads = 0
        for path in found {
            let existingCopy = existing[path]
            let modified = fileSystem.bundleModifiedMs(path, executable: existingCopy?.bundle.executableName)
            if let old = existingCopy, let modified, old.bundle.record.modifiedMs == modified {
                insert(old)
                continue
            }
            guard modified != nil else { continue }
            reads += 1
            guard case .success(let bundle) = fileSystem.read(path) else { continue }
            if origin == spotlightOrigin, bundle.isAgent { continue }
            insert(Copy(path: path, origin: origin, bundle: bundle))
        }
        return reads
    }

    /// The preferred copy per id: the earliest root, then the shorter path (then the path itself,
    /// so the choice never depends on dictionary order).
    private func computeChosen() -> [String: AppRecord] {
        var out: [String: AppRecord] = [:]
        for (key, list) in copies {
            let best = list.min { a, b in
                if a.origin != b.origin { return a.origin < b.origin }
                if a.path.count != b.path.count { return a.path.count < b.path.count }
                return a.path < b.path
            }
            if let best {
                out[key] = best.bundle.record
            }
        }
        return out
    }

    private func sendSync(_ newChosen: [String: AppRecord], notify: Bool = true) {
        let records = Self.sortedByLaunch(newChosen.values)
        do {
            guard try callCore({ (core: CoreClient) throws(FlashError) in try core.appsSync(records) }) else { return }
            needsFullSync = false
        } catch {
            needsFullSync = true
            log.write(.error, "apps sync failed: \(error.kind) \(error.message)")
        }
        chosen = newChosen
        publishRevealPaths(newChosen)
        guard notify else { return }
        let all = records.map(IconEntry.init(record:))
        onChosen(all, all)
    }

    /// Sends the difference of the chosen records, or one full sync after a failure. Returns the
    /// number of ids sent.
    @discardableResult
    private func sendDiff() -> Int {
        let newChosen = computeChosen()
        if needsFullSync {
            sendSync(newChosen)
            return newChosen.count
        }
        var added: [AppRecord] = []
        for (key, record) in newChosen {
            if let old = chosen[key], old == record { continue }
            added.append(record)
        }
        var removed = chosen.keys.filter { newChosen[$0] == nil }.compactMap { chosen[$0]?.stableID }
        // The core matches ids exactly (apps.rs `changed`): a copy spelled differently that takes over
        // would otherwise leave the old spelling as a second row.
        for (key, record) in newChosen {
            if let old = chosen[key], old.stableID != record.stableID {
                removed.append(old.stableID)
            }
        }
        guard !added.isEmpty || !removed.isEmpty else { return 0 }
        added = Self.sortedByLaunch(added)
        do {
            let sorted = removed.sorted()
            let sent = try callCore({ (core: CoreClient) throws(FlashError) in
                try core.appsChanged(added: added, removed: sorted)
            })
            guard sent else { return 0 }
        } catch {
            needsFullSync = true
            log.write(.error, "apps change failed: \(error.kind) \(error.message)")
        }
        chosen = newChosen
        publishRevealPaths(newChosen)
        let all = newChosen.values.map(IconEntry.init(record:))
        let changed = added.map(IconEntry.init(record:))
        onChosen(all, changed)
        return added.count + removed.count
    }
}

/// This thread's CPU time; the rescan budget counts the work, not the wait.
func threadCPU() -> UInt64 {
    clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
}

extension IconEntry {
    init(record: AppRecord) {
        self.init(iconKey: record.iconKey, modifiedMs: record.modifiedMs, launch: record.launch)
    }
}
