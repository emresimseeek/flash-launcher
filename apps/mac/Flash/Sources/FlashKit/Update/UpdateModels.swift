import Foundation

/// Outcome of an optional pre-install hook (such as database downgrade confirmation and backup).
public enum BeforeInstallResult: Equatable, Sendable {
    case proceed
    case cancelled
    case failed(String)
}

/// A verified macOS update staged on disk and ready for user-triggered atomic installation.
public struct ReadyUpdate: Equatable, Sendable {
    public let version: String
    public let tag: String
    public let channel: AppReleaseChannel
    public let sha256: String
    public let releaseNotes: String
    public let stagedAppURL: URL
    public let workingDirURL: URL
    public let isChannelSwitch: Bool
    public let targetSchemaVersion: UInt32?

    public init(
        version: String,
        tag: String,
        channel: AppReleaseChannel,
        sha256: String,
        releaseNotes: String,
        stagedAppURL: URL,
        workingDirURL: URL,
        isChannelSwitch: Bool = false,
        targetSchemaVersion: UInt32? = nil
    ) {
        self.version = version
        self.tag = tag
        self.channel = channel
        self.sha256 = sha256
        self.releaseNotes = releaseNotes
        self.stagedAppURL = stagedAppURL
        self.workingDirURL = workingDirURL
        self.isChannelSwitch = isChannelSwitch
        self.targetSchemaVersion = targetSchemaVersion
    }

    public var versionLabel: String {
        switch channel {
        case .stable: version
        case .nightly: version == "nightly" ? String(sha256.prefix(7)) : version
        }
    }

    public var shortLabel: String {
        switch channel {
        case .stable: "v\(version)"
        case .nightly: version == "nightly" ? "Nightly (\(String(sha256.prefix(7))))" : "Nightly \(version)"
        }
    }

    public var installButtonTitle: String {
        if isChannelSwitch {
            switch channel {
            case .stable: "Switch to Stable \(version)"
            case .nightly: "Switch to Nightly \(versionLabel)"
            }
        } else {
            "Install & Restart"
        }
    }

    public var summaryTitle: String {
        if isChannelSwitch {
            "\(installButtonTitle) is ready"
        } else {
            "Flash \(shortLabel) is ready to install"
        }
    }

    public var homeRowTitle: String {
        isChannelSwitch ? "Switch Update Track" : "Update Available"
    }

    public var homeRowSubtitle: String {
        if isChannelSwitch {
            return "\(installButtonTitle) — Restart to install"
        }
        return channel == .stable
            ? "Flash v\(version) — Restart to install"
            : "Flash Nightly — Restart to install"
    }
}

/// Current lifecycle state of `UpdateService`, rendered quietly at the top of the empty Home list and Menu Bar.
public enum UpdateState: Equatable, Sendable {
    case idle
    case checking
    case downloading(version: String)
    case ready(ReadyUpdate)
    case installing
    case upToDate
    case failed(String)

    public var readyUpdate: ReadyUpdate? {
        if case .ready(let update) = self { return update }
        return nil
    }
}

/// Minimal subset of GitHub Releases API JSON used by `UpdateService`.
public struct GitHubReleasePayload: Decodable, Equatable, Sendable {
    public struct Asset: Decodable, Equatable, Sendable {
        public let name: String
        public let browserDownloadURL: URL
        public let size: Int64?

        enum CodingKeys: String, CodingKey {
            case name
            case browserDownloadURL = "browser_download_url"
            case size
        }

        public init(name: String, browserDownloadURL: URL, size: Int64? = nil) {
            self.name = name
            self.browserDownloadURL = browserDownloadURL
            self.size = size
        }
    }

    public let tagName: String
    public let name: String?
    public let body: String?
    public let prerelease: Bool
    public let draft: Bool?
    public let publishedAt: String?
    public let targetCommitish: String?
    public let assets: [Asset]

    public var isDraft: Bool { draft ?? false }

    enum CodingKeys: String, CodingKey {
        case tagName = "tag_name"
        case name
        case body
        case prerelease
        case draft
        case publishedAt = "published_at"
        case targetCommitish = "target_commitish"
        case assets
    }

    public init(
        tagName: String,
        name: String? = nil,
        body: String? = nil,
        prerelease: Bool,
        draft: Bool? = nil,
        publishedAt: String? = nil,
        targetCommitish: String? = nil,
        assets: [Asset]
    ) {
        self.tagName = tagName
        self.name = name
        self.body = body
        self.prerelease = prerelease
        self.draft = draft
        self.publishedAt = publishedAt
        self.targetCommitish = targetCommitish
        self.assets = assets
    }
}

/// Simple major.minor.patch comparator for stable release tags (`v0.1.0`, `0.2.3`).
public struct SemVer: Comparable, Equatable, Sendable {
    public let major: Int
    public let minor: Int
    public let patch: Int

    public init?(parsing raw: String) {
        let stripped = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let withoutPrefix = stripped.hasPrefix("v") || stripped.hasPrefix("V") ? String(stripped.dropFirst()) : stripped
        // Reject prerelease suffixes on stable comparisons (e.g. 0.2.0-nightly.1).
        guard !withoutPrefix.contains("-"), !withoutPrefix.contains("+") else { return nil }
        let parts = withoutPrefix.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 3,
            let major = Int(parts[0]), major >= 0,
            let minor = Int(parts[1]), minor >= 0,
            let patch = Int(parts[2]), patch >= 0
        else { return nil }
        self.major = major
        self.minor = minor
        self.patch = patch
    }

