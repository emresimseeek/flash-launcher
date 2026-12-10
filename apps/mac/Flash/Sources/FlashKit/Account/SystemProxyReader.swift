import CFNetwork
import Foundation

/// Reads macOS system proxy settings via `CFNetworkCopySystemProxySettings()` and formats them
/// into the plain UTF-8 `key=value` text parsed by `flash-http`.
///
/// `CFNetworkCopySystemProxySettings` follows the Core Foundation Copy rule and returns an
/// immutable dictionary, making it safe to call from background threads without touching the main
/// queue.
public struct SystemProxyReader: Sendable {
    private let copySettings: @Sendable () -> [String: Any]?

    public init(
        copySettings: @escaping @Sendable () -> [String: Any]? = SystemProxyReader.liveSettings
    ) {
        self.copySettings = copySettings
    }

    /// Reads the current system proxy settings formatted for the Rust core.
    public func readText() -> String {
        guard let dict = copySettings() else { return "" }
        return Self.format(settings: dict)
    }

    /// Human-readable one-line summary for Settings > Advanced > Network.
    public func displaySummary() -> String {
        guard let dict = copySettings() else { return "System proxy: none" }
        return Self.displaySummary(settings: dict)
    }

    public static func liveSettings() -> [String: Any]? {
        CFNetworkCopySystemProxySettings()?.takeRetainedValue() as? [String: Any]
    }

    /// Converts a `CFNetworkCopySystemProxySettings` dictionary into `key=value` lines.
    public static func format(settings: [String: Any]) -> String {
        var lines: [String] = []
        if let endpoint = httpsEndpoint(from: settings) {
            lines.append("https=\(endpoint)")
        }
        if let exceptions = settings[kCFNetworkProxiesExceptionsList as String] as? [String] {
            let cleaned = exceptions.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
            if !cleaned.isEmpty {
                lines.append("bypass=\(cleaned.joined(separator: ";"))")
            }
        }
        if isTruthy(settings[kCFNetworkProxiesExcludeSimpleHostnames as String]) {
            lines.append("bypass_simple=1")
        }
        if hasAutoConfig(settings) {
            lines.append("auto=1")
        }
        return lines.isEmpty ? "" : lines.joined(separator: "\n") + "\n"
    }

    /// Formats a user-facing summary of `settings` for Settings > Advanced > Network.
    public static func displaySummary(settings: [String: Any]) -> String {
        if let endpoint = httpsEndpoint(from: settings) {
            return "System proxy: \(endpoint)"
        }
        if hasAutoConfig(settings) {
            return "System proxy: set automatically (not supported)"
        }
        return "System proxy: none"
    }

    private static func httpsEndpoint(from settings: [String: Any]) -> String? {
        guard isTruthy(settings[kCFNetworkProxiesHTTPSEnable as String]),
            let rawHost = settings[kCFNetworkProxiesHTTPSProxy as String] as? String
        else {
            return nil
        }
        let host = rawHost.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !host.isEmpty else { return nil }
        let port = intValue(settings[kCFNetworkProxiesHTTPSPort as String]) ?? 0
        guard port > 0 && port <= 65535 else { return nil }
        if host.contains(":") && !host.hasPrefix("[") {
            return "[\(host)]:\(port)"
        }
        return "\(host):\(port)"
    }

    private static func hasAutoConfig(_ settings: [String: Any]) -> Bool {
        if isTruthy(settings[kCFNetworkProxiesProxyAutoConfigEnable as String]) {
            return true
        }
        if isTruthy(settings[kCFNetworkProxiesProxyAutoDiscoveryEnable as String]) {
            return true
        }
        if let url = settings[kCFNetworkProxiesProxyAutoConfigURLString as String] as? String,
            !url.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        {
            return true
        }
        if let js = settings[kCFNetworkProxiesProxyAutoConfigJavaScript as String] as? String,
            !js.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        {
            return true
        }
        return false
    }

    private static func isTruthy(_ value: Any?) -> Bool {
        guard let num = intValue(value) else { return false }
        return num != 0
    }

    private static func intValue(_ value: Any?) -> Int? {
        if let num = value as? NSNumber { return num.intValue }
        if let i = value as? Int { return i }
        return nil
    }
}
