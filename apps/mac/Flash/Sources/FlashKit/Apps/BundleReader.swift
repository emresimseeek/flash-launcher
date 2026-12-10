import Darwin
import FlashCore
import Foundation

/// Why a bundle was not listed. Counted, never logged with names.
public enum BundleSkip: Error, Equatable, Sendable {
    case noPlist
    case unreadablePlist
    case noIdentifier
    /// Longer than the core takes for a stable id; one such record would fail the whole batch.
    case badIdentifier
    case badName
    case ownBundle
}

/// One bundle as read from its Info.plist.
public struct BundleRecord: Sendable {
    public var record: AppRecord
    /// `LSBackgroundOnly`: "whether the app runs only in the background".
    public var isBackgroundOnly: Bool
    /// `LSUIElement`: "an agent app that runs in the background and doesn't appear in the Dock".
    public var isUIElement: Bool

    public var isAgent: Bool { isBackgroundOnly || isUIElement }
}

/// Every file-system access of app discovery goes through this seam, so tests can count reads and
/// prove that protected folders are never touched.
public protocol BundleFileSystem: Sendable {
    /// The names in `directory`, hidden ones left out; empty when it cannot be listed.
    func list(_ directory: String) -> [String]
    func isDirectory(_ path: String) -> Bool
    /// The content modification time of `<bundle>/Contents/Info.plist` in Unix ms, nil if missing.
    func plistModifiedMs(_ bundle: String) -> Int64?
    /// Reads and parses the bundle's Info.plist.
    func read(_ bundle: String) -> Result<BundleRecord, BundleSkip>
}

/// Strings longer than this many UTF-8 bytes are dropped or skip the bundle.
let maxNameBytes = CoreLimits.appMaxStringBytes
let maxAltNames = CoreLimits.appMaxAltNames

/// Reads bundles from disk. The plist is read directly, not through `Bundle(url:)`: NSBundle.h
/// warns that "NSBundle caches allocated instances", so a long-running app would keep reading an
/// updated bundle's old dictionary.
public struct DiskBundleFileSystem: BundleFileSystem {
    /// Flash's own bundle id; it is never listed.
    public let ownBundleID: String
    /// The user-facing name: `FileManager.displayName(atPath:)` ("user-friendly names ... localize"),
    /// injected so most tests avoid its LaunchServices round trip.
    private let displayName: @Sendable (String) -> String

    public init(
        ownBundleID: String = "app.flashlauncher.flash",
        displayName: @escaping @Sendable (String) -> String = { FileManager.default.displayName(atPath: $0) }
    ) {
        self.ownBundleID = ownBundleID
        self.displayName = displayName
    }

    public func list(_ directory: String) -> [String] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: directory)) ?? []
        return names.filter { !$0.hasPrefix(".") }
    }

    public func isDirectory(_ path: String) -> Bool {
        var entry = stat()
        guard stat(path, &entry) == 0 else { return false }
        return entry.st_mode & S_IFMT == S_IFDIR
    }

    public func plistModifiedMs(_ bundle: String) -> Int64? {
        var entry = stat()
        guard stat(bundle + "/Contents/Info.plist", &entry) == 0 else { return nil }
        let time = entry.st_mtimespec
        return Int64(time.tv_sec) * 1000 + Int64(time.tv_nsec) / 1_000_000
    }

    public func read(_ bundle: String) -> Result<BundleRecord, BundleSkip> {
        let plistURL = URL(filePath: bundle + "/Contents/Info.plist")
        guard let data = try? Data(contentsOf: plistURL) else { return .failure(.noPlist) }
        guard
            let plist = try? PropertyListSerialization.propertyList(from: data, options: [], format: nil)
                as? [String: Any]
        else { return .failure(.unreadablePlist) }
        return makeBundleRecord(
            plist: plist, bundlePath: bundle, displayName: displayName(bundle),
            modifiedMs: plistModifiedMs(bundle) ?? 0, ownBundleID: ownBundleID)
    }
}

/// The record for one bundle from its plist values (pure, so the rules are unit-tested).
public func makeBundleRecord(
    plist: [String: Any], bundlePath: String, displayName: String, modifiedMs: Int64, ownBundleID: String
) -> Result<BundleRecord, BundleSkip> {
    guard let id = plist["CFBundleIdentifier"] as? String, !id.isEmpty else { return .failure(.noIdentifier) }
    guard id.utf8.count <= maxNameBytes else { return .failure(.badIdentifier) }
    guard id.lowercased() != ownBundleID.lowercased() else { return .failure(.ownBundle) }
    let name = displayName.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !name.isEmpty, name.utf8.count <= maxNameBytes else { return .failure(.badName) }
    let fileName = (bundlePath as NSString).lastPathComponent
    let stem = fileName.hasSuffix(".app") ? String(fileName.dropLast(4)) : fileName
    let candidates = [plist["CFBundleDisplayName"] as? String, plist["CFBundleName"] as? String, stem]
    let alts = altNames(candidates.compactMap { $0 }, excluding: name)
    // A bundle is a file the Finder can show, so every app the catalog finds has a reveal entry.
    let record = AppRecord(
        stableID: id, name: name, altNames: alts, launch: bundlePath, iconKey: id, modifiedMs: modifiedMs,
        revealPath: bundlePath)
    return .success(
        BundleRecord(
            record: record, isBackgroundOnly: boolValue(plist["LSBackgroundOnly"]),
            isUIElement: boolValue(plist["LSUIElement"])))
}

/// Alt names: trimmed, deduplicated case-insensitively against the name and each other, empty and
/// over-long ones dropped, at most 32.
public func altNames(_ candidates: [String], excluding name: String) -> [String] {
    var seen: Set<String> = [name.lowercased()]
    var out: [String] = []
    for candidate in candidates {
        let trimmed = candidate.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.utf8.count <= maxNameBytes else { continue }
        guard seen.insert(trimmed.lowercased()).inserted else { continue }
        out.append(trimmed)
        if out.count == maxAltNames { break }
    }
    return out
}

/// Info.plist booleans appear as booleans, numbers or "YES"/"1" strings in the wild.
private func boolValue(_ value: Any?) -> Bool {
    switch value {
    case let flag as Bool: return flag
    case let number as NSNumber: return number.boolValue
    case let text as String: return ["1", "yes", "true"].contains(text.lowercased())
    default: return false
    }
}
