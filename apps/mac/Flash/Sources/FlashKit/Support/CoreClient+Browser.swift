import FlashCore
import Foundation

/// Default stubs on `CoreClient` for Flash Browser Extension so lightweight test fakes do not have
/// to implement the browser bridge unless they exercise it; live `Core` conforms via
/// `FlashCore/BrowserExtension.swift`.
extension CoreClient {
    public func browserStateJSON() throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "Flash Browser Extension is not available on this core")
    }

    public func browserCommandJSON(_ commandJSON: String) throws(FlashError) -> String {
        throw FlashError(kind: .notFound, message: "Flash Browser Extension is not available on this core")
    }
}

/// Summary of one connected browser extension session (redacted: never carries tokens or URLs).
public struct ConnectedBrowserInfo: Codable, Equatable, Sendable, Identifiable {
    public var id: UInt64
    public var browser: String
    public var version: String
    public var connectedAtMs: Int64

    public init(id: UInt64, browser: String, version: String, connectedAtMs: Int64) {
        self.id = id
        self.browser = browser
        self.version = version
        self.connectedAtMs = connectedAtMs
    }
}

/// Detection and Native Messaging host installation status for one supported desktop browser.
public struct DetectedBrowserInfo: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var family: String
    public var detected: Bool
    public var installed: Bool

    public init(id: String, name: String, family: String, detected: Bool, installed: Bool) {
        self.id = id
        self.name = name
        self.family = family
        self.detected = detected
        self.installed = installed
    }
}

/// Redacted Flash Browser Extension bridge state returned by `CoreClient.browserStateJSON()`.
public struct BrowserExtensionState: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var running: Bool
    public var port: UInt16
    public var hostId: String
    public var connectedBrowsers: [ConnectedBrowserInfo]
    public var connectedCount: Int
    public var installedBrowsers: [String]
    public var detectedBrowsers: [DetectedBrowserInfo]
    public var focusBlockingEnabled: Bool
    public var focusRulesActive: Bool
    public var focusMode: String
    public var focusDomainCount: Int
    public var allowPageContent: Bool
    public var allowIncognitoContext: Bool
    public var preferExistingTabMatch: String
    public var sensitiveDomains: [String]
}

/// Reply from `{"op":"detect_browsers"}`.
public struct BrowserDetectReply: Codable, Equatable, Sendable {
    public var ok: Bool
    public var browsers: [DetectedBrowserInfo]
}

/// One browser installation failure reported by `{"op":"install_host"}`.
public struct BrowserInstallFailure: Codable, Equatable, Sendable {
    public var browser: String
    public var reason: String
}

/// Reply from `{"op":"install_host"}`.
public struct BrowserInstallHostReply: Codable, Equatable, Sendable {
    public var ok: Bool
    public var installed: [String]
    public var failed: [BrowserInstallFailure]
    public var launcherName: String
    public var state: BrowserExtensionState?
}

/// Reply from `{"op":"uninstall_host"}`.
public struct BrowserUninstallHostReply: Codable, Equatable, Sendable {
    public var ok: Bool
    public var removed: [String]
    public var state: BrowserExtensionState?
}

/// Reply from `{"op":"start_bridge"}` or `{"op":"stop_bridge"}`.
public struct BrowserBridgeToggleReply: Codable, Equatable, Sendable {
    public var ok: Bool
    public var running: Bool
    public var port: UInt16?
    public var state: BrowserExtensionState?
}

/// Reply from `{"op":"focus_or_open_tab"}`.
public struct BrowserFocusOrOpenReply: Codable, Equatable, Sendable {
    public var ok: Bool
    public var handled: Bool
    public var action: String
    public var browser: String?
    public var tabId: Int64?
    public var windowId: Int64?
}

/// Reply from `{"op":"active_tab"}`.
public struct BrowserActiveTabReply: Codable, Equatable, Sendable {
    public var ok: Bool
    public var available: Bool
    public var browser: String?
    public var url: String?
    public var title: String?
    public var markdown: String?
    public var tabId: Int64?
    public var windowId: Int64?
    public var incognito: Bool?
}

/// Reply from `{"op":"push_focus_rules"}`.
public struct BrowserPushFocusRulesReply: Codable, Equatable, Sendable {
    public var ok: Bool
    public var active: Bool
    public var mode: String
    public var domainCount: Int
}

/// Builds and decodes camelCase Flash Browser Extension JSON commands and responses.
public enum BrowserExtensionJSON {
    public static func command(_ op: String, _ fields: [String: Any] = [:]) -> String {
        FocusJSON.command(op, fields)
    }

    public static func decode<T: Decodable>(_ type: T.Type, _ json: String) -> T? {
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }
}

/// Stateless helper functions for invoking Browser Extension bridge commands over `CoreClient`.
public enum BrowserExtensionBridge {
    /// Resolves the bundled `Contents/Helpers/flash` path if it exists on disk.
    public static func bundledFlashBinaryPath(
        bundle: Bundle = .main,
        fileManager: FileManager = .default
    ) -> String? {
        let path = CliInstaller.bundledHelperURL(bundle: bundle).path(percentEncoded: false)
        return fileManager.fileExists(atPath: path) ? path : nil
    }

    /// Asks the connected browser extension to focus an existing matching tab or open `url`.
    /// Returns `true` only when a connected extension handled the navigation.
    public static func focusOrOpenTab(
        core: CoreClient,
        url: String,
        matchMode: String? = nil
    ) -> Bool {
        var fields: [String: Any] = ["url": url]
        if let matchMode, !matchMode.isEmpty {
            fields["matchMode"] = matchMode
        }
        guard let raw = try? core.browserCommandJSON(BrowserExtensionJSON.command("focus_or_open_tab", fields)),
            let reply = BrowserExtensionJSON.decode(BrowserFocusOrOpenReply.self, raw)
        else {
            return false
        }
        return reply.ok && reply.handled
    }

    /// Reads the active browser tab (with optional bounded sanitized Markdown) from the bridge.
    public static func activeTab(core: CoreClient, includeMarkdown: Bool) -> BrowserActiveTabReply? {
        let cmd = BrowserExtensionJSON.command("active_tab", ["includeMarkdown": includeMarkdown])
        guard let raw = try? core.browserCommandJSON(cmd) else { return nil }
        return BrowserExtensionJSON.decode(BrowserActiveTabReply.self, raw)
    }

    /// Installs Native Messaging host manifests for `browsers` (empty = all detected browsers).
    public static func installHost(
        core: CoreClient,
        browsers: [String] = [],
        extensionID: String? = nil,
        flashBinPath: String? = nil
    ) throws(FlashError) -> BrowserInstallHostReply? {
        var fields: [String: Any] = [:]
        if !browsers.isEmpty {
            fields["browsers"] = browsers
        }
        if let trimmedID = extensionID?.trimmingCharacters(in: .whitespacesAndNewlines), !trimmedID.isEmpty {
            fields["extensionId"] = trimmedID
        }
        if let trimmedPath = flashBinPath?.trimmingCharacters(in: .whitespacesAndNewlines), !trimmedPath.isEmpty {
            fields["flashBinPath"] = trimmedPath
        }
        let raw = try core.browserCommandJSON(BrowserExtensionJSON.command("install_host", fields))
        return BrowserExtensionJSON.decode(BrowserInstallHostReply.self, raw)
    }
}
