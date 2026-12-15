import Darwin
import FlashCore
import Foundation

/// Why a bundle was not listed. Counted, never logged with names.
public enum BundleSkip: Error, Equatable, Sendable {
    case noPlist
    case unreadablePlist
    case incompleteBundle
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
    /// `CFBundleExecutable` from Info.plist when declared, so rescans can check the binary too.
    public var executableName: String?

    public init(
        record: AppRecord, isBackgroundOnly: Bool, isUIElement: Bool, executableName: String? = nil
    ) {
        self.record = record
        self.isBackgroundOnly = isBackgroundOnly
        self.isUIElement = isUIElement
        self.executableName = executableName
    }

    public var isAgent: Bool { isBackgroundOnly || isUIElement }
}

/// Every file-system access of app discovery goes through this seam, so tests can count reads and
/// prove that protected folders are never touched.
public protocol BundleFileSystem: Sendable {
    /// The names in `directory`, hidden ones left out; empty when it cannot be listed.
    func list(_ directory: String) -> [String]
    func isDirectory(_ path: String) -> Bool
    /// The freshness timestamp of `<bundle>` in Unix ms, nil if `Contents/Info.plist` is missing.
    func plistModifiedMs(_ bundle: String) -> Int64?
    /// Freshness timestamp including `<bundle>/Contents/MacOS/<executable>` when known.
    func bundleModifiedMs(_ bundle: String, executable: String?) -> Int64?
    /// Reads and parses the bundle's Info.plist.
    func read(_ bundle: String) -> Result<BundleRecord, BundleSkip>
}

extension BundleFileSystem {
    public func bundleModifiedMs(_ bundle: String, executable: String?) -> Int64? {
        plistModifiedMs(bundle)
    }
}

/// Returns true when a bundle's `com.apple.FinderInfo` xattr marks an in-progress Finder copy:
/// either Finder's `"brokMACS"` type/creator placeholder (bytes `0..<8`) or
/// `kExtendedFlagObjectIsBusy` (`0x0080`) in the big-endian extended flags (bytes `24..<26`) when
/// `kExtendedFlagsAreInvalid` (`0x8000`) is not set.
public func isFinderCopyInProgress(finderInfo: Data) -> Bool {
    let bytes = Array(finderInfo)
    guard bytes.count >= 8 else { return false }
    let brokMACS: [UInt8] = [0x62, 0x72, 0x6F, 0x6B, 0x4D, 0x41, 0x43, 0x53]
    if bytes.prefix(8).elementsEqual(brokMACS) {
        return true
    }
    if bytes.count >= 26 {
        let extendedFlags = (UInt16(bytes[24]) << 8) | UInt16(bytes[25])
        let flagsInvalid: UInt16 = 0x8000
        let objectIsBusy: UInt16 = 0x0080
        if (extendedFlags & flagsInvalid) == 0, (extendedFlags & objectIsBusy) != 0 {
            return true
        }
    }
    return false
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
        bundleModifiedMs(bundle, executable: nil)
    }

    public func bundleModifiedMs(_ bundle: String, executable: String?) -> Int64? {
        var plistEntry = stat()
        guard stat(bundle + "/Contents/Info.plist", &plistEntry) == 0 else { return nil }
        var latest = timespecToMs(plistEntry.st_mtimespec)

        var bundleEntry = stat()
        if stat(bundle, &bundleEntry) == 0 {
            latest = max(latest, timespecToMs(bundleEntry.st_mtimespec), timespecToMs(bundleEntry.st_ctimespec))
        }

        if let executable, !executable.isEmpty {
            var exeEntry = stat()
            if stat(bundle + "/Contents/MacOS/" + executable, &exeEntry) == 0 {
                latest = max(latest, timespecToMs(exeEntry.st_mtimespec), timespecToMs(exeEntry.st_ctimespec))
            }
        }

        return latest
    }

    public func read(_ bundle: String) -> Result<BundleRecord, BundleSkip> {
        if let finderInfo = readFinderInfo(at: bundle), isFinderCopyInProgress(finderInfo: finderInfo) {
            return .failure(.incompleteBundle)
        }
        let plistURL = URL(filePath: bundle + "/Contents/Info.plist")
        guard let data = try? Data(contentsOf: plistURL) else { return .failure(.noPlist) }
        guard
            let plist = try? PropertyListSerialization.propertyList(from: data, options: [], format: nil)
                as? [String: Any]
        else { return .failure(.unreadablePlist) }
        let executable = bundleExecutableName(from: plist)
        if let executable, !executableIsReady(bundle: bundle, executable: executable) {
            return .failure(.incompleteBundle)
        }
        return makeBundleRecord(
            plist: plist, bundlePath: bundle, displayName: displayName(bundle),
            modifiedMs: bundleModifiedMs(bundle, executable: executable) ?? 0, ownBundleID: ownBundleID)
    }
}

private func timespecToMs(_ time: timespec) -> Int64 {
    Int64(time.tv_sec) * 1000 + Int64(time.tv_nsec) / 1_000_000
}

private func readFinderInfo(at path: String) -> Data? {
    var buffer = [UInt8](repeating: 0, count: 32)
    let length = getxattr(path, "com.apple.FinderInfo", &buffer, buffer.count, 0, 0)
    guard length > 0 else { return nil }
    return Data(buffer.prefix(length))
}

private func bundleExecutableName(from plist: [String: Any]) -> String? {
    guard let raw = plist["CFBundleExecutable"] as? String else { return nil }
    return raw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : raw
}

private func executableIsReady(bundle: String, executable: String) -> Bool {
    var entry = stat()
    guard stat(bundle + "/Contents/MacOS/" + executable, &entry) == 0 else { return false }
    return (entry.st_mode & S_IFMT) == S_IFREG && entry.st_size > 0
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
            isUIElement: boolValue(plist["LSUIElement"]), executableName: bundleExecutableName(from: plist)))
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
