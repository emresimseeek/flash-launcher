import Foundation

/// Release channel embedded in `Info.plist` (`FlashReleaseChannel`) at build time.
/// Both Stable and Nightly ship as unified `Flash.app` (`app.flashlauncher.flash`) so users can
/// switch tracks in-place without losing macOS permissions or Keychain items.
public enum AppReleaseChannel: String, CaseIterable, Equatable, Sendable {
    case stable
    case nightly

    public static let plistKey = "FlashReleaseChannel"
    public static let commitPlistKey = "FlashBuildCommit"
    public static let schemaVersionPlistKey = "FlashSchemaVersion"
    public static let updateTrackDefaultsKey = "flash.updateTrack"

    /// Unified macOS bundle identifier shared by both Stable and Nightly builds.
    public static let unifiedBundleIdentifier = "app.flashlauncher.flash"
    /// Unified macOS app bundle name shared by both Stable and Nightly builds.
    public static let unifiedAppBundleName = "Flash.app"

    /// Default Apple Developer Team ID verified before any auto-update install.
    public static let expectedTeamID = "GNLNQ4688K"

    public static func from(bundle: Bundle = .main) -> AppReleaseChannel {
        guard let raw = bundle.object(forInfoDictionaryKey: plistKey) as? String,
            let parsed = AppReleaseChannel(rawValue: raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
        else {
            return .stable
        }
        return parsed
    }

    public static var current: AppReleaseChannel { from() }

    /// Resolves the persisted user-selected update track from `UserDefaults`, falling back to the
    /// installed build's `FlashReleaseChannel` when unset.
    public static func selectedTrack(
        defaults: UserDefaults = .standard,
        installed: AppReleaseChannel = .current
    ) -> AppReleaseChannel {
        parse(defaults.string(forKey: updateTrackDefaultsKey)) ?? installed
    }

    /// Persists the user's chosen update track in `UserDefaults`.
    public static func setSelectedTrack(_ track: AppReleaseChannel, defaults: UserDefaults = .standard) {
        defaults.set(track.rawValue, forKey: updateTrackDefaultsKey)
    }

    /// Resolves the persisted user-selected update track from `KeyValueStore`, falling back to the
    /// installed build's `FlashReleaseChannel` when unset.
    @MainActor
    public static func selectedTrack(
        store: KeyValueStore,
        installed: AppReleaseChannel = .current
    ) -> AppReleaseChannel {
        parse(store.string(forKey: updateTrackDefaultsKey)) ?? installed
    }

    /// Persists the user's chosen update track in `KeyValueStore`.
    @MainActor
    public static func setSelectedTrack(_ track: AppReleaseChannel, store: KeyValueStore) {
        store.set(track.rawValue, forKey: updateTrackDefaultsKey)
    }

    private static func parse(_ raw: String?) -> AppReleaseChannel? {
        guard let raw else { return nil }
        return AppReleaseChannel(rawValue: raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
    }

    /// Short commit hash injected into `Info.plist` (`FlashBuildCommit`), or `nil` for dev builds.
    public static func buildCommit(bundle: Bundle = .main) -> String? {
        guard let raw = bundle.object(forInfoDictionaryKey: commitPlistKey) as? String else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed != "dev", !trimmed.hasPrefix("@") else { return nil }
        return String(trimmed.prefix(7))
    }

    public static func appVersion(bundle: Bundle = .main) -> String {
        let short = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
        return short?.trimmingCharacters(in: .whitespacesAndNewlines).nonEmpty ?? "0.1.0"
    }

    /// Embedded `FlashSchemaVersion` from `Info.plist`, if present and valid.
    public static func schemaVersion(bundle: Bundle = .main) -> UInt32? {
        guard let dict = bundle.infoDictionary else { return nil }
        return schemaVersion(inInfoPlist: dict)
    }

    /// Reads `FlashSchemaVersion` from a decoded `Info.plist` dictionary.
    public static func schemaVersion(inInfoPlist dict: [String: Any]) -> UInt32? {
        guard let raw = dict[schemaVersionPlistKey] else { return nil }
        if let value = raw as? Int, value >= 0 {
            return UInt32(exactly: value)
        }
        if let value = raw as? NSNumber, value.int64Value >= 0 {
            return UInt32(exactly: value.int64Value)
        }
        if let text = raw as? String {
            let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
            return UInt32(trimmed)
        }
        return nil
    }

    /// Known schema version for historical releases built before `FlashSchemaVersion` existed.
    public static func fallbackSchemaVersion(for version: String) -> UInt32? {
        guard let parsed = SemVer(parsing: version),
            let cutoff = SemVer(parsing: "0.3.4"),
            parsed <= cutoff
        else {
            return nil
        }
        return 30
    }

    public var isNightly: Bool { self == .nightly }

    public var trackTitle: String {
        switch self {
        case .stable: "Stable"
        case .nightly: "Nightly"
        }
    }

    public var displayName: String {
        switch self {
        case .stable: "Flash"
        case .nightly: "Flash Nightly"
        }
    }

    public var expectedBundleIdentifier: String {
        Self.unifiedBundleIdentifier
    }

    public var expectedAppBundleName: String {
        Self.unifiedAppBundleName
    }

    public var releaseEndpoint: URL {
        switch self {
        case .stable:
            URL(string: "https://api.github.com/repos/emresimseeek/flash-launcher/releases/latest")!
        case .nightly:
            URL(string: "https://api.github.com/repos/emresimseeek/flash-launcher/releases?per_page=20")!
        }
    }

    public var releasesPageURL: URL {
        switch self {
        case .stable:
            URL(string: "https://github.com/emresimseeek/flash-launcher/releases/latest")!
        case .nightly:
            URL(string: "https://github.com/emresimseeek/flash-launcher/releases")!
        }
    }
}

extension String {
    fileprivate var nonEmpty: String? { isEmpty ? nil : self }
}