    public var text: String { "\(major).\(minor).\(patch)" }

    public static func < (lhs: SemVer, rhs: SemVer) -> Bool {
        if lhs.major != rhs.major { return lhs.major < rhs.major }
        if lhs.minor != rhs.minor { return lhs.minor < rhs.minor }
        return lhs.patch < rhs.patch
    }
}

/// SemVer 2.0.0 comparator supporting optional pre-release identifiers (e.g. `v0.3.3-nightly.20261215.42`, `v0.3.3`).
/// Used to order nightly pre-releases cleanly; stable updates continue to use strict `SemVer`.
public struct ReleaseVersion: Comparable, Equatable, Sendable {
    public enum Identifier: Comparable, Equatable, Sendable {
        case numeric(Int)
        case alphanumeric(String)

        public static func < (lhs: Identifier, rhs: Identifier) -> Bool {
            switch (lhs, rhs) {
            case (.numeric(let a), .numeric(let b)):
                return a < b
            case (.numeric, .alphanumeric):
                // SemVer 2.0.0 rule 11.4.3: numeric identifiers always have lower precedence than non-numeric.
                return true
            case (.alphanumeric, .numeric):
                return false
            case (.alphanumeric(let a), .alphanumeric(let b)):
                return a < b
            }
        }
    }

    public let major: Int
    public let minor: Int
    public let patch: Int
    public let prerelease: [Identifier]

    public var isPrerelease: Bool { !prerelease.isEmpty }

    public init?(parsing raw: String) {
        let stripped = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let withoutPrefix =
            stripped.hasPrefix("v") || stripped.hasPrefix("V") ? String(stripped.dropFirst()) : stripped
        guard !withoutPrefix.isEmpty, !withoutPrefix.contains("+") else { return nil }
        let coreAndPre = withoutPrefix.split(separator: "-", maxSplits: 1, omittingEmptySubsequences: false)
        let coreParts = coreAndPre[0].split(separator: ".", omittingEmptySubsequences: false)
        guard coreParts.count == 3,
            coreParts.allSatisfy({ !$0.isEmpty && $0.allSatisfy({ $0.isASCII && $0.isNumber }) }),
            let major = Int(coreParts[0]),
            let minor = Int(coreParts[1]),
            let patch = Int(coreParts[2])
        else { return nil }

        var identifiers: [Identifier] = []
        if coreAndPre.count == 2 {
            let preRaw = coreAndPre[1]
            guard !preRaw.isEmpty else { return nil }
            for part in preRaw.split(separator: ".", omittingEmptySubsequences: false) {
                guard !part.isEmpty,
                    part.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-") })
                else { return nil }
                if part.allSatisfy({ $0.isASCII && $0.isNumber }), let num = Int(part) {
                    identifiers.append(.numeric(num))
                } else {
                    identifiers.append(.alphanumeric(String(part)))
                }
            }
        }

        self.major = major
        self.minor = minor
        self.patch = patch
        self.prerelease = identifiers
    }

    public var text: String {
        let core = "\(major).\(minor).\(patch)"
        guard !prerelease.isEmpty else { return core }
        let suffix = prerelease.map {
            switch $0 {
            case .numeric(let n): "\(n)"
            case .alphanumeric(let s): s
            }
        }.joined(separator: ".")
        return "\(core)-\(suffix)"
    }

    public static func < (lhs: ReleaseVersion, rhs: ReleaseVersion) -> Bool {
        if lhs.major != rhs.major { return lhs.major < rhs.major }
        if lhs.minor != rhs.minor { return lhs.minor < rhs.minor }
        if lhs.patch != rhs.patch { return lhs.patch < rhs.patch }
        // SemVer 2.0.0 rule 11.3: a pre-release version has lower precedence than a normal version.
        switch (lhs.prerelease.isEmpty, rhs.prerelease.isEmpty) {
        case (true, true): return false
        case (true, false): return false
        case (false, true): return true
        case (false, false):
            for (a, b) in zip(lhs.prerelease, rhs.prerelease) where a != b {
                return a < b
            }
            return lhs.prerelease.count < rhs.prerelease.count
        }
    }
}

/// Parses `SHA256SUMS.txt` lines (`<64-hex>  <filename>`) into a filename -> lowercase hex map.
public enum ChecksumsParser {
    public static func parse(_ text: String) -> [String: String] {
        var result: [String: String] = [:]
        for rawLine in text.split(whereSeparator: \.isNewline) {
            let line = rawLine.trimmingCharacters(in: .whitespaces)
            guard !line.isEmpty else { continue }
            let parts = line.split(maxSplits: 1, whereSeparator: \.isWhitespace)
            guard parts.count == 2 else { continue }
            let digest = String(parts[0]).lowercased()
            let rawName = String(parts[1]).trimmingCharacters(in: .whitespaces)
            let name = rawName.hasPrefix("*") ? String(rawName.dropFirst()) : rawName
            guard digest.count == 64, digest.allSatisfy({ $0.isHexDigit }), !name.isEmpty else { continue }
            result[name] = digest
        }
        return result
    }
}

/// Restricts update asset URLs strictly to HTTPS on GitHub Releases / GitHub CDN hosts.
public enum UpdateURLGuard {
    private static let allowedHosts: Set<String> = [
        "api.github.com",
        "github.com",
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
    ]

    public static func isAllowed(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "https", let host = url.host?.lowercased() else { return false }
        return allowedHosts.contains(host)
    }
}
