import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

/// Optional Info.plist fields for `writeBundle`.
struct BundleFixture {
    var displayName: String? = nil
    var bundleName: String? = nil
    var isUIElement: Bool = false
    var isBackgroundOnly: Bool = false
    var executable: String? = nil
    var executableData: Data? = nil
}

/// Writes `<folder>/<name>.app/Contents/Info.plist` and returns the bundle path.
@discardableResult
func writeBundle(
    in folder: String, name: String, id: String?, options: BundleFixture = BundleFixture()
) -> String {
    let bundle = folder + "/" + name + ".app"
    let contents = bundle + "/Contents"
    try? FileManager.default.createDirectory(atPath: contents, withIntermediateDirectories: true)
    var plist: [String: Any] = [:]
    if let id { plist["CFBundleIdentifier"] = id }
    if let displayName = options.displayName { plist["CFBundleDisplayName"] = displayName }
    if let bundleName = options.bundleName { plist["CFBundleName"] = bundleName }
    if options.isUIElement { plist["LSUIElement"] = true }
    if options.isBackgroundOnly { plist["LSBackgroundOnly"] = true }
    if let executable = options.executable { plist["CFBundleExecutable"] = executable }
    if let data = try? PropertyListSerialization.data(fromPropertyList: plist, format: .xml, options: 0) {
        try? data.write(to: URL(filePath: contents + "/Info.plist"))
    }
    if let executable = options.executable, let executableData = options.executableData {
        let macOS = contents + "/MacOS"
        try? FileManager.default.createDirectory(atPath: macOS, withIntermediateDirectories: true)
        try? executableData.write(to: URL(filePath: macOS + "/" + executable))
    }
    return bundle
}

/// Moves a fixture's Info.plist time forward, as an app update does.
func touchPlist(_ bundle: String, secondsLater: Double = 5) {
    let path = bundle + "/Contents/Info.plist"
    let date = Date().addingTimeInterval(secondsLater)
    try? FileManager.default.setAttributes([.modificationDate: date], ofItemAtPath: path)
}

/// The disk reader with the bundle's file name as its display name: `displayName(atPath:)` asks
/// LaunchServices, and four parallel catalog tests once waited ten minutes on its reply (sampled
/// 2026-11-26). The real call is covered by `bundleRecordUsesDisplayNameAndAltNames`.
func fixtureFileSystem() -> DiskBundleFileSystem {
    DiskBundleFileSystem(displayName: { (($0 as NSString).lastPathComponent as NSString).deletingPathExtension })
}

/// Counts every file-system access of app discovery, per path.
final class CountingFileSystem: BundleFileSystem {
    private let inner = fixtureFileSystem()
    private let counts = Mutex<(reads: [String], stats: [String], lists: [String])>(([], [], []))

    func list(_ directory: String) -> [String] {
        counts.withLock { $0.lists.append(directory) }
        return inner.list(directory)
    }

    func isDirectory(_ path: String) -> Bool {
        counts.withLock { $0.stats.append(path) }
        return inner.isDirectory(path)
    }

    func plistModifiedMs(_ bundle: String) -> Int64? {
        counts.withLock { $0.stats.append(bundle) }
        return inner.plistModifiedMs(bundle)
    }

    func bundleModifiedMs(_ bundle: String, executable: String?) -> Int64? {
        counts.withLock { $0.stats.append(bundle) }
        return inner.bundleModifiedMs(bundle, executable: executable)
    }

    func read(_ bundle: String) -> Result<BundleRecord, BundleSkip> {
        counts.withLock { $0.reads.append(bundle) }
        return inner.read(bundle)
    }

    var reads: [String] { counts.withLock { $0.reads } }

    func reset() {
        counts.withLock { $0 = ([], [], []) }
    }
}

/// A file system that answers from memory, for the paths that must never be touched for real.
final class MemoryFileSystem: BundleFileSystem {
    private let state: Mutex<(bundles: [String: BundleRecord], accesses: Int)>

    init(_ bundles: [String: BundleRecord]) {
        state = Mutex((bundles, 0))
    }

    var bundles: [String: BundleRecord] { state.withLock { $0.bundles } }

    func remove(_ path: String) {
        state.withLock { _ = $0.bundles.removeValue(forKey: path) }
    }

    func list(_ directory: String) -> [String] {
        state.withLock { state in
            state.bundles.keys.filter { ($0 as NSString).deletingLastPathComponent == directory }.map {
                ($0 as NSString).lastPathComponent
            }
        }
    }

    func isDirectory(_ path: String) -> Bool { state.withLock { $0.bundles[path] != nil } }

    func plistModifiedMs(_ bundle: String) -> Int64? {
        state.withLock { state in
            state.accesses += 1
            return state.bundles[bundle].map { $0.record.modifiedMs }
        }
    }

    func read(_ bundle: String) -> Result<BundleRecord, BundleSkip> {
        state.withLock { state in
            state.accesses += 1
            return state.bundles[bundle].map { .success($0) } ?? .failure(.noPlist)
        }
    }

    var accesses: Int { state.withLock { $0.accesses } }
}

func bundleRecord(
    _ id: String, _ name: String, at path: String, isAgent: Bool = false, ms: Int64 = 1
) -> BundleRecord {
    BundleRecord(
        record: AppRecord(stableID: id, name: name, launch: path, iconKey: id, modifiedMs: ms),
        isBackgroundOnly: false, isUIElement: isAgent)
}
