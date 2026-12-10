import Foundation

/// Release channel embedded in `Info.plist` (`FlashReleaseChannel`) at build time.
/// Stable and Nightly track independent GitHub Releases feeds and never cross-install.
public enum AppReleaseChannel: String, Equatable, Sendable {
    case stable
    case nightly

    public static let plistKey = "FlashReleaseChannel"
    public static let commitPlistKey = "FlashBuildCommit"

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

    public var isNightly: Bool { self == .nightly }

    public var displayName: String {
        switch self {
        case .stable: "Flash"
        case .nightly: "Flash Nightly"
        }
    }

    public var expectedBundleIdentifier: String {
        switch self {
        case .stable: "app.flashlauncher.flash"
        case .nightly: "app.flashlauncher.flash.nightly"
        }
    }

    public var expectedAppBundleName: String {
        switch self {
        case .stable: "Flash.app"
        case .nightly: "Flash Nightly.app"
        }
    }

    public var releaseEndpoint: URL {
        switch self {
        case .stable:
            URL(string: "https://api.github.com/repos/emresimseeek/flash-launcher/releases/latest")!
        case .nightly:
            URL(string: "https://api.github.com/repos/emresimseeek/flash-launcher/releases/tags/nightly")!
        }
    }

    public var releasesPageURL: URL {
        switch self {
        case .stable:
            URL(string: "https://github.com/emresimseeek/flash-launcher/releases/latest")!
        case .nightly:
            URL(string: "https://github.com/emresimseeek/flash-launcher/releases/tag/nightly")!
        }
    }
}

extension String {
    fileprivate var nonEmpty: String? { isEmpty ? nil : self }
}
