import AppKit
import Foundation

/// Harvests transient in-memory developer/app context tokens to bias speech recognition without
/// prompting for extra OS permissions, writing to disk, or logging any token.
@MainActor
public enum DictationContextHarvester {
    public static let maxTerms = 32

    private static let ignoredTokens: Set<String> = [
        "com", "app", "org", "net", "apple", "microsoft", "google", "electron",
        "mac", "macos", "desktop", "helper", "launcher", "stable", "beta", "dev",
        "application", "applications", "system", "finder", "window", "untitled",
        "the", "and", "for", "with", "inc", "llc", "ltd",
    ]

    /// Known developer tool names surfaced automatically if installed in `/Applications` or running.
    private static let knownDevAppSignals: [(match: String, term: String)] = [
        ("xcode", "Xcode"),
        ("visual studio code", "VS Code"),
        ("vscode", "VS Code"),
        ("cursor", "Cursor"),
        ("zed", "Zed"),
        ("ghostty", "Ghostty"),
        ("iterm", "iTerm2"),
        ("warp", "Warp"),
        ("docker", "Docker"),
        ("orbstack", "OrbStack"),
        ("tailscale", "Tailscale"),
        ("postman", "Postman"),
        ("tableplus", "TablePlus"),
        ("figma", "Figma"),
        ("cloudflare", "Cloudflare"),
        ("linear", "Linear"),
        ("notion", "Notion"),
        ("slack", "Slack"),
        ("discord", "Discord"),
        ("telegram", "Telegram"),
    ]

    public static func harvest(targetBundleID: String?, enabled: Bool) -> [String] {
        guard enabled else { return [] }
        var seen = Set<String>()
        var out: [String] = []

        func appendTerm(_ raw: String) {
            guard out.count < maxTerms else { return }
            let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            guard trimmed.count >= 2, trimmed.count <= 40 else { return }
            let key = trimmed.lowercased()
            guard !ignoredTokens.contains(key), seen.insert(key).inserted else { return }
            out.append(trimmed)
        }

        if let bundleID = targetBundleID {
            for token in tokenize(bundleID) {
                appendTerm(token)
            }
            if let app = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).first,
                let name = app.localizedName
            {
                for token in tokenize(name) {
                    appendTerm(token)
                }
            }
        }

        let runningNames = NSWorkspace.shared.runningApplications.compactMap { $0.localizedName?.lowercased() }
        for signal in knownDevAppSignals where runningNames.contains(where: { $0.contains(signal.match) }) {
            appendTerm(signal.term)
        }
        return out
    }

    static func tokenize(_ raw: String) -> [String] {
        raw.split { !$0.isLetter && !$0.isNumber }
            .map(String.init)
            .filter { $0.count >= 3 && !$0.allSatisfy(\.isNumber) }
    }
}
