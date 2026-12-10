import FlashCore
import Foundation
import Observation

/// What the Files page shows of file search's live state; the app delegate hands it in.
public struct FilesSnapshot: Sendable {
    public var isAccessGranted: Bool
    public var status: IndexStatus?
    /// The blocked list, by the same test the core and the actions use.
    public var blocked: [String]
    /// Roots on a volume that is not local.
    public var nonLocal: [String]
    /// Roots the core lists as unreachable (kept, hidden) and as expired (dropped after 30 days).
    public var unreachable: [String]
    public var expired: [String]

    public init(
        isAccessGranted: Bool, status: IndexStatus?, blocked: [String], nonLocal: [String] = [],
        unreachable: [String] = [], expired: [String] = []
    ) {
        self.isAccessGranted = isAccessGranted
        self.status = status
        self.blocked = blocked
        self.nonLocal = nonLocal
        self.unreachable = unreachable
        self.expired = expired
    }
}

/// One folder of `[files] roots` as the page lists it.
public struct FilesRoot: Equatable, Identifiable, Sendable {
    public var id: String { raw }
    /// As written in config.toml (`~` stays `~`).
    public let raw: String
    public let label: String
    /// "Network folders aren't included", "Needs Full Disk Access", a not-connected note, or nil.
    public let note: String?
}

/// The Files page: Full Disk Access, file search status and refresh, folders, skipped names and
/// the hidden-folder switch. Every write goes through the core, which applies it.
@MainActor
@Observable
public final class FilesSettingsModel {
    public static let allowedText = "Allowed"
    public static let deniedText = "Not allowed: Desktop, Documents and Downloads are not searched"
    public static let networkNote = "Network folders aren't included"
    public static let blockedNote = "Needs Full Disk Access"
    public static let unreachableNote =
        "Not connected; its files are kept for \(CoreLimits.indexUnreachableKeepDays) days"
    public static let expiredNote =
        "Not connected for \(CoreLimits.indexUnreachableKeepDays) days; its files are read again when it returns"

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored private let home: String
    @ObservationIgnored public var snapshot: (@MainActor () -> FilesSnapshot?)?
    @ObservationIgnored public var onGrant: (@MainActor () -> Void)?
    @ObservationIgnored public var onRebuild: (@MainActor () -> Void)?
    /// Picks a folder; nil when the user cancelled.
    @ObservationIgnored public var pickFolder: (@MainActor () -> String?)?

    public var rawRoots: [String] = []
    public var roots: [FilesRoot] = []
    public var skip: [String] = []
    public var exclude: [String] = []
    public var skipsHidden = true
    public var newSkip = ""
    public var isAccessGranted = false
    public var indexText = ""
    public var isTruncated = false
    public var error: String?

    public init(core: CoreClient, home: String) {
        self.core = core
        self.home = home
        reload()
    }

    public func detach() { core = UnavailableCore() }

    /// `[files]` changed (a write here or a hand edit): read it again.
    public func reload() {
        rawRoots = (try? core.setting("files.roots")).flatMap(TomlList.decode) ?? []
        skip = (try? core.setting("files.skip")).flatMap(TomlList.decode) ?? []
        exclude = (try? core.setting("files.exclude")).flatMap(TomlList.decode) ?? []
        skipsHidden = core.boolSetting("files.skip_hidden") ?? true
        refresh()
    }

    /// The live state changed (a probe, a progress notice).
    public func refresh() {
        let snap = snapshot?()
        isAccessGranted = snap?.isAccessGranted ?? false
        let status = snap?.status
        isTruncated = status?.isTruncated ?? false
        switch status?.state {
        case .scanning?: indexText = "Finding your files…"
        case .ready?: indexText = "Ready to search"
        default: indexText = "Not set up yet"
        }
        roots = rawRoots.map { raw in
            let path = RootSpelling.expand([raw], home: home).first ?? raw
            let note: String?
            if snap?.nonLocal.contains(where: { folderKey($0) == folderKey(path) }) == true {
                note = Self.networkNote
            } else if snap?.blocked.contains(where: { isAtOrBelow(path, $0) }) == true {
                note = Self.blockedNote
            } else if snap?.unreachable.contains(where: { folderKey($0) == folderKey(path) }) == true {
                note = Self.unreachableNote
            } else if snap?.expired.contains(where: { folderKey($0) == folderKey(path) }) == true {
                note = Self.expiredNote
            } else {
                note = nil
            }
            return FilesRoot(raw: raw, label: raw == "~" ? "Home" : raw, note: note)
        }
    }

    public var accessText: String { isAccessGranted ? Self.allowedText : Self.deniedText }

    public func addRoot() {
        guard let picked = pickFolder?() else { return }
        let path = trimmedPath(picked)
        guard !rawRoots.contains(path) else { return }
        writeRoots(rawRoots + [path])
    }

    public func removeRoot(_ raw: String) {
        writeRoots(rawRoots.filter { $0 != raw })
    }

    private func writeRoots(_ list: [String]) {
        write("files.roots", TomlList.encode(list))
    }

    public func addSkip() {
        let name = newSkip.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty, !skip.contains(name) else { return }
        if write("files.skip", TomlList.encode(skip + [name])) { newSkip = "" }
    }

    public func removeSkip(_ name: String) {
        write("files.skip", TomlList.encode(skip.filter { $0 != name }))
    }

    public func removeExclude(_ path: String) {
        write("files.exclude", TomlList.encode(exclude.filter { $0 != path }))
    }

    public func setSkipHidden(_ on: Bool) {
        write("files.skip_hidden", TomlList.encodeBool(on))
    }

    public func rebuild() { onRebuild?() }

    /// The core checks every value; its refusal is shown under the control.
    @discardableResult
    private func write(_ key: String, _ value: String) -> Bool {
        do {
            try core.setSetting(key, value)
            error = nil
            reload()
            return true
        } catch {
            self.error = error.message
            reload()
            return false
        }
    }
}
